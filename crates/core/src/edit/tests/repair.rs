//! `object.repair`: whole objects that become solid bodies.

use super::*;
use crate::edit::Repair;

/// One object for each mesh, none of them edited.
fn objects(meshes: Vec<MeshData>) -> (Session, Vec<ObjectId>) {
    let mut document = Document::default();
    let ids = meshes.into_iter().map(|mesh| {
        let place = Transform::at([1.0, -2.0, 0.5]);
        document.add_mesh_object("object.unnamed", mesh, place)
    });
    let ids = ids.collect();
    (Session::new(document), ids)
}

fn mesh_of(session: &Session, id: ObjectId) -> &MeshData {
    let document = session.document();
    document.mesh(document.object(id).unwrap().mesh).unwrap()
}

fn with_repair(mesh: MeshData, repair: Repair) -> MeshData {
    let (mut session, objects) = objects(vec![mesh]);
    let id = objects[0];
    run(&mut session, Command::RepairObjects { objects, repair });
    let again = Command::RepairObjects {
        objects: vec![id],
        repair,
    };
    assert_eq!(fails(&mut session, again), CoreError::NothingChanges);
    mesh_of(&session, id).clone()
}

fn is_not_repaired(mesh: &MeshData, repair: Repair) {
    let (mut session, objects) = objects(vec![mesh.clone()]);
    let command = Command::RepairObjects { objects, repair };
    assert_eq!(fails(&mut session, command), CoreError::NothingChanges);
}

fn without(mesh: &MeshData, faces: &[usize]) -> MeshData {
    let faces = mesh
        .faces()
        .enumerate()
        .filter(|(face, _)| !faces.contains(face));
    let faces: Vec<_> = faces.map(|(_, corners)| corners.to_vec()).collect();
    from_faces(mesh.points().to_vec(), &faces)
}

fn from_faces(points: Vec<[f32; 3]>, faces: &[Vec<u32>]) -> MeshData {
    let mut starts = vec![0];
    for face in faces {
        starts.push(starts[starts.len() - 1] + face.len() as u32);
    }
    MeshData::new(points, starts, faces.concat()).unwrap()
}

/// Each face with points of its own.
fn taken_apart(mesh: &MeshData) -> MeshData {
    let corners = mesh.corners().iter();
    let points = corners
        .map(|&corner| mesh.points()[corner as usize])
        .collect();
    let mut next = 0..mesh.corners().len() as u32;
    let faces = mesh
        .faces()
        .map(|face| next.by_ref().take(face.len()).collect());
    from_faces(points, &faces.collect::<Vec<_>>())
}

fn moved(mesh: &MeshData, by: [f32; 3]) -> MeshData {
    let place = |point: &[f32; 3]| std::array::from_fn(|axis| point[axis] + by[axis]);
    mesh.with_points(mesh.points().iter().map(place).collect())
        .unwrap()
}

#[test]
fn openings_get_lids() {
    let whole = cube(1.0).unwrap();
    for faces in [vec![1], vec![3], vec![0, 1], vec![2, 4]] {
        let new = with_repair(without(&whole, &faces), Repair::CloseHoles);
        assert!(is_closed(&new), "{faces:?}");
        assert_near(volume(&new), 1.0);
    }
    for whole in [whole.clone(), touching_cubes(), nested_cubes(&[2.0, 1.0])] {
        is_not_repaired(&whole, Repair::CloseHoles);
    }
}

#[test]
fn faces_that_lie_side_by_side_grow_together() {
    let whole = cube(1.0).unwrap();
    let loose = taken_apart(&whole);
    let new = with_repair(loose.clone(), Repair::CloseHoles);
    assert_eq!(counts(&new), (8, 12, 6));
    assert!(is_closed(&new));
    assert_near(volume(&new), 1.0);
    // Also when they do not quite meet, and one of them shows its back.
    let mut points = loose.points().to_vec();
    for (number, point) in points.iter_mut().enumerate() {
        point[number % 3] += 2e-5 * (number % 5) as f32;
    }
    let mut faces: Vec<_> = loose.faces().map(<[u32]>::to_vec).collect();
    faces[2].reverse();
    let new = with_repair(from_faces(points, &faces), Repair::CloseHoles);
    assert_eq!(counts(&new), (8, 12, 6));
    assert!((volume(&new) - 1.0).abs() < 1e-3);
    // Parts that are whole stay two, however near they are.
    let near = together(&[whole.clone(), moved(&whole, [1.00001, 0.0, 0.0])]);
    is_not_repaired(&near, Repair::CloseHoles);
}

