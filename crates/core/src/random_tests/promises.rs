//! What the tools promise, whatever they are used on. That nothing breaks is seen by `check`; here
//! it is about results that look sound and are wrong.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use glam::DVec3;

use super::edited;
use crate::command::Command;
use crate::cutting::Influences;
use crate::document::{Document, ObjectId};
use crate::edit::{BisectKeep, ElementKind, Sets, Topology, TriangleWay};
use crate::error::CoreError;
use crate::mesh::{Bounds, MeshData};
use crate::modifiers::{Made, Modifier};

/// After the command worked. Mirror editing has tests of its own in `edit/tests/mirror.rs`.
pub(super) fn check(command: &Command, before: &Document, after: &Document) {
    others_are_untouched(command, before, after);
    if keeps_places(command) {
        nothing_has_moved(before, after);
    }
    if let Command::JoinObjects { objects, into } = command
        && objects.iter().copied().all(before.solids())
    {
        let parts = objects.iter().chain([into]).copied();
        let parts: Vec<_> = parts.filter(|&id| !before.is_card(id)).collect();
        let old = before.exact_bounds_of(parts.iter().copied()).unwrap();
        let new = after.exact_bounds(*into).unwrap();
        let grains = parts.iter().map(|&id| grain(before, id));
        let grain = grains.fold(grain(after, *into), f64::max);
        let slacks = parts.iter().map(|&id| slack(before, id, grain));
        let slack = slacks.fold(slack(after, *into, grain), f64::max);
        is_there(old.unwrap(), new.unwrap(), slack, *into);
    }
    if let Command::CombineObjects { into, .. } = command {
        assert_eq!(
            open_faces(after.mesh_of(*into).unwrap(), true),
            0,
            "an opening"
        );
    }
    pictures_have_places(after);
    let (Some(old), Some(new)) = (edited(before), edited(after)) else {
        return;
    };
    no_new_slots(command, old, new);
    keeps_its_picture(command, old, new);
    let is_mirrored = before.edit().is_some_and(|edit| edit.mirror);
    if keeps_closed(command, before) && open_faces(old, true) == 0 {
        let joins = joins_points(command);
        // The ends of a bridge need not agree which side is outside: if two faces in one plane
        // are joined it lies flat. And a cut through a body inside another one leaves a hole there,
        // even if that body looks outwards as well.
        let turns = matches!(
            command,
            Command::BridgeEdges { .. } | Command::Bisect { close: true, .. }
        );
        let is_strict = !joins && !turns;
        let open = open_faces(new, is_strict);
        let closed = new.face_count() - open;
        // What has become flat is a sheet from then on, with one face where there were two. It may
        // hang on another body. A face that touches itself becomes several.
        let parts = old.faces().map(|face| face.len() / 3).sum::<usize>();
        let is_sheet = joins && 2 * open + closed <= parts;
        assert!(
            open == 0 || is_sheet,
            "{open} of now {} faces belong to an open body",
            new.face_count()
        );
    }
    if only_adds_lines(command, old) && !is_mirrored {
        same_room(old, new);
    }
    if let &Command::Symmetrize { axis, .. } = command {
        let places = |sign: f32| {
            let place = |point: &[f32; 3]| {
                let mut place = *point;
                place[axis as usize] *= sign;
                // 0 and -0 are the same place.
                place.map(|it| (it + 0.0).to_bits())
            };
            new.points().iter().map(place).collect::<BTreeSet<_>>()
        };
        assert_eq!(places(1.0), places(-1.0), "the two sides differ");
        let again = command.apply(&mut after.clone());
        assert_eq!(again, Err(CoreError::NothingChanges), "once more");
    }
}

