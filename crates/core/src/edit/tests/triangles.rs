//! Faces to triangles and back.

use super::*;
use crate::edit::mirror::Mirror;
use crate::edit::space::{area_normal, exact};

fn split(way: TriangleWay, height: f32) -> Command {
    Command::Triangulate { way, height }
}

fn corners() -> Command {
    split(TriangleWay::Corners, 0.0)
}

fn center() -> Command {
    split(TriangleWay::Center, 0.0)
}

fn join(limit: f32) -> Command {
    let (bend, slant) = (limit, limit);
    Command::JoinTriangles { bend, slant }
}

fn whole(mesh: MeshData, transform: Transform) -> Session {
    let mut session = edit(mesh, transform);
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    session
}

/// How many corners the faces have.
fn sizes(mesh: &MeshData) -> Vec<usize> {
    let mut sizes: Vec<_> = mesh.faces().map(<[u32]>::len).collect();
    sizes.sort_unstable();
    sizes
}

/// Twice the area of every face, seen from above.
fn areas(mesh: &MeshData) -> Vec<f64> {
    let place = |point: &u32| exact(mesh.points()[*point as usize]);
    let area = |face: &[u32]| area_normal(&face.iter().map(place).collect::<Vec<_>>()).z;
    mesh.faces().map(area).collect()
}

fn is_symmetric(mesh: &MeshData) -> bool {
    let topology = Topology::of(mesh);
    let mirror = Mirror::of(&topology);
    let edges = Elements::Edges(topology.edges().to_vec());
    let count = edges.len();
    (0..mesh.point_count() as u32).all(|point| mirror.image(point).is_some())
        && mirror.both(&mirror.leading(edges)).len() == count
}

/// One flat face around these places.
fn flat(outline: &[[f32; 2]]) -> MeshData {
    let points = outline.iter().map(|&[x, y]| [x, y, 0.0]).collect();
    let count = outline.len() as u32;
    MeshData::new(points, vec![0, count], (0..count).collect()).unwrap()
}

/// Like the letter L.
fn bent() -> MeshData {
    flat(&[
        [0.0, 0.0],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 2.0],
    ])
}

/// Like the letter U: from nowhere can all of it be seen.
fn hooked() -> MeshData {
    flat(&[
        [0.0, 0.0],
        [3.0, 0.0],
        [3.0, 2.0],
        [2.0, 2.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 2.0],
    ])
}

#[test]
fn everything_becomes_triangles_and_keeps_its_volume() {
    for shape in all_meshes() {
        for transform in [Transform::default(), crooked()] {
            for command in [corners(), center()] {
                let mut session = whole(shape.clone(), transform);
                let before = mesh(&session).clone();
                let has_others = before.faces().any(|face| face.len() > 3);
                if command == corners() && !has_others {
                    let error = fails(&mut session, command);
                    assert_eq!(error, CoreError::NothingChanges);
                    continue;
                }
                run(&mut session, command.clone());
                let after = mesh(&session);
                assert!(after.faces().all(|face| face.len() == 3));
                assert_near(volume(after), volume(&before));
                assert_eq!(is_closed(after), is_closed(&before));
                assert_eq!(after.loose_edges(), before.loose_edges());
                assert_eq!(selected(&session).len(), after.face_count());
                let points = match command == corners() {
                    true => before.point_count(),
                    false => before.point_count() + before.face_count(),
                };
                assert_eq!(after.point_count(), points);
                session.undo().unwrap().unwrap();
                assert_eq!(*mesh(&session), before);
            }
        }
    }
}

