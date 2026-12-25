//! Faces that come loose, and a surface that opens along edges.

use super::*;

fn split() -> Command {
    Command::SplitElements {}
}

/// The points at these places, in this order.
fn points_at(mesh: &MeshData, places: &[[f32; 3]]) -> Vec<u32> {
    let near = |a: &[f32; 3], b: &[f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
    let find = |place| mesh.points().iter().position(|it| near(it, place));
    places
        .iter()
        .map(|place| find(place).unwrap() as u32)
        .collect()
}

/// A line of edges through these places.
fn line(mesh: &MeshData, places: &[[f32; 3]]) -> Elements {
    let points = points_at(mesh, places);
    let edges = points.windows(2).map(|pair| [pair[0], pair[1]]);
    Elements::Edges(edges.collect())
}

fn open_edges(mesh: &MeshData) -> usize {
    let topology = Topology::of(mesh);
    let edges = 0..topology.edge_count() as u32;
    edges
        .filter(|&edge| topology.sides(edge).len() == 1)
        .count()
}

#[test]
fn faces_come_loose_and_stay_where_they_are() {
    for (shape, transform) in [
        (cube(1.0).unwrap(), Transform::default()),
        (cube(1.0).unwrap(), crooked()),
    ] {
        let mut session = edit(shape.clone(), transform);
        select(&mut session, Elements::Faces(vec![1, 2]));
        run(&mut session, split());
        let after = mesh(&session);
        // Six points around the two faces are there twice.
        assert_eq!((after.point_count(), after.face_count()), (14, 6));
        assert_eq!(after.points()[..8], *shape.points());
        assert_eq!(open_edges(after), 12);
        assert_eq!(*selected(&session), Elements::Faces(vec![1, 2]));
        assert_eq!(after.bounds(), shape.bounds());
        assert_eq!(fails(&mut session, split()), CoreError::CannotSplit);
        session.undo().unwrap().unwrap();
        assert_eq!(*mesh(&session), shape);
    }
    let mut session = edit(cylinder(), Transform::default());
    let cap = mesh(&session).faces().position(|face| face.len() == 12);
    select(&mut session, Elements::Faces(vec![cap.unwrap() as u32]));
    run(&mut session, split());
    assert_eq!(mesh(&session).point_count(), 36);
}

#[test]
fn what_only_touches_comes_loose_too() {
    let mut session = edit(hourglass(), Transform::default());
    select(&mut session, Elements::Faces((0..6).collect()));
    run(&mut session, split());
    assert_eq!(mesh(&session).point_count(), 16);
    assert!(is_closed(mesh(&session)));
    // A wire stays at the old point, and an edge with three faces loses one of them.
    let mut session = edit(with_loose_parts(), Transform::default());
    select(&mut session, Elements::Faces(vec![0]));
    run(&mut session, split());
    assert_eq!(mesh(&session).point_count(), 8);
    assert_eq!(mesh(&session).loose_edges(), [[2, 4], [4, 5]]);
    let mut session = edit(three_at_one_edge(), Transform::default());
    select(&mut session, Elements::Faces(vec![2]));
    run(&mut session, split());
    let after = mesh(&session);
    assert_eq!((after.point_count(), open_edges(after)), (7, 7));
}

#[test]
fn a_sheet_opens_along_a_line_of_edges() {
    let sheet = plane_grid(1.0, 4).unwrap();
    let row = [-0.25, 0.0, 0.25].map(|x| [x, 0.0, 0.0]);
    let mut session = edit(sheet.clone(), Transform::default());
    select(&mut session, line(&sheet, &row));
    run(&mut session, split());
    // Both ends stay joined, only the point between them comes apart.
    let after = mesh(&session);
    assert_eq!(counts(after), (26, 42, 16));
    assert_eq!(selected(&session).len(), 2);
    assert_eq!(*selected(&session), {
        let [a, _, b] = points_at(after, &row)[..] else {
            panic!("three points expected")
        };
        Elements::Edges(vec![[a.min(25), 25], [b.min(25), 25]]).tidied()
    });
    // The upper side is selected, and can be pulled away from the lower one.
    let offset = [0.0, 0.0, 0.3];
    let command = Command::SelectKind { kind: POINTS };
    run(&mut session, command);
    select(&mut session, Elements::Points(vec![25]));
    run(&mut session, Command::MoveElements { offset, soft: None });
    let after = mesh(&session);
    let topology = Topology::of(after);
    let above = topology.corners_at(25).iter().all(|&corner| {
        let points = topology.points(topology.face(corner)).iter();
        points
            .map(|&point| after.points()[point as usize][1])
            .sum::<f32>()
            > 0.0
    });
    assert!(above);
}

#[test]
fn a_cut_from_rim_to_rim_makes_two_pieces() {
    let sheet = plane_grid(1.0, 4).unwrap();
    let row = [-0.5, -0.25, 0.0, 0.25, 0.5].map(|y| [0.0, y, 0.0]);
    for kind in [EDGES, POINTS] {
        let mut session = edit(sheet.clone(), crooked());
        let line = line(&sheet, &row);
        select(&mut session, line);
        run(&mut session, Command::SelectKind { kind });
        run(&mut session, split());
        assert_eq!(counts(mesh(&session)), (30, 44, 16));
        // All of the new points, and only those.
        let points = selected(&session).turned_into(POINTS, &Topology::of(mesh(&session)));
        assert_eq!(points, Elements::Points((25..30).collect()));
        run(
            &mut session,
            Command::SelectBy {
                by: SelectBy::Linked,
            },
        );
        let faces = selected(&session).turned_into(FACES, &Topology::of(mesh(&session)));
        assert_eq!(faces.len(), 8);
    }
    // Around a body: the upper part is the new one.
    let mut session = edit_cube();
    let rim = Elements::Faces(vec![1]).turned_into(EDGES, &Topology::of(mesh(&session)));
    select(&mut session, rim);
    run(&mut session, split());
    assert_eq!(counts(mesh(&session)), (12, 16, 6));
    let faces = selected(&session).turned_into(FACES, &Topology::of(mesh(&session)));
    assert_eq!(faces, Elements::Faces(vec![1]));
}

#[test]
fn three_parts_come_apart_at_a_fork() {
    let sheet = plane_grid(1.0, 2).unwrap();
    let middle = points_at(&sheet, &[[0.0; 3]])[0];
    let ends = points_at(
        &sheet,
        &[[0.5, 0.0, 0.0], [-0.5, 0.0, 0.0], [0.0, 0.5, 0.0]],
    );
    let mut session = edit(sheet, Transform::default());
    let edges = ends.iter().map(|&end| [middle, end]);
    select(&mut session, Elements::Edges(edges.collect()));
    run(&mut session, split());
    // Two more in the middle and one more at every end.
    assert_eq!(mesh(&session).point_count(), 9 + 2 + 3);
    let fan = three_at_one_edge();
    let mut session = edit(fan, Transform::default());
    select(&mut session, Elements::Edges(vec![[0, 1]]));
    run(&mut session, split());
    assert_eq!(counts(mesh(&session)), (9, 9, 3));
}

#[test]
fn where_nothing_can_open_nothing_changes() {
    let mut session = edit_cube();
    assert_eq!(fails(&mut session, split()), CoreError::NoElements);
    // One edge alone is held at both ends.
    select(&mut session, Elements::Edges(vec![[4, 5]]));
    assert_eq!(fails(&mut session, split()), CoreError::CannotSplit);
    run(&mut session, Command::SelectKind { kind: FACES });
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    assert_eq!(fails(&mut session, split()), CoreError::CannotSplit);
    let mut session = edit(with_loose_parts(), Transform::default());
    select(&mut session, Elements::Edges(vec![[2, 4], [4, 5], [0, 1]]));
    assert_eq!(fails(&mut session, split()), CoreError::CannotSplit);
    let mut session = edit_cube();
    run(&mut session, Command::SetMirror { on: true });
    select(&mut session, Elements::Faces(vec![1]));
    assert_eq!(fails(&mut session, split()), CoreError::NotWithMirror);
}