/// New faces look like old ones.
fn no_new_slots(command: &Command, old: &MeshData, new: &MeshData) {
    let brings_some = matches!(
        command,
        Command::PaintFaces { .. }
            | Command::TextureFaces { .. }
            | Command::PaintFacesSaved { .. }
            | Command::JoinObjects { .. }
            | Command::CombineObjects { .. }
            | Command::MakeModifierPermanent { .. }
            | Command::StartEditing { .. }
            | Command::SetSelection { .. }
    );
    if brings_some {
        return;
    }
    let slots = |mesh: &MeshData| {
        let slots = (0..mesh.face_count()).map(|face| mesh.slot(face));
        slots.collect::<BTreeSet<_>>()
    };
    let known = slots(old);
    let mut new = slots(new).into_iter();
    // The first one is for faces that have nothing around them.
    let wrong = new.find(|slot| *slot != 0 && !known.contains(slot));
    assert_eq!(wrong, None, "a slot that no face had");
}

/// Every surface with a picture has places for it, and nobody keeps a picture that nothing shows.
fn pictures_have_places(after: &Document) {
    let shows_one = |id| after.material(id).unwrap().look.texture.is_some();
    for (id, object) in after.objects() {
        if object.palette.materials().any(shows_one) {
            for mesh in [after.mesh(object.mesh), after.mesh_of(id)] {
                let mesh = mesh.unwrap();
                assert_eq!(
                    mesh.uvs().len(),
                    mesh.corner_count(),
                    "{id:?} has no places"
                );
            }
        }
    }
    let kept: BTreeSet<_> = after.images().map(|(id, _)| id).collect();
    assert_eq!(kept, after.images_in_use());
}

/// However it is changed, it goes on showing a picture.
fn keeps_its_picture(command: &Command, old: &MeshData, new: &MeshData) {
    let is_another = matches!(
        command,
        Command::StartEditing { .. } | Command::SetSelection { .. }
    );
    if !is_another && !old.uvs().is_empty() {
        let is_whole = new.uvs().len() == new.corner_count();
        assert!(is_whole, "the picture is gone");
    }
}

/// A tool works on the object that is being edited and on nothing else.
fn others_are_untouched(command: &Command, before: &Document, after: &Document) {
    let Some(edit) = before.edit().filter(|_| command.needs_editing()) else {
        return;
    };
    let own = before.object(edit.object).unwrap().mesh;
    let is_alone = before.tools().is_empty();
    for (id, object) in before.objects() {
        let now = after.object(id).unwrap();
        assert_eq!(now.transform, object.transform, "{id:?} has moved");
        if object.mesh != own {
            assert_eq!(after.mesh(object.mesh), before.mesh(object.mesh), "{id:?}");
            if is_alone {
                assert_eq!(after.mesh_of(id), before.mesh_of(id), "{id:?} has changed");
            }
        }
    }
}

/// Commands after which every object looks the same and is where it was.
fn keeps_places(command: &Command) -> bool {
    matches!(
        command,
        Command::CreateGroup { .. }
            | Command::DissolveGroups { .. }
            | Command::AttachObjects { .. }
            | Command::DetachObjects { .. }
            | Command::SetOrigin { .. }
            | Command::ApplyTransform { .. }
            | Command::MakeUnique { .. }
            | Command::MakeModifierPermanent { .. }
            | Command::SetObjectsSmooth { .. }
            | Command::AddMaterial { .. }
            | Command::SetMaterial { .. }
            | Command::RenameMaterial { .. }
            | Command::RemoveMaterial { .. }
            | Command::PaintObjects { .. }
            | Command::TextureObjects { .. }
            | Command::PaintPoints { .. }
            | Command::PaintObjectsSaved { .. }
            | Command::UnwrapObjects { .. }
            | Command::PackPlaces { .. }
            | Command::SetSeam { .. }
            | Command::TransformPlaces { .. }
            | Command::StartEditing { .. }
            | Command::SetVisible { .. }
            | Command::SetSelection { .. }
    )
}

