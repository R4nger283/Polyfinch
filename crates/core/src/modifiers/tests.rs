use std::collections::BTreeSet;

use super::*;
use crate::command::Command;
use crate::document::ObjectInfo;
use crate::edit::{ElementKind, Elements, SelectHow, Topology};
use crate::file::FileError;
use crate::mesh::sides;
use crate::session::Session;
use crate::shapes::{Shape, cube, plane_grid};
use crate::transform::Transform;

const RIGHT: AxisSide = AxisSide::Positive;
const LEFT: AxisSide = AxisSide::Negative;

fn mirror(axis: Axis, keep: AxisSide, offset: f32) -> Modifier {
    Modifier::Mirror { axis, keep, offset }
}

fn mesh(points: &[[f32; 3]], faces: &[&[u32]]) -> MeshData {
    let mut starts = vec![0];
    for face in faces {
        starts.push(starts.last().unwrap() + face.len() as u32);
    }
    MeshData::new(points.to_vec(), starts, faces.concat()).unwrap()
}

fn made(modifier: Modifier, mesh: &MeshData) -> MeshData {
    let new = modifier.run(mesh, [1.0; 3]).unwrap();
    let new = new.unwrap_or_else(|| mesh.clone());
    new.validate().unwrap();
    new
}

/// Places as whole thousandths, without -0.
fn places(mesh: &MeshData) -> BTreeSet<[i64; 3]> {
    let place = |point: &[f32; 3]| point.map(|it| (f64::from(it) * 1000.0).round() as i64);
    mesh.points().iter().map(place).collect()
}

fn is_closed(mesh: &MeshData) -> bool {
    let topology = Topology::of(mesh);
    (0..topology.edge_count() as u32).all(|edge| topology.sides(edge).len() == 2)
}

fn volume(mesh: &MeshData) -> f64 {
    let place = |point: u32| DVec3::from(mesh.points()[point as usize].map(f64::from));
    let fan = |face: &[u32]| {
        let first = place(face[0]);
        let sides = face[1..].windows(2);
        sides
            .map(|pair| first.dot(place(pair[0]).cross(place(pair[1]))))
            .sum::<f64>()
    };
    mesh.faces().map(fan).sum::<f64>() / 6.0
}

fn moved(mesh: &MeshData, by: [f32; 3]) -> MeshData {
    let shift = |point: &[f32; 3]| std::array::from_fn(|axis| point[axis] + by[axis]);
    mesh.with_points(mesh.points().iter().map(shift).collect())
        .unwrap()
}

#[test]
fn a_mirror_through_the_object_joins_both_halves() {
    let cube = cube(1.0).unwrap();
    // It is the same on both sides already, and only gets a line of edges in the middle.
    let middle = mirror(Axis::X, RIGHT, 0.0);
    let new = made(middle, &cube);
    assert_eq!((new.face_count(), new.bounds()), (10, cube.bounds()));
    assert_eq!(middle.run(&new, [1.0; 3]).unwrap(), None);
    // 0.75 m of it are to the right of the mirror, or 0.25 m to its left.
    for (keep, size) in [(RIGHT, 1.5), (LEFT, 0.5)] {
        let new = made(mirror(Axis::X, keep, -0.25), &cube);
        assert!(is_closed(&new));
        assert_eq!(new.bounds().unwrap().size()[0], size);
        assert!((volume(&new) - f64::from(size)).abs() < 1e-6);
        // No wall is left where the halves meet.
        assert_eq!(new.face_count(), 10);
    }
}

#[test]
fn a_mirror_beside_the_object_makes_a_twin_whichever_side_is_kept() {
    let cube = cube(1.0).unwrap();
    for keep in [RIGHT, LEFT] {
        for offset in [2.0, -2.0] {
            let new = made(mirror(Axis::Y, keep, offset), &cube);
            assert_eq!((new.point_count(), new.face_count()), (16, 12));
            assert!(is_closed(&new));
            // Not inside out.
            assert!((volume(&new) - 2.0).abs() < 1e-5);
            let twin = moved(&cube, [0.0, 2.0 * offset, 0.0]);
            assert_eq!(places(&new), &places(&cube) | &places(&twin));
        }
    }
}