#[test]
fn walls_inside_disappear() {
    // Two rooms, side by side, with a wall between them.
    let points = (0..12).map(|it| [it / 4, it / 2 % 2, it % 2].map(|x| x as f32));
    let face = |corners: [u32; 4]| corners.to_vec();
    let room = |x: u32| {
        let [a, b, c, d] = [4 * x, 4 * x + 1, 4 * x + 2, 4 * x + 3];
        [
            face([a, a + 4, b + 4, b]),
            face([c, d, d + 4, c + 4]),
            face([a, c, c + 4, a + 4]),
            face([b, b + 4, d + 4, d]),
        ]
    };
    let mut faces = [room(0), room(1)].concat();
    faces.extend([face([4, 5, 7, 6]), face([0, 1, 3, 2]), face([8, 10, 11, 9])]);
    let points: Vec<_> = points.collect();
    // Also if the last outer one is missing: the one between them is an outer one until there is a
    // lid.
    for faces in [&faces[..], &faces[..10]] {
        let new = with_repair(from_faces(points.clone(), faces), Repair::CloseHoles);
        assert!(is_closed(&new));
        assert_near(volume(&new), 2.0);
        assert_eq!(new.face_count(), 10);
    }
}

#[test]
fn faces_look_outwards_again() {
    let whole = cube(1.0).unwrap();
    let flipped = |mesh: &MeshData, which: &[usize]| {
        let turn = |(number, face): (usize, &[u32])| {
            let mut face = face.to_vec();
            if which.contains(&number) {
                face.reverse();
            }
            face
        };
        let faces: Vec<_> = mesh.faces().enumerate().map(turn).collect();
        from_faces(mesh.points().to_vec(), &faces)
    };
    for faces in [vec![0], vec![1, 2, 5], (0..6).collect()] {
        // Also when the faces only lie side by side.
        for mesh in [whole.clone(), taken_apart(&whole)] {
            let new = with_repair(flipped(&mesh, &faces), Repair::FixFacing);
            assert_eq!(looks(&new), looks(&whole));
            assert_eq!(new.point_count(), mesh.point_count());
        }
    }
    // A hollow stays one.
    let nested = nested_cubes(&[2.0, 1.0]);
    let hollow = flipped(&nested, &[6, 7, 8, 9, 10, 11]);
    let new = with_repair(flipped(&hollow, &[2, 9]), Repair::FixFacing);
    assert_near(volume(&new), 7.0);
    for right in [whole, nested, hollow] {
        is_not_repaired(&right, Repair::FixFacing);
    }
}

#[test]
fn parts_in_each_other_become_one_body() {
    let whole = cube(1.0).unwrap();
    for (by, expected) in [([0.5; 3], 1.875), ([0.5, 0.0, 0.0], 1.5), ([0.0; 3], 1.0)] {
        let parts = together(&[whole.clone(), moved(&whole, by)]);
        let new = with_repair(parts, Repair::JoinPieces);
        assert!(is_closed(&new), "{by:?}");
        assert_near(volume(&new), expected);
    }
    // Parts that do not reach each other, and one that is open.
    let apart = together(&[whole.clone(), moved(&whole, [1.5, 0.0, 0.0])]);
    let open = together(&[without(&whole, &[1]), moved(&whole, [0.5; 3])]);
    for mesh in [whole, apart, open] {
        is_not_repaired(&mesh, Repair::JoinPieces);
    }
}

#[test]
fn linked_copies_change_along_and_the_others_do_not_matter() {
    let (whole, open) = (cube(1.0).unwrap(), without(&cube(1.0).unwrap(), &[1]));
    let (mut session, ids) = objects(vec![open, whole]);
    let copy = Command::DuplicateObjects {
        objects: vec![ids[0]],
        offset: [3.0, 0.0, 0.0],
        linked: true,
    };
    run(&mut session, copy);
    let all: Vec<_> = session.document().objects().map(|(id, _)| id).collect();
    assert_eq!(all.len(), 3);
    let repair = |objects| Command::RepairObjects {
        objects,
        repair: Repair::CloseHoles,
    };
    // All of them, or only the copy.
    for objects in [all.clone(), vec![all[2]]] {
        run(&mut session, repair(objects));
        for id in &all {
            assert!(is_closed(mesh_of(&session, *id)));
        }
        let mesh = |id: ObjectId| session.document().object(id).unwrap().mesh;
        assert_eq!(mesh(all[0]), mesh(all[2]));
        session.undo().unwrap();
        assert!(!is_closed(mesh_of(&session, all[0])));
    }
    assert_eq!(
        fails(&mut session, repair(vec![all[1]])),
        CoreError::NothingChanges
    );
    assert_eq!(
        fails(&mut session, repair(vec![])),
        CoreError::NothingSelected
    );
}

/// The numbers of what was selected mean something else afterwards.
#[test]
fn nothing_stays_selected_in_a_repaired_object() {
    let mut session = edit(without(&cube(1.0).unwrap(), &[1]), Transform::default());
    let id = session.document().editing().unwrap().object;
    select(&mut session, Elements::Faces(vec![0, 4]));
    let repair = Command::RepairObjects {
        objects: vec![id],
        repair: Repair::CloseHoles,
    };
    run(&mut session, repair);
    assert_eq!(session.document().editing().unwrap().object, id);
    assert!(selected(&session).is_empty());
    assert!(is_closed(mesh(&session)));
}