fn nothing_has_moved(before: &Document, after: &Document) {
    // What others make of an object is only the same as long as they are the same.
    let [old, new] = [before, after].map(Document::influences);
    let mut others = BTreeSet::new();
    // What others make of an object is as inexact as they are.
    let mut slacks: BTreeMap<ObjectId, f64> = BTreeMap::new();
    let own_slack = |id| {
        let grain = grain(before, id).max(grain(after, id));
        slack(before, id, grain).max(slack(after, id, grain))
    };
    for &id in &new.order {
        let partners = after.object(id).unwrap().partners();
        let needed: Vec<_> = new.holes_in(id).iter().copied().chain(partners).collect();
        // Two that begin to need each other do without: for both that is something else.
        let is_circle = |all: &Influences| needed.iter().any(|&it| all.is_circle(id, it));
        if old.holes_in(id) != new.holes_in(id)
            || is_circle(&old) != is_circle(&new)
            || needed.iter().any(|it| others.contains(it))
        {
            others.insert(id);
        }
        let of_others = needed.iter().filter(|it| !after.is_card(**it));
        let of_others =
            of_others.map(|it| slacks.get(it).copied().unwrap_or_else(|| own_slack(*it)));
        let slack = of_others.fold(own_slack(id), |sum, it| sum + it);
        slacks.insert(id, slack);
    }
    for info in before.object_infos().unwrap() {
        if others.contains(&info.id) {
            continue;
        }
        // An effect that did nothing until then may do something in other surroundings.
        if info.modifiers.iter().any(|it| it.problem.is_some()) {
            continue;
        }
        let id = info.id;
        let [old, new] = [before, after].map(|it| it.exact_bounds(id).unwrap().unwrap());
        let slack = slacks.get(&id).copied().unwrap_or_else(|| own_slack(id));
        is_there(old, new, slack, id);
    }
}

fn is_there(old: Bounds, new: Bounds, slack: f64, id: ObjectId) {
    for (old, new) in [(old.min, new.min), (old.max, new.max)] {
        let away = DVec3::from(old.map(f64::from)).distance(new.map(f64::from).into());
        assert!(
            away <= slack,
            "{id:?} was at {old:?} and is at {new:?}, {away} m away instead of {slack}"
        );
    }
}

/// How exactly 32 bits can say where the points of an object are. `grain`: how far they have been
/// moved by that at some time.
fn slack(document: &Document, id: ObjectId, grain: f64) -> f64 {
    let largest = |numbers: &[f32]| {
        let sizes = numbers.iter().map(|&it| f64::from(it).abs());
        sizes.fold(0.0, f64::max)
    };
    let transform = document.object(id).unwrap().transform;
    let bounds = document.mesh_of(id).unwrap().bounds().unwrap();
    let size = largest(&[bounds.min, bounds.max].concat()) * largest(&transform.scale);
    (size + largest(&transform.position)) * 1e-5 + 10.0 * unrest(document, id, grain)
}

/// The distance between two places that 32 bits can tell apart, for the points below the effects
/// and for those between one effect and the next: copies may lie far from what they come from.
fn grain(document: &Document, id: ObjectId) -> f64 {
    let object = document.object(id).unwrap();
    let source = document.mesh(object.mesh).unwrap().bounds().unwrap();
    let steps = document.modifier_reports(id).unwrap();
    let steps = steps.iter().map(|report| report.input);
    let scale = DVec3::from(object.transform.scale.map(f64::from));
    let far = steps.chain([source]).flat_map(|it| [it.min, it.max]);
    let far = far.map(|corner| (DVec3::from(corner.map(f64::from)) * scale).abs());
    far.fold(0.0, |far, corner| corner.max_element().max(far)) * f64::from(f32::EPSILON)
}

