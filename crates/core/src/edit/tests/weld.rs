//! Points that are pulled onto another one.

use super::*;

fn point_at(session: &Session, place: [f32; 3]) -> u32 {
    let near = |it: &[f32; 3]| (0..3).all(|axis| (it[axis] - place[axis]).abs() < 1e-5);
    mesh(session).points().iter().position(near).unwrap() as u32
}

fn pick(session: &mut Session, places: &[[f32; 3]]) {
    let points = places.iter().map(|&place| point_at(session, place));
    let points = points.collect();
    select(session, Elements::Points(points));
}

fn weld(session: &Session, place: [f32; 3]) -> Command {
    Command::WeldPoints {
        to: point_at(session, place),
    }
}

#[test]
fn a_point_becomes_one_with_another_that_stays() {
    for transform in [Transform::default(), crooked()] {
        let mut session = edit(cube(1.0).unwrap(), transform);
        pick(&mut session, &[[0.5, -0.5, 1.0]]);
        let command = weld(&session, [-0.5, -0.5, 1.0]);
        run(&mut session, command);
        // The two faces beside the edge are triangles now.
        assert_eq!(counts(mesh(&session)), (7, 11, 6));
        assert!(is_closed(mesh(&session)));
        let left = point_at(&session, [-0.5, -0.5, 1.0]);
        assert_eq!(*selected(&session), Elements::Points(vec![left]));
        session.undo().unwrap().unwrap();
        assert_eq!(*mesh(&session), cube(1.0).unwrap());
    }

    // Several go to the same one, across a face, and from wires as well.
    let mut session = edit_cube();
    pick(
        &mut session,
        &[[0.5, -0.5, 1.0], [0.5, 0.5, 1.0], [-0.5, 0.5, 1.0]],
    );
    let command = weld(&session, [-0.5, -0.5, 1.0]);
    run(&mut session, command);
    assert_eq!(mesh(&session).point_count(), 5);
    assert!(is_closed(mesh(&session)));
    let mut session = edit(with_loose_parts(), Transform::default());
    pick(&mut session, &[[5.0; 3]]);
    let command = weld(&session, [2.0, 1.0, 0.0]);
    let before = mesh(&session).point_count();
    run(&mut session, command);
    assert_eq!(mesh(&session).point_count(), before - 1);
}

#[test]
fn what_cannot_be_welded_is_refused() {
    let mut session = edit_cube();
    let to = |to| Command::WeldPoints { to };
    assert_eq!(fails(&mut session, to(0)), CoreError::NoElements);
    select(&mut session, Elements::Points(vec![3]));
    assert_eq!(fails(&mut session, to(8)), CoreError::NoSuchElement);
    assert_eq!(fails(&mut session, to(3)), CoreError::NothingChanges);
    run(&mut session, to(2));
    assert_eq!(session.repeat_last(), Err(CoreError::NothingToRepeat));
}

