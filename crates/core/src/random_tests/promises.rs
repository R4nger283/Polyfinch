//! What the tools promise, whatever they are used on. That nothing breaks is seen by `check`; here
//! it is about results that look sound and are wrong.

use std::collections::BTreeSet;

use glam::DVec3;

use super::edited;
use crate::command::Command;
use crate::document::{Document, ObjectId};
use crate::edit::{BisectKeep, ElementKind, Sets, Topology, TriangleWay};
use crate::error::CoreError;
use crate::mesh::{Bounds, MeshData};

/// After the command worked. Mirror editing has tests of its own in `edit/tests/mirror.rs`.
pub(super) fn check(command: &Command, before: &Document, after: &Document) {
    others_are_untouched(command, before, after);
    if keeps_places(command) {
        nothing_has_moved(before, after);
    }
    if let Command::JoinObjects { objects, into } = command {
        let parts = objects.iter().chain([into]).copied();
        let parts: Vec<_> = parts.filter(|&id| !before.is_card(id)).collect();
        let old = before.exact_bounds_of(parts.iter().copied()).unwrap();
        let new = after.exact_bounds(*into).unwrap();
        let slacks = parts.iter().map(|&id| slack(before, id));
        let slack = slacks.fold(slack(after, *into), f64::max);
        is_there(old.unwrap(), new.unwrap(), slack, *into);
    }
    let (Some(old), Some(new)) = (edited(before), edited(after)) else {
        return;
    };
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

/// A tool works on the object that is being edited and on nothing else.
fn others_are_untouched(command: &Command, before: &Document, after: &Document) {
    let Some(edit) = before.edit().filter(|_| command.needs_editing()) else {
        return;
    };
    let own = before.object(edit.object).unwrap().mesh;
    for (id, object) in before.objects() {
        let now = after.object(id).unwrap();
        assert_eq!(now.transform, object.transform, "{id:?} has moved");
        if object.mesh != own {
            assert_eq!(after.mesh_of(id), before.mesh_of(id), "{id:?} has changed");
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
            | Command::SetObjectsSmooth { .. }
            | Command::StartEditing { .. }
            | Command::SetVisible { .. }
            | Command::SetSelection { .. }
    )
}

fn nothing_has_moved(before: &Document, after: &Document) {
    for id in before.object_ids() {
        let [old, new] = [before, after].map(|it| it.exact_bounds(id).unwrap().unwrap());
        is_there(old, new, slack(before, id).max(slack(after, id)), id);
    }
}

fn is_there(old: Bounds, new: Bounds, slack: f64, id: ObjectId) {
    for (old, new) in [(old.min, new.min), (old.max, new.max)] {
        let away = DVec3::from(old.map(f64::from)).distance(new.map(f64::from).into());
        assert!(away <= slack, "{id:?} was at {old:?} and is at {new:?}");
    }
}

/// How exactly 32 bits can say where the points of an object are.
fn slack(document: &Document, id: ObjectId) -> f64 {
    let largest = |numbers: &[f32]| {
        let sizes = numbers.iter().map(|&it| f64::from(it).abs());
        sizes.fold(0.0, f64::max)
    };
    let transform = document.object(id).unwrap().transform;
    let bounds = document.mesh_of(id).unwrap().bounds().unwrap();
    let size = largest(&[bounds.min, bounds.max].concat()) * largest(&transform.scale);
    (size + largest(&transform.position)) * 1e-5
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
        | Command::SetFacesSmooth { .. } => true,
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