/// How far the result of the effects moves when the points below them move as little as 32 bits
/// can say. Walls much thicker than the object enlarge every rounding error, as does a row of
/// thousands, and an edge just as sharp as the limit is rounded or not.
fn unrest(document: &Document, id: ObjectId, grain: f64) -> f64 {
    let object = document.object(id).unwrap();
    let stack = document.stack(id).unwrap();
    if stack.is_empty() {
        return 0.0;
    }
    // Of edges that are worth the same one goes first, and a square is cut along one of its two
    // diagonals: which one may be decided by the last digit, and by how the object is turned.
    let decides = |it: &Modifier| matches!(it, Modifier::Simplify { .. } | Modifier::Triangulate);
    let mut steps = stack.steps.iter().rev();
    let last = steps.next().filter(|it| **it != Modifier::Triangulate);
    if last.into_iter().chain(steps).any(decides) {
        return f64::INFINITY;
    }
    let source = document.mesh(object.mesh).unwrap();
    let made = Made::of(source, &stack);
    let scale = DVec3::from(object.transform.scale.map(f64::from));
    // Joining what lies a good part of the object apart can make a sheet of a body, and which way
    // a sheet faces is decided by the axes of the object.
    let flattens = |(step, input): (&Modifier, Bounds)| {
        let [min, max] = [input.min, input.max].map(|it| DVec3::from(it.map(f64::from)));
        let size = ((max - min) * scale).abs().max_element();
        matches!(step, Modifier::MergeNear { distance } if f64::from(*distance) > size * 0.25)
    };
    let inputs = made.steps.iter().map(|report| report.input);
    if stack.steps.iter().zip(inputs).any(flattens) {
        return f64::INFINITY;
    }
    let made = made.mesh;
    let step = (grain / scale).as_vec3().to_array();
    let place = |point: &[f32; 3]| DVec3::from(point.map(f64::from)) * scale;
    (1..=4_u32)
        .map(|round| {
            let mut state = round.wrapping_mul(0x9e37_79b9);
            let nudged = source.points().iter().map(|point| {
                std::array::from_fn(|axis| {
                    state = state.wrapping_mul(0x0019_660d).wrapping_add(0x3c6e_f35f);
                    point[axis]
                        + if state >> 31 == 0 {
                            step[axis]
                        } else {
                            -step[axis]
                        }
                })
            });
            let nudged = source.with_points(nudged.collect()).unwrap();
            let other = Made::of(&Arc::new(nudged), &stack).mesh;
            if other.point_count() != made.point_count() {
                return f64::INFINITY;
            }
            let both = made.points().iter().zip(other.points());
            let away = both.map(|(a, b)| place(a).distance(place(b)));
            away.fold(0.0, f64::max)
        })
        .fold(0.0, f64::max)
}

fn joins_points(command: &Command) -> bool {
    matches!(
        command,
        Command::MergePoints { .. } | Command::WeldPoints { .. } | Command::MergeNearPoints { .. }
    )
}

/// Tools that leave no opening in a body that had none.
fn keeps_closed(command: &Command, before: &Document) -> bool {
    let kind = before.edit().map(|edit| edit.elements.kind());
    let is_all = |mesh: &MeshData| {
        let count = before.edit().map_or(0, |edit| edit.elements.len());
        count == 0 || count == mesh.face_count()
    };
    match command {
        Command::MoveElements { .. }
        | Command::RotateElements { .. }
        | Command::ResizeElements { .. }
        | Command::ShearElements { .. }
        | Command::InflateElements { .. }
        | Command::RelaxElements { .. }
        | Command::ElementsToSphere { .. }
        | Command::ScatterElements { .. }
        | Command::SlideEdges { .. }
        | Command::SlidePoints { .. }
        | Command::MergePoints { .. }
        | Command::WeldPoints { .. }
        | Command::MergeNearPoints { .. }
        | Command::SubdivideElements { .. }
        | Command::UnsubdivideFaces { .. }
        | Command::Triangulate { .. }
        | Command::JoinTriangles { .. }
        | Command::InsetFaces { .. }
        | Command::CutLoop { .. }
        | Command::Knife { .. }
        | Command::Symmetrize { .. }
        | Command::BevelEdges { .. }
        | Command::DissolveElements {}
        | Command::DissolveFlat { .. }
        | Command::CloseHoles { .. }
        | Command::DeleteLoose {}
        | Command::SetFacesSmooth { .. }
        | Command::PaintFaces { .. }
        | Command::SetSeam { .. }
        | Command::TransformPlaces { .. }
        | Command::TextureFaces { .. }
        | Command::PaintFacesSaved { .. } => true,
        // If only some faces are meant the others stay as they are.
        Command::Bisect { keep, close, .. } => {
            let is_whole = kind != Some(ElementKind::Faces) || edited(before).is_some_and(is_all);
            *keep == BisectKeep::Both || *close && is_whole
        }
        Command::ExtrudeElements { .. }
        | Command::SpinElements { .. }
        | Command::BridgeEdges { .. } => kind == Some(ElementKind::Faces),
        _ => false,
    }
}