#[test]
fn others_keep_their_order_and_new_ones_come_last() {
    let smooth = vec![true, false, false, false, false, false];
    let mut session = edit(
        cube(1.0).unwrap().with_smooth(smooth).unwrap(),
        Transform::default(),
    );
    let before = mesh(&session).clone();
    select(&mut session, Elements::Faces(vec![0, 3]));
    run(&mut session, corners());
    let after = mesh(&session);
    let kept: Vec<_> = [1, 2, 4, 5]
        .map(|face| before.face(face).unwrap().to_vec())
        .into();
    let faces: Vec<_> = after.faces().map(<[u32]>::to_vec).collect();
    assert_eq!(faces[..4], kept);
    assert_eq!(*selected(&session), Elements::Faces(vec![4, 5, 6, 7]));
    let marks: Vec<_> = (0..8).map(|face| after.is_smooth(face)).collect();
    let expected = [false, false, false, false, true, true, false, false];
    assert_eq!(marks, expected);
}

#[test]
fn faces_that_bend_inwards_are_split_inside_their_outline() {
    let dart = flat(&[[0.0, 0.0], [2.0, -1.0], [0.0, 3.0], [-2.0, -1.0]]);
    for shape in [bent(), hooked(), dart] {
        let area: f64 = areas(&shape).iter().sum();
        let mut session = whole(shape, Transform::default());
        run(&mut session, corners());
        let parts = areas(mesh(&session));
        assert!(parts.iter().all(|&part| part > 0.0), "{parts:?}");
        assert_near(parts.iter().sum(), area);
    }
    // From the corner of an L both arms can be seen.
    let mut session = whole(bent(), Transform::default());
    run(&mut session, center());
    let parts = areas(mesh(&session));
    assert!(parts.len() == 6 && parts.iter().all(|&part| part > 0.0));
    assert_eq!(mesh(&session).points()[6], [0.5, 0.5, 0.0]);
    // A U has no such place and stays as it is.
    let mut session = whole(hooked(), Transform::default());
    assert_eq!(fails(&mut session, center()), CoreError::NothingChanges);
}

#[test]
fn a_face_with_four_corners_is_cut_the_short_way() {
    let kite = [[0.0, 0.0], [3.0, -0.5], [3.5, 0.0], [3.0, 0.5]];
    for first in 0..4 {
        let mut outline = kite;
        outline.rotate_left(first);
        let mut session = whole(flat(&outline), Transform::default());
        run(&mut session, corners());
        let topology = Topology::of(mesh(&session));
        let at = |place: [f32; 2]| outline.iter().position(|it| *it == place).unwrap() as u32;
        assert!(topology.edge_between(at(kite[1]), at(kite[3])).is_some());
    }
    // In a stretched object the other one is shorter.
    let transform = Transform {
        scale: [0.1, 1.0, 1.0],
        ..Transform::default()
    };
    let mut session = whole(flat(&kite), transform);
    run(&mut session, corners());
    let topology = Topology::of(mesh(&session));
    assert!(topology.edge_between(0, 2).is_some());
    // All squares of a sheet are cut the same way.
    let mut session = whole(plane_grid(1.0, 4).unwrap(), Transform::default());
    run(&mut session, corners());
    let mesh = mesh(&session);
    let slopes = Topology::of(mesh).edges().iter().fold([0; 2], |sum, ends| {
        let [a, b] = ends.map(|end| mesh.points()[end as usize]);
        let slope = (a[0] - b[0]) * (a[1] - b[1]);
        [
            sum[0] + u32::from(slope > 1e-3),
            sum[1] + u32::from(slope < -1e-3),
        ]
    });
    assert_eq!(slopes, [16, 0]);
}

#[test]
fn new_points_stand_out_in_metres() {
    let mut session = edit(cube(1.0).unwrap(), crooked());
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, split(TriangleWay::Center, 0.3));
    assert_eq!(counts(mesh(&session)), (9, 16, 9));
    let top = mesh(&session).points()[8];
    // The object is one and a half times as high as it was made.
    assert_near(f64::from(top[2]), 1.0 + 0.3 / 1.5);
    assert!(top[0].abs() < 1e-6 && top[1].abs() < 1e-6);
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, split(TriangleWay::Center, -0.3));
    assert_near(volume(mesh(&session)), 0.9);
}