#[test]
fn both_sides_of_a_mirror_are_welded() {
    let sheet = || {
        let mut session = edit(plane_grid(1.0, 4).unwrap(), Transform::default());
        run(&mut session, Command::SetMirror { on: true });
        session
    };
    let has = |session: &Session, place: [f32; 3]| mesh(session).points().contains(&place);
    let mut session = sheet();
    pick(&mut session, &[[0.25, 0.25, 0.0]]);
    let command = weld(&session, [0.5, 0.25, 0.0]);
    run(&mut session, command);
    assert_eq!(mesh(&session).point_count(), 23);
    assert!(!has(&session, [0.25, 0.25, 0.0]) && !has(&session, [-0.25, 0.25, 0.0]));
    assert!(has(&session, [0.5, 0.25, 0.0]) && has(&session, [-0.5, 0.25, 0.0]));

    // Onto a point in the mirror both arrive, and onto its own image each goes halfway.
    let mut session = sheet();
    pick(&mut session, &[[0.25, 0.25, 0.0]]);
    let command = weld(&session, [0.0, 0.25, 0.0]);
    run(&mut session, command);
    assert_eq!(mesh(&session).point_count(), 23);
    let mut session = edit_cube();
    run(&mut session, Command::SetMirror { on: true });
    pick(&mut session, &[[0.5, -0.5, 1.0]]);
    let command = weld(&session, [-0.5, -0.5, 1.0]);
    run(&mut session, command);
    assert!(has(&session, [0.0, -0.5, 1.0]));
    assert_eq!(mesh(&session).point_count(), 7);

    // The middle cannot go to one side.
    let mut session = sheet();
    pick(&mut session, &[[0.0, 0.25, 0.0]]);
    let command = weld(&session, [0.25, 0.25, 0.0]);
    assert_eq!(fails(&mut session, command), CoreError::NotWithMirror);
    let command = weld(&session, [0.0, 0.5, 0.0]);
    run(&mut session, command);
    assert_eq!(mesh(&session).point_count(), 24);

    // Nor can one side go to the other, where its image would come towards it.
    let mut session = sheet();
    pick(&mut session, &[[0.25, 0.25, 0.0]]);
    let command = weld(&session, [-0.5, 0.0, 0.0]);
    assert_eq!(fails(&mut session, command), CoreError::NotWithMirror);
    run(&mut session, Command::SetMirror { on: false });
    pick(&mut session, &[[0.25, 0.25, 0.0]]);
    let command = weld(&session, [-0.5, 0.0, 0.0]);
    run(&mut session, command);
    assert_eq!(mesh(&session).point_count(), 24);
}

/// Flat triangles in the plane, seen from above.
fn sheet(places: &[[f32; 2]], faces: &[[u32; 3]]) -> MeshData {
    let points = places.iter().map(|&[x, y]| [x, y, 0.0]).collect();
    let starts = (0..=faces.len() as u32).map(|face| face * 3).collect();
    MeshData::new(points, starts, faces.concat()).unwrap()
}

/// What is left when one point is pulled onto the other, however the parts are numbered.
fn welded(before: &MeshData, from: usize, to: usize) -> MeshData {
    let places = [from, to].map(|point| before.points()[point]);
    let mut results = (0..24).map(|seed| {
        let mut session = edit(renumbered(before, seed), Transform::default());
        pick(&mut session, &places[..1]);
        let command = weld(&session, places[1]);
        run(&mut session, command);
        mesh(&session).clone()
    });
    let first = results.next().unwrap();
    for other in results {
        assert_eq!(looks(&other), looks(&first));
        assert_eq!(counts(&other), counts(&first));
    }
    first
}

#[test]
fn welding_across_an_edge_keeps_a_body_closed() {
    let shape = Shape::Icosphere {
        radius: 0.5,
        subdivisions: 2,
    };
    let ball = shape.mesh().unwrap();
    let topology = Topology::of(&ball);
    for edge in 0..topology.edge_count() as u32 {
        let far = topology.sides(edge).iter();
        let far: Vec<_> = far
            .map(|&side| topology.point(topology.previous(side)))
            .collect();
        let mut session = edit(ball.clone(), Transform::default());
        select(&mut session, Elements::Points(vec![far[0]]));
        run(&mut session, Command::WeldPoints { to: far[1] });
        assert!(is_closed(mesh(&session)), "edge {edge}");
        assert_eq!(counts(mesh(&session)), (41, 117, 78));
        assert!(mesh(&session).loose_edges().is_empty());
    }
}