#[test]
fn a_mirror_at_the_side_of_the_object_glues_both_together() {
    let cube = cube(1.0).unwrap();
    for keep in [RIGHT, LEFT] {
        let new = made(mirror(Axis::X, keep, 0.5), &cube);
        assert!(is_closed(&new));
        assert_eq!((new.point_count(), new.face_count()), (12, 10));
        assert_eq!(new.bounds().unwrap().size(), [2.0, 1.0, 1.0]);
    }
}

/// Everything a mesh may be, also what nobody would model.
fn odd_meshes() -> Vec<MeshData> {
    let empty = mesh(&[], &[]);
    let point = mesh(&[[1.0, 2.0, 3.0]], &[]);
    let corners = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
    let face = mesh(&corners, &[&[0, 1, 2]]);
    let mut points = corners.to_vec();
    points.extend([[0.5, 0.5, 1.0], [0.5, 0.5, -1.0]]);
    // Three faces at one edge.
    let fins = mesh(&points, &[&[0, 1, 2], &[2, 0, 3], &[0, 2, 4]]);
    // Both sides of a sheet of paper, and two bodies that touch in one point.
    let paper = mesh(&corners, &[&[0, 1, 2], &[2, 1, 0]]);
    let mut points = corners.to_vec();
    points.extend([
        [0.5, 0.5, 1.0],
        [-1.0, 0.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
    ]);
    let body = |[a, b, c, d]: [u32; 4]| [[a, c, b], [a, b, d], [b, c, d], [c, a, d]];
    let bodies = [body([0, 1, 2, 3]), body([0, 4, 5, 6])].concat();
    let bodies: Vec<&[u32]> = bodies.iter().map(|face| &face[..]).collect();
    let hourglass = mesh(&points, &bodies);
    // A face with six corners, one of them pointing inwards, and one with a wire at it.
    let many = [
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 2.0, 0.0],
        [1.0, 0.5, 0.0],
        [0.0, 2.0, 0.0],
        [-1.0, 1.0, 0.0],
        [3.0, 3.0, 3.0],
    ];
    let bent = mesh(&many, &[&[0, 1, 2, 3, 4, 5]]);
    let bent = bent.with_loose_edges(vec![[2, 6]]).unwrap();
    let (wire, open) = (point_and_wire(), plane_grid(2.0, 3).unwrap());
    vec![empty, point, face, fins, paper, hourglass, bent, wire, open]
}

#[test]
fn a_mirror_copes_with_every_mesh() {
    for mesh in &odd_meshes() {
        for axis in [Axis::X, Axis::Y, Axis::Z] {
            for keep in [RIGHT, LEFT] {
                for offset in [0.0, 0.5, -3.0, 1e6] {
                    let modifier = mirror(axis, keep, offset);
                    let new = made(modifier, mesh);
                    assert_eq!(new.point_count() == 0, mesh.point_count() == 0);
                    // Whatever it was, both sides are the same now.
                    let at = i64::from(offset as i32) * 2000 + i64::from(offset == 0.5) * 1000;
                    let image = |mut place: [i64; 3]| {
                        place[axis as usize] = at - place[axis as usize];
                        place
                    };
                    if offset.abs() < 1e3 {
                        let places = places(&new);
                        let images = places.iter().copied().map(image);
                        assert_eq!(images.collect::<BTreeSet<_>>(), places, "{modifier:?}");
                    }
                    let old: BTreeSet<_> = new.faces().flat_map(sides).collect();
                    assert!(new.loose_edges().iter().all(|edge| !old.contains(edge)));
                }
            }
        }
    }
    // A sheet that lies in the mirror is its own image.
    let open = plane_grid(2.0, 3).unwrap();
    assert_eq!(
        mirror(Axis::Z, RIGHT, 0.0).run(&open, [1.0; 3]).unwrap(),
        None
    );
}