#[test]
fn pairs_of_triangles_become_the_squares_they_were() {
    for (shape, transform) in [
        (cube(1.0).unwrap(), Transform::default()),
        (cube(1.0).unwrap(), crooked()),
        (plane_grid(2.0, 5).unwrap(), Transform::default()),
        (plane_grid(2.0, 5).unwrap(), crooked()),
        (hourglass(), Transform::default()),
    ] {
        let mut session = whole(shape.clone(), transform);
        run(&mut session, corners());
        run(&mut session, join(0.1));
        let after = mesh(&session);
        assert_eq!(counts(after), counts(&shape));
        assert!(after.faces().all(|face| face.len() == 4));
        assert_near(volume(after), volume(&shape));
        assert_eq!(selected(&session).len(), after.face_count());
        session.undo().unwrap().unwrap();
        assert_eq!(mesh(&session).face_count(), 2 * shape.face_count());
    }
}

#[test]
fn only_good_pairs_are_joined() {
    // Half a cap of a cylinder, a bend of 30 degrees, and one of 90.
    let mut session = whole(cylinder(), Transform::default());
    run(&mut session, corners());
    run(&mut session, join(0.1));
    let walls = mesh(&session).faces().filter(|face| face.len() == 4);
    assert_eq!(walls.count(), 12);
    assert!(sizes(mesh(&session)).iter().all(|&size| size < 5));

    let ramp = |rise: f32| {
        let points = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, rise],
        ];
        MeshData::new(points, vec![0, 3, 6], vec![0, 1, 2, 0, 2, 3]).unwrap()
    };
    let result = |mesh: MeshData, bend: f32, slant: f32| {
        let mut session = whole(mesh, Transform::default());
        let command = Command::JoinTriangles { bend, slant };
        session.execute(command)?;
        check(session.document());
        Ok(sizes(self::mesh(&session)))
    };
    let none = Err(CoreError::NothingChanges);
    assert_eq!(result(ramp(0.0), 0.0, 0.0), Ok(vec![4]));
    assert_eq!(result(ramp(0.5), 0.1, 1.0), none);
    assert_eq!(result(ramp(0.5), 1.0, 1.0), Ok(vec![4]));
    // Long and slanted: 45 degrees off.
    let leaning = flat(&[[0.0, 0.0], [1.0, 0.0], [2.0, 1.0], [1.0, 1.0]]);
    let mut session = whole(leaning, Transform::default());
    run(&mut session, corners());
    let leaning = mesh(&session).clone();
    assert_eq!(result(leaning.clone(), 0.1, 0.7), none);
    assert_eq!(result(leaning, 0.1, 0.8), Ok(vec![4]));
    // No corner may bend inwards, and an edge with three faces stays.
    let dart = flat(&[[0.0, 0.0], [2.0, -1.0], [0.0, 3.0], [-2.0, -1.0]]);
    let mut session = whole(dart, Transform::default());
    run(&mut session, corners());
    let limit = std::f32::consts::FRAC_PI_2;
    assert_eq!(fails(&mut session, join(limit)), CoreError::NothingChanges);
    let fan = three_at_one_edge();
    assert_eq!(result(fan, limit, limit), none);
}

#[test]
fn a_triangle_goes_to_its_best_partner() {
    // Three in a row: the last one makes a worse corner with the middle one.
    let points = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.6, 0.6, 0.0],
    ];
    for order in [[0, 1, 2], [2, 1, 0], [1, 2, 0]] {
        let faces = [[0, 1, 2], [0, 2, 3], [1, 4, 2]];
        let corners = order.map(|face| faces[face]).concat();
        let mesh_before = MeshData::new(points.clone(), vec![0, 3, 6, 9], corners).unwrap();
        let mut session = whole(mesh_before, Transform::default());
        run(&mut session, join(1.2));
        let after = mesh(&session);
        assert_eq!(sizes(after), [3, 4]);
        let square = after.faces().find(|face| face.len() == 4).unwrap();
        assert!(!square.contains(&4), "{order:?}");
    }
}