#[test]
fn a_sheet_that_is_folded_keeps_one_face() {
    // Two triangles alone: one is left, and it is the one that was there.
    let places = [[0.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [1.0, 0.0], [-1.0, 1.0]];
    let two = [[0, 1, 2], [1, 0, 3]];
    let left = welded(&sheet(&places[..4], &two), 3, 2);
    assert_eq!(looks(&left), looks(&sheet(&places[..3], &two[..1])));
    let below = [[1, 0, 2], [0, 1, 3]];
    let left = welded(&sheet(&places[..4], &below), 3, 2);
    assert_eq!(looks(&left), looks(&sheet(&places[..3], &below[..1])));
    // With a neighbour: the outer one is folded back.
    let three = [[0, 1, 2], [1, 0, 3], [2, 1, 4]];
    let left = welded(&sheet(&places, &three), 3, 2);
    assert_eq!(counts(&left), (4, 5, 2));
    // The one with the neighbour is pulled: both still look to the same side.
    let left = welded(&sheet(&places, &three), 2, 3);
    assert_eq!(counts(&left), (4, 5, 2));
    let topology = Topology::of(&left);
    let shared = (0..5).filter(|&edge| topology.joined_sides(edge).is_some());
    assert_eq!(shared.count(), 1);
}

#[test]
fn a_notch_in_a_sheet_closes() {
    // Around the point in the middle, with a boundary from 1 over 2 to 3.
    let places = [
        [0.0, 0.0],
        [1.0, 1.0],
        [0.0, 1.5],
        [-1.0, 1.0],
        [-1.0, -1.0],
        [1.0, -1.0],
    ];
    let fan = [[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 5], [0, 5, 1]];
    let left = welded(&sheet(&places, &fan), 1, 3);
    assert_eq!(counts(&left), (4, 6, 3));
    let topology = Topology::of(&left);
    assert!((0..6).all(|edge| topology.sides(edge).len() <= 2));
}

#[test]
fn one_of_several_sheets_at_an_edge_stays_when_they_are_folded_together() {
    let places = [
        [0.0, 0.0],
        [0.0, 1.0],
        [1.0, 0.0],
        [-1.0, 0.0],
        [2.0, 0.0],
        [-2.0, 0.0],
    ];
    let four = [[0, 1, 3], [1, 0, 2], [0, 1, 5], [1, 0, 4]];
    let left = welded(&sheet(&places, &four), 2, 3);
    assert_eq!(counts(&left), (5, 7, 3));
}

#[test]
fn bodies_that_are_put_together_become_one() {
    let two = |apart: f32| {
        let cubes = [0.0, apart].map(|x| {
            let one = cube(1.0).unwrap();
            let points = one.points().iter().map(|&[a, y, z]| [a + x, y, z]);
            one.with_points(points.collect()).unwrap()
        });
        let points = cubes.iter().flat_map(|it| it.points()).copied();
        let corners = cubes[0].corners().iter().copied();
        let corners = corners.clone().chain(corners.map(|point| point + 8));
        let starts = (0..=12).map(|face| face * 4).collect();
        MeshData::new(points.collect(), starts, corners.collect()).unwrap()
    };
    for seed in 0..12 {
        // No wall stays between them.
        let near = Command::MergeNearPoints { distance: 0.001 };
        let mut session = edit(renumbered(&two(1.0005), seed), Transform::default());
        run(&mut session, near.clone());
        assert_eq!(counts(mesh(&session)), (12, 20, 10));
        assert!(is_closed(mesh(&session)));

        // A cube with a second skin that looks inwards, as some files bring it.
        let skins = two(0.0);
        let mut corners = skins.corners().to_vec();
        corners[24..].chunks_mut(4).for_each(<[u32]>::reverse);
        let starts = skins.face_starts().to_vec();
        let skins = MeshData::new(skins.points().to_vec(), starts, corners).unwrap();
        let mut session = edit(renumbered(&skins, seed), Transform::default());
        run(&mut session, near);
        assert_eq!(looks(mesh(&session)), looks(&cube(1.0).unwrap()));
    }
}

#[test]
fn a_face_that_had_a_back_keeps_it() {
    let places = [
        [0.0, 0.0],
        [1.0, 0.0],
        [0.0, 1.0],
        [3.0, 0.0],
        [4.0, 0.0],
        [3.0, 1.0],
    ];
    let faces = [[0, 1, 2], [2, 1, 0], [3, 4, 5]];
    let left = welded(&sheet(&places, &faces), 1, 3);
    assert_eq!(counts(&left), (5, 6, 3));
}