fn point_and_wire() -> MeshData {
    let points = [[0.25, 0.0, 0.0], [2.0, 0.5, 0.0], [-1.0, 3.0, 1.0]];
    let mesh = mesh(&points, &[]);
    mesh.with_loose_edges(vec![[0, 1]]).unwrap()
}

#[test]
fn each_effect_works_on_what_the_ones_before_made() {
    let source = Arc::new(cube(1.0).unwrap());
    let [aside, up] = [mirror(Axis::X, RIGHT, 2.0), mirror(Axis::Z, RIGHT, 2.0)];
    let both = run_all(&source, &[aside, up]).unwrap();
    assert_eq!(both.face_count(), 24);
    assert_eq!(both.bounds().unwrap().size(), [5.0, 1.0, 4.0]);
    let further = mirror(Axis::X, RIGHT, 5.0);
    let [a, b] = [[aside, further], [further, aside]].map(|it| run_all(&source, &it).unwrap());
    assert_ne!(a.bounds(), b.bounds());
    // Nothing is copied if nothing changes.
    let stack = [aside, aside, aside];
    let source = run_all(&source, &stack).unwrap();
    assert!(Arc::ptr_eq(&run_all(&source, &stack).unwrap(), &source));
}

/// What a stack makes, if every step works.
fn run_all(source: &Arc<MeshData>, stack: &[Modifier]) -> Result<Arc<MeshData>, CoreError> {
    let stack = Stack::new(stack.to_vec(), [1.0; 3]);
    Made::of(source, &stack)
        .checked(ObjectId(1), &stack)
        .cloned()
}

#[test]
fn a_step_that_fails_is_left_out_and_says_why() {
    let source = Arc::new(cube(1.0).unwrap());
    let [far, near] = [1e6, 2.0].map(|offset| mirror(Axis::X, RIGHT, offset));
    let made = Made::of(&source, &Stack::new(vec![far, near], [1.0; 3]));
    assert_eq!(made.mesh, run_all(&source, &[near]).unwrap());
    let problems: Vec<_> = made.steps.iter().map(|step| step.problem).collect();
    assert_eq!(problems, [Some(ModifierProblem::TooFar), None]);

    // The object says so, and the step can still be repaired.
    let (mut session, ids) = scene(1);
    add(&mut session, &ids, far);
    add(&mut session, &ids, near);
    let problem = |session: &Session, index: usize| {
        let infos = session.document().object_infos().unwrap();
        infos[0].modifiers[index].problem
    };
    let failed = Some(ModifierProblem::TooFar);
    assert_eq!([0, 1].map(|index| problem(&session, index)), [failed, None]);
    let permanent = Command::MakeModifierPermanent {
        objects: ids.clone(),
        index: 1,
    };
    let refused = session.execute(permanent);
    assert_eq!(refused, Err(CoreError::ObjectOutOfRange));
    let off = |enabled| Command::SetModifierEnabled {
        objects: ids.clone(),
        index: 0,
        enabled,
    };
    session.execute(off(false)).unwrap();
    assert_eq!(problem(&session, 0), None);
    session.execute(off(true)).unwrap();
    assert_eq!(problem(&session, 0), failed);
    let set = Command::SetModifier {
        objects: ids.clone(),
        index: 0,
        modifier: near,
    };
    session.execute(set).unwrap();
    assert_eq!(problem(&session, 0), None);
}

#[test]
fn a_fixed_transform_never_takes_an_effect_out_of_reach() {
    let (mut session, ids) = scene(1);
    add(&mut session, &ids, mirror(Axis::X, RIGHT, 4e5));
    let transform = Transform {
        scale: [2.0, 1.0, 1.0],
        ..Transform::default()
    };
    let object = ids[0];
    session
        .execute(Command::SetTransform { object, transform })
        .unwrap();
    let before = session.document().clone();
    let fix = Command::ApplyTransform {
        objects: ids,
        position: true,
        rotation: true,
        scale: true,
    };
    assert_eq!(session.execute(fix), Err(CoreError::ObjectOutOfRange));
    assert_eq!(session.document(), &before);
}