#[test]
fn faces_are_needed_and_limits_are_checked() {
    let mut session = edit(with_loose_parts(), Transform::default());
    for kind in [FACES, EDGES, POINTS] {
        run(&mut session, Command::SelectKind { kind });
        for command in [corners(), center(), join(0.5)] {
            assert_eq!(fails(&mut session, command), CoreError::NeedsFaces);
        }
    }
    select(&mut session, Elements::Edges(vec![[2, 4]]));
    assert_eq!(fails(&mut session, corners()), CoreError::NeedsFaces);
    select(&mut session, Elements::Faces(vec![0]));
    assert_eq!(fails(&mut session, join(0.5)), CoreError::NothingChanges);
    for limit in [-0.1, 2.0, f32::NAN] {
        assert_eq!(fails(&mut session, join(limit)), CoreError::AngleOutOfRange);
    }
    let error = fails(&mut session, split(TriangleWay::Center, f32::NAN));
    assert_eq!(error, CoreError::ObjectOutOfRange);
    // With other kinds the result is shown as such.
    let points = Elements::Points(vec![0, 1, 2, 3]);
    select(&mut session, points);
    run(&mut session, center());
    assert_eq!(selected(&session).len(), 5);
}

#[test]
fn with_a_mirror_both_sides_are_split_and_joined_alike() {
    for shape in [plane_grid(1.0, 4).unwrap(), cylinder(), cube(1.0).unwrap()] {
        let mut session = edit(shape, crooked());
        run(&mut session, Command::SetMirror { on: true });
        // What lies across the mirror cannot be cut evenly.
        let topology = Topology::of(mesh(&session));
        let x = |point: &u32| mesh(&session).points()[*point as usize][0];
        let is_beside = |face: &u32| topology.points(*face).iter().all(|point| x(point) > -1e-4);
        let beside: Vec<_> = (0..mesh(&session).face_count() as u32)
            .filter(is_beside)
            .collect();
        for command in [corners(), split(TriangleWay::Center, 0.1)] {
            let mut session = Session::new(session.document().clone());
            select(&mut session, Elements::Faces(beside.clone()));
            run(&mut session, command);
            assert!(is_symmetric(mesh(&session)));
            // No pair may be joined on one side only.
            if session.execute(join(1.5)).is_ok() {
                check(session.document());
                assert!(is_symmetric(mesh(&session)));
            }
        }
    }
}

/// Two triangles in one place that look to opposite sides are two: without one of them there would
/// be a hole.
#[test]
fn both_sides_of_a_fold_stay() {
    let square = flat(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    let both = vec![0, 1, 2, 3, 3, 2, 1, 0];
    let both = MeshData::new(square.points().to_vec(), vec![0, 4, 8], both).unwrap();
    let mut session = whole(both, Transform::default());
    run(&mut session, corners());
    let mut found = areas(mesh(&session));
    found.sort_unstable_by(f64::total_cmp);
    assert_eq!(found, [-1.0, -1.0, 1.0, 1.0]);

    // A cube with one corner pushed onto the one across a face: two faces share a triangle there.
    let mut session = whole(cube(1.0).unwrap(), Transform::default());
    let (elements, how) = (Elements::Points(vec![5]), SelectHow::Replace);
    run(&mut session, Command::SelectElements { elements, how });
    run(&mut session, Command::WeldPoints { to: 2 });
    let kind = ElementKind::Faces;
    run(&mut session, Command::SelectKind { kind });
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    let openings = |session: &Session| {
        let mesh = mesh(session);
        let topology = Topology::of(mesh);
        let edges = 0..topology.edge_count() as u32;
        edges
            .filter(|&edge| topology.sides(edge).len() % 2 == 1)
            .count()
    };
    assert_eq!(openings(&session), 0);
    run(&mut session, corners());
    assert_eq!(openings(&session), 0);
}