/// How many faces belong to a surface with an opening. A body can fold over itself as it likes: for
/// every face that goes along an edge there has to be one that comes back. If not `everywhere`,
/// only where a single face ends.
fn open_faces(mesh: &MeshData, everywhere: bool) -> usize {
    let topology = Topology::of(mesh);
    let mut surfaces = Sets::new(mesh.face_count());
    let mut openings = vec![];
    for edge in 0..topology.edge_count() as u32 {
        let sides = topology.sides(edge);
        let start = topology.ends(edge)[0];
        let goes = |side: &&u32| topology.point(**side) == start;
        let is_open = 2 * sides.iter().filter(goes).count() != sides.len();
        match *sides {
            [] => {}
            [a, b] if !is_open => surfaces.join(topology.face(a), topology.face(b)),
            [first, ..] if is_open && (everywhere || sides.len() == 1) => {
                openings.push(topology.face(first));
            }
            _ => {}
        }
    }
    let open: BTreeSet<_> = openings
        .into_iter()
        .map(|face| surfaces.find(face))
        .collect();
    let faces = 0..mesh.face_count() as u32;
    faces
        .filter(|&face| open.contains(&surfaces.find(face)))
        .count()
}

/// Tools that part faces and change nothing about the shape.
fn only_adds_lines(command: &Command, old: &MeshData) -> bool {
    match *command {
        Command::SubdivideElements { .. }
        | Command::CutLoop { .. }
        | Command::Knife { .. }
        | Command::SplitElements {} => true,
        // Where a sheet branches the new line may lie beside all of its faces.
        Command::InsetFaces { depth, .. } => {
            let topology = Topology::of(old);
            let mut edges = 0..topology.edge_count() as u32;
            depth == 0.0 && edges.all(|edge| topology.sides(edge).len() < 3)
        }
        Command::Triangulate { way, height } => way == TriangleWay::Corners || height == 0.0,
        Command::Bisect { keep, close, .. } => keep == BisectKeep::Both && !close,
        _ => false,
    }
}

/// The room between the faces and a place beside the object. It is the same however flat faces are
/// divided, also where they cross themselves; of bent ones nobody can say it.
fn same_room(old: &MeshData, new: &MeshData) {
    let bounds = old.bounds().unwrap();
    let [low, high] = [bounds.min, bounds.max].map(|it| DVec3::from(it.map(f64::from)));
    let size = (high - low).length();
    let slack = size * 1e-5 + low.abs().max(high.abs()).max_element() * 1e-6;
    let apex = high + size * DVec3::new(0.31, 0.47, 0.73);
    let (Some(old), Some(new)) = (room(old, apex, slack), room(new, apex, slack)) else {
        return;
    };
    let allowed = (old.1 + new.1) * slack * 8.0;
    let (old, new) = (old.0, new.0);
    assert!((old - new).abs() <= allowed, "room {old} is now {new}");
}

/// Six times the room, and about how large all faces are. `None` if one is bent.
fn room(mesh: &MeshData, apex: DVec3, slack: f64) -> Option<(f64, f64)> {
    let (mut room, mut area) = (0.0, 0.0);
    for face in mesh.faces() {
        let place = |&point: &u32| DVec3::from(mesh.points()[point as usize].map(f64::from));
        let places: Vec<_> = face.iter().map(place).collect();
        let first = places[0];
        let pairs = places.iter().zip(places.iter().skip(1));
        let normal: DVec3 = pairs.map(|(&a, &b)| (a - first).cross(b - first)).sum();
        let up = normal.normalize_or_zero();
        let is_flat = |place: &DVec3| (place - first).dot(up).abs() <= slack;
        if up == DVec3::ZERO || !places.iter().all(is_flat) {
            return None;
        }
        room += normal.dot(first - apex);
        let spread: f64 = places.iter().map(|it| it.distance(first)).sum();
        area += spread * spread;
    }
    Some((room, area))
}