#[test]
fn values_outside_their_range_are_refused() {
    for offset in [f32::NAN, f32::INFINITY, -1.1e6] {
        let refused = mirror(Axis::X, RIGHT, offset).checked();
        assert!(matches!(refused, Err(CoreError::ValueOutOfRange { .. })));
    }
    // What it makes must also stay within reach.
    let source = Arc::new(cube(1.0).unwrap());
    let far = run_all(&source, &[mirror(Axis::X, RIGHT, 1e6)]);
    assert_eq!(far, Err(CoreError::ObjectOutOfRange));
}

#[test]
fn values_that_are_left_out_have_defaults() {
    let short: Modifier = serde_json::from_str(r#"{"kind":"mirror"}"#).unwrap();
    assert_eq!(short, mirror(Axis::X, RIGHT, 0.0));
    let json = serde_json::to_string(&short).unwrap();
    assert_eq!(
        json,
        r#"{"kind":"mirror","axis":"x","keep":"positive","offset":0.0}"#
    );
    let unknown = r#"{"kind":"mirror","angle":3}"#;
    assert!(serde_json::from_str::<Modifier>(unknown).is_err());
}

/// One cube in the middle, 2 m wide, and linked copies of it.
fn scene(count: usize) -> (Session, Vec<ObjectId>) {
    let mut document = Document::default();
    let first = document.add_mesh_object("shape.cube", cube(2.0).unwrap(), Transform::default());
    let mut session = Session::new(document);
    for number in 1..count {
        let offset = [0.0, 0.0, 10.0 * number as f32];
        let objects = vec![first];
        let linked = true;
        let copy = Command::DuplicateObjects {
            objects,
            offset,
            linked,
        };
        session.execute(copy).unwrap();
    }
    let ids = session.document().object_ids().collect();
    (session, ids)
}

fn add(session: &mut Session, objects: &[ObjectId], modifier: Modifier) {
    let objects = objects.to_vec();
    let command = Command::AddModifier { objects, modifier };
    session.execute(command).unwrap();
}

fn steps(session: &Session, id: ObjectId) -> Vec<(Modifier, bool)> {
    let object = session.document().object(id).unwrap();
    let steps = object.modifiers.iter();
    steps.map(|step| (step.modifier, step.enabled)).collect()
}

fn info(session: &Session, id: ObjectId) -> ObjectInfo {
    let infos = session.document().object_infos().unwrap();
    infos.into_iter().find(|info| info.id == id).unwrap()
}

#[test]
fn the_list_can_be_changed_step_by_step_and_back() {
    let (mut session, ids) = scene(1);
    let objects = || ids.clone();
    let [a, b, c] = [2.0, 5.0, 9.0].map(|offset| mirror(Axis::X, RIGHT, offset));
    for modifier in [a, b, c] {
        add(&mut session, &ids, modifier);
    }
    let own = |session: &Session| steps(session, ids[0]);
    let width = |session: &Session| info(session, ids[0]).size[0];
    assert_eq!(own(&session), [(a, true), (b, true), (c, true)]);
    let mut states = vec![session.document().clone()];
    let mut run = |session: &mut Session, command| {
        session.execute(command).unwrap();
        states.push(session.document().clone());
    };

    let (index, to) = (0, 2);
    let order = Command::MoveModifier {
        objects: objects(),
        index,
        to,
    };
    run(&mut session, order);
    assert_eq!(own(&session), [(b, true), (c, true), (a, true)]);
    let off = Command::SetModifierEnabled {
        objects: objects(),
        index: 1,
        enabled: false,
    };
    run(&mut session, off);
    assert_eq!(own(&session), [(b, true), (c, false), (a, true)]);
    let remove = Command::RemoveModifier {
        objects: objects(),
        index: 0,
    };
    run(&mut session, remove);
    assert_eq!(own(&session), [(c, false), (a, true)]);
    assert_eq!(width(&session), 6.0);
    let set = Command::SetModifier {
        objects: objects(),
        index: 1,
        modifier: b,
    };
    run(&mut session, set);
    assert_eq!(own(&session), [(c, false), (b, true)]);
    assert_eq!(width(&session), 12.0);

    for state in states.iter().rev().skip(1) {
        session.undo().unwrap().unwrap();
        assert_eq!(session.document(), state);
    }
    for state in &states[1..] {
        session.redo().unwrap().unwrap();
        assert_eq!(session.document(), state);
    }
}

#[test]
fn a_step_that_is_not_there_is_refused() {
    let (mut session, ids) = scene(2);
    add(&mut session, &ids[..1], mirror(Axis::X, RIGHT, 3.0));
    let before = session.document().clone();
    let (objects, index) = (ids, 0);
    let missing = CoreError::ModifierNotFound { index: 0 };
    for command in [
        // The second object has none.
        Command::RemoveModifier {
            objects: objects.clone(),
            index,
        },
        Command::SetModifierEnabled {
            objects: objects.clone(),
            index,
            enabled: false,
        },
        Command::MakeModifierPermanent {
            objects: objects.clone(),
            index,
        },
        Command::SetModifier {
            objects: objects.clone(),
            index,
            modifier: mirror(Axis::X, RIGHT, 1.0),
        },
    ] {
        assert_eq!(session.execute(command), Err(missing.clone()));
    }
    let to = 1;
    let far = Command::MoveModifier {
        objects: objects[..1].to_vec(),
        index,
        to,
    };
    let missing = CoreError::ModifierNotFound { index: 1 };
    assert_eq!(session.execute(far), Err(missing));
    assert_eq!(session.document(), &before);
}

#[test]
fn an_object_has_room_for_some_effects_only() {
    let (mut session, ids) = scene(1);
    for _ in 0..MAX_MODIFIERS {
        add(&mut session, &ids, mirror(Axis::X, RIGHT, 0.0));
    }
    let one_more = Command::AddModifier {
        objects: ids,
        modifier: mirror(Axis::X, RIGHT, 0.0),
    };
    let refused = Err(CoreError::TooManyModifiers { max: MAX_MODIFIERS });
    assert_eq!(session.execute(one_more), refused);
}

#[test]
fn a_result_that_would_fill_the_memory_is_refused() {
    assert_eq!(check_size([MAX_PARTS; 3], MAX_CORNERS), Ok(()));
    for place in 0..3 {
        let mut parts = [1; 3];
        parts[place] = MAX_PARTS + 1;
        assert_eq!(check_size(parts, 1), Err(CoreError::TooManyFaces));
    }
    let corners = check_size([1; 3], MAX_CORNERS + 1);
    assert_eq!(corners, Err(CoreError::TooManyFaces));
}

fn corners_in_the_world(session: &Session, id: ObjectId) -> BTreeSet<[i64; 3]> {
    let document = session.document();
    let transform = document.object(id).unwrap().transform;
    let points = document.mesh_of(id).unwrap().points().iter();
    let place = |point: &[f32; 3]| {
        let place = transform.apply(*point);
        place.map(|it| (f64::from(it) * 1000.0).round() as i64)
    };
    points.map(place).collect()
}

#[test]
fn fixing_the_transform_or_the_origin_moves_nothing_that_can_be_seen() {
    let shape = Shape::Cone {
        radius: 0.75,
        height: 2.0,
        segments: 5,
    };
    let cone = moved(&shape.mesh().unwrap(), [0.25, 0.5, 0.0]);
    let quarters = [
        [0.0; 3],
        [0.0, 0.0, 90.0],
        [90.0, 0.0, 180.0],
        [0.0, 270.0, 90.0],
    ];
    for degrees in quarters {
        for axis in [Axis::X, Axis::Y, Axis::Z] {
            for (keep, offset) in [(RIGHT, 0.25), (LEFT, 0.25), (RIGHT, 5.0)] {
                let mut document = Document::default();
                let transform = Transform {
                    position: [3.0, -1.0, 0.5],
                    scale: [2.0, 0.5, 1.5],
                    ..Transform::default()
                };
                let transform = transform.with_degrees(degrees).unwrap();
                let id = document.add_mesh_object("a", cone.clone(), transform);
                let mut session = Session::new(document);
                add(&mut session, &[id], mirror(axis, keep, offset));
                let seen = corners_in_the_world(&session, id);
                let close = |now: BTreeSet<[i64; 3]>| {
                    let is_near = |a: &[i64; 3]| {
                        let near = |b: &[i64; 3]| (0..3).all(|it| (a[it] - b[it]).abs() <= 1);
                        seen.iter().any(near)
                    };
                    now.len() == seen.len() && now.iter().all(is_near)
                };
                let objects = vec![id];
                for command in [
                    Command::SetOrigin {
                        objects: objects.clone(),
                        at: crate::edit::OriginAt::Center,
                    },
                    Command::ApplyTransform {
                        objects,
                        position: true,
                        rotation: true,
                        scale: true,
                    },
                ] {
                    session.execute(command).unwrap();
                    let now = corners_in_the_world(&session, id);
                    assert!(close(now), "{degrees:?} {axis:?} {keep:?} {offset}");
                }
                let object = session.document().object(id).unwrap();
                assert_eq!(object.transform, Transform::default());
            }
        }
    }
}

#[test]
fn a_mirror_that_would_lean_keeps_the_rotation() {
    let (mut session, ids) = scene(1);
    add(&mut session, &ids, mirror(Axis::X, RIGHT, 3.0));
    let (object, degrees) = (ids[0], [0.0, 0.0, 30.0]);
    let turn = Command::SetRotation { object, degrees };
    session.execute(turn).unwrap();
    let before = session.document().clone();
    let fix = |rotation, scale| Command::ApplyTransform {
        objects: ids.clone(),
        position: false,
        rotation,
        scale,
    };
    let refused = session.execute(fix(true, false));
    assert_eq!(refused, Err(CoreError::ModifierLeans));
    assert_eq!(session.document(), &before);
    // Around the axis across which it stands it cannot lean.
    let turn = Command::SetRotation {
        object,
        degrees: [30.0, 0.0, 0.0],
    };
    session.execute(turn).unwrap();
    session.execute(fix(true, false)).unwrap();
}

#[test]
fn joining_takes_the_results() {
    let (mut session, ids) = scene(2);
    add(&mut session, &ids[..1], mirror(Axis::X, RIGHT, 3.0));
    let join = Command::JoinObjects {
        objects: ids.clone(),
        into: ids[0],
    };
    session.execute(join).unwrap();
    let info = info(&session, ids[0]);
    assert_eq!(info.face_count, 18);
    assert_eq!((info.mesh_id, info.modifiers), (info.source_id, vec![]));
}

#[test]
fn what_is_selected_while_joining_stays_only_without_effects() {
    for has_effect in [false, true] {
        let (mut session, ids) = scene(2);
        if has_effect {
            add(
                &mut session,
                &ids[..1],
                Modifier::SmoothSurface { level: 1 },
            );
        }
        let (object, kind) = (ids[0], ElementKind::Edges);
        session
            .execute(Command::StartEditing { object, kind })
            .unwrap();
        let select = Command::SelectElements {
            elements: Elements::Edges([[0, 1]].into()),
            how: SelectHow::Replace,
        };
        session.execute(select).unwrap();
        let join = Command::JoinObjects {
            objects: ids.clone(),
            into: object,
        };
        session.execute(join).unwrap();
        // The edge between the two is cut in half by the effect, and the numbers go on behind it.
        let edit = session.document().edit().unwrap();
        assert_eq!(edit.elements.is_empty(), has_effect);
        assert!(
            edit.elements
                .fit(session.document().mesh_of(object).unwrap())
        );
    }
}

fn make_permanent(session: &mut Session, objects: &[ObjectId], index: u32) {
    let objects = objects.to_vec();
    let command = Command::MakeModifierPermanent { objects, index };
    session.execute(command).unwrap();
}

#[test]
fn what_is_made_permanent_looks_the_same_and_can_be_edited() {
    let (mut session, ids) = scene(1);
    let [a, b, c] = [3.0, 7.0, 15.0].map(|offset| mirror(Axis::X, RIGHT, offset));
    for modifier in [a, b, c] {
        add(&mut session, &ids, modifier);
    }
    let (objects, index) = (ids.clone(), 0);
    let enabled = false;
    let off = Command::SetModifierEnabled {
        objects,
        index,
        enabled,
    };
    session.execute(off).unwrap();
    let seen = corners_in_the_world(&session, ids[0]);
    let refused = Command::MakeModifierPermanent {
        objects: ids.clone(),
        index: 0,
    };
    assert_eq!(session.execute(refused), Err(CoreError::NothingChanges));

    // While it is edited, and with something selected whose number means nothing afterwards.
    let (object, kind) = (ids[0], ElementKind::Points);
    session
        .execute(Command::StartEditing { object, kind })
        .unwrap();
    let (elements, how) = (Elements::Points(vec![7]), SelectHow::Replace);
    session
        .execute(Command::SelectElements { elements, how })
        .unwrap();
    make_permanent(&mut session, &ids, 1);
    assert_eq!(corners_in_the_world(&session, ids[0]), seen);
    assert_eq!(steps(&session, ids[0]), [(a, false), (c, true)]);
    let edit = session.document().edit_info().unwrap().unwrap();
    assert_eq!((edit.points, edit.selected), (16, 0));
    session.undo().unwrap().unwrap();
    let edit = session.document().edit_info().unwrap().unwrap();
    assert_eq!((edit.points, edit.selected), (8, 1));
}

#[test]
fn linked_copies_stay_linked_if_they_go_the_same_way() {
    let (mut session, ids) = scene(4);
    let sources = |session: &Session| {
        let source = |id: &ObjectId| info(session, *id).source_id;
        ids.iter().map(source).collect::<Vec<_>>()
    };
    let shared = sources(&session)[0];
    add(&mut session, &ids, mirror(Axis::X, RIGHT, 3.0));
    // All of them: the shape itself changes.
    make_permanent(&mut session, &ids, 0);
    assert_eq!(sources(&session), [shared; 4]);
    session.undo().unwrap().unwrap();
    // Two of them: they part from the others, but not from each other.
    make_permanent(&mut session, &ids[1..3], 0);
    let now = sources(&session);
    assert_eq!((now[0], now[3], now[1]), (shared, shared, now[2]));
    assert_ne!(now[1], shared);
    let sizes = ids.iter().map(|&id| info(&session, id).size[0]);
    assert_eq!(sizes.collect::<Vec<_>>(), [8.0; 4]);
}

#[test]
fn pictures_have_no_effects() {
    let mut session = Session::default();
    session.execute(crate::examples::image_command()).unwrap();
    let id = session.document().object_ids().next().unwrap();
    let modifier = mirror(Axis::X, RIGHT, 3.0);
    let objects = vec![id];
    let refused = session.execute(Command::AddModifier { objects, modifier });
    assert!(matches!(refused, Err(CoreError::Image(_))), "{refused:?}");

    let mut document = session.document().clone();
    let enabled = true;
    let step = StackedModifier { modifier, enabled };
    document.object_mut(id).unwrap().modifiers.push(step);
    assert_eq!(
        opened(&document),
        Err(FileError::ImpossibleObject { id: id.0 })
    );
}

/// Everything that is seen, in the world.
fn seen(document: &Document) -> Vec<[f32; 3]> {
    let points = document.object_ids().flat_map(|id| {
        let transform = document.object(id).unwrap().transform;
        let mesh = document.evaluated(id).unwrap().mesh;
        mesh.points()
            .iter()
            .map(move |&point| transform.apply(point))
    });
    points.collect()
}

/// Whatever effects an object has: all of it looks the same afterwards, only larger or smaller.
#[test]
fn resized_as_a_whole_it_looks_the_same() {
    let (_, ids, group) = crate::examples::scene().unwrap();
    let mut count = 0;
    for command in crate::examples::commands(ids, group).unwrap() {
        let Command::AddModifier { modifier, .. } = &command else {
            continue;
        };
        count += 1;
        let (before, ..) = crate::examples::scene().unwrap();
        let mut session = Session::new(before);
        session.execute(command.clone()).unwrap();
        // One of them stands askew, and is stretched.
        let transform = Transform {
            scale: [1.5, 0.5, 1.0],
            ..Transform::at([0.3, 0.1, 0.0])
        };
        let turn = Command::SetTransform {
            object: ids[0],
            transform: transform.with_degrees([10.0, -20.0, 30.0]).unwrap(),
        };
        session.execute(turn).unwrap();
        let old = seen(session.document());
        for (factor, pivot) in [
            (0.001_f32, [0.0; 3]),
            (0.05, [1.0, 2.0, -3.0]),
            (4.0, [-1.0; 3]),
        ] {
            let resize = Command::ResizeWhole {
                objects: ids.to_vec(),
                factor,
                pivot,
            };
            session.execute(resize).unwrap();
            let new = seen(session.document());
            assert_eq!(new.len(), old.len(), "{modifier:?}");
            for (new, old) in new.iter().zip(&old) {
                for axis in 0..3 {
                    let expected = pivot[axis] + (old[axis] - pivot[axis]) * factor;
                    let reach = 1e-4 * factor.max(0.01);
                    let is_near = (new[axis] - expected).abs() < reach;
                    assert!(is_near, "{modifier:?}: {new:?} is not {expected} at {axis}");
                }
            }
            session.undo().unwrap();
        }
    }
    assert!(count > 10);
}

/// What is attached goes along, but only once.
#[test]
fn followers_are_resized_as_a_whole_with_their_leader() {
    let (mut session, ids) = scene(3);
    let wall = |thickness| Modifier::Thicken {
        thickness,
        side: WallSide::Inside,
    };
    add(&mut session, &ids, wall(0.2));
    let attach = Command::AttachObjects {
        objects: vec![ids[1]],
        to: ids[0],
    };
    session.execute(attach).unwrap();
    let resize = |factor| Command::ResizeWhole {
        objects: ids[..2].to_vec(),
        factor,
        pivot: [0.0; 3],
    };
    session.execute(resize(0.5)).unwrap();
    let step = |id| steps(&session, id)[0].0;
    assert_eq!(
        [step(ids[0]), step(ids[1]), step(ids[2])],
        [wall(0.1), wall(0.1), wall(0.2)]
    );
    let height = |id| session.document().object(id).unwrap().transform.position[2];
    assert_eq!(
        [height(ids[0]), height(ids[1]), height(ids[2])],
        [0.0, 5.0, 20.0]
    );
    for factor in [0.0, -1.0, f32::NAN, 1e30] {
        assert!(session.execute(resize(factor)).is_err(), "{factor}");
    }
}

/// Without the check that saving does.
fn opened(document: &Document) -> Result<Document, FileError> {
    let patch = crate::journal::Patch::between(&Document::default(), document);
    patch.applied_to(&Document::default())
}

#[test]
fn a_file_with_impossible_effects_is_damaged() {
    let (session, ids) = scene(1);
    let with = |modifiers: Vec<StackedModifier>| {
        let mut document = session.document().clone();
        document.object_mut(ids[0]).unwrap().modifiers = modifiers;
        opened(&document)
    };
    let step = |offset| StackedModifier {
        modifier: mirror(Axis::X, RIGHT, offset),
        enabled: true,
    };
    assert!(with(vec![step(3.0)]).is_ok());
    let damaged = Err(FileError::ImpossibleObject { id: ids[0].0 });
    for modifiers in [vec![step(0.0); 33], vec![step(-2e6)]] {
        assert_eq!(with(modifiers), damaged);
    }
    // One that cannot be calculated prevents nothing.
    let document = with(vec![step(1e6)]).unwrap();
    let infos = document.object_infos().unwrap();
    let problem = infos[0].modifiers[0].problem;
    assert_eq!(problem, Some(ModifierProblem::TooFar));
}

#[path = "copies_tests.rs"]
mod copies;

#[path = "deform_tests.rs"]
mod deform;
#[path = "round_edges_tests.rs"]
mod round_edges;
#[path = "simplify_tests.rs"]
mod simplify;
#[path = "smooth_surface_tests.rs"]
mod smooth_surface;
#[path = "thicken_tests.rs"]
mod thicken;
