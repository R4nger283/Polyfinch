//! Mirror editing where it is not enough to look for the point on the other side: bodies that
//! touch, and tools that join what lies on both sides.

use super::mirror::{at, is_symmetric, mirrored, pick};
use super::*;
use crate::edit::mirror::Mirror;

fn shifted(mesh: &MeshData, by: [f32; 3]) -> MeshData {
    let points = mesh.points().iter();
    let points = points.map(|point| std::array::from_fn(|axis| point[axis] + by[axis]));
    mesh.with_points(points.collect()).unwrap()
}

fn cubes(at: &[[f32; 3]]) -> MeshData {
    let cube = cube(1.0).unwrap();
    together(&at.iter().map(|&by| shifted(&cube, by)).collect::<Vec<_>>())
}

/// A mesh and its mirror image, not joined where they meet.
fn twice(mesh: &MeshData) -> MeshData {
    let points = mesh.points().iter().map(|&[x, y, z]| [-x, y, z]);
    let corners = mesh.faces().flat_map(|face| face.iter().rev().copied());
    let starts = mesh.face_starts().to_vec();
    let image = MeshData::new(points.collect(), starts, corners.collect()).unwrap();
    let image = image.with_loose_edges(mesh.loose_edges().to_vec()).unwrap();
    together(&[mesh.clone(), image])
}

/// How many points lie on either side.
fn sides_of(mesh: &MeshData) -> [usize; 2] {
    [1.0, -1.0].map(|side| {
        let points = mesh.points().iter();
        points.filter(|point| point[0] * side > 1e-4).count()
    })
}

/// Bodies that touch have several points at one place; each of them has the right image.
#[test]
fn bodies_that_touch_have_an_image_each() {
    let bodies = [
        // Side by side: once with one body in the middle, once with two that meet in the mirror.
        cubes(&[[-1.0, 0.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0]]),
        cubes(&[[0.5, 0.0, 0.0], [-0.5, 0.0, 0.0]]),
        // On each other, and four around one edge.
        cubes(&[[0.0; 3], [0.0, 0.0, 1.0], [0.0, 0.0, 2.0]]),
        cubes(&[
            [0.5, 0.0, 0.0],
            [-0.5, 0.0, 0.0],
            [-0.5, 0.0, 1.0],
            [0.5, 0.0, 1.0],
        ]),
        // The very same place.
        cubes(&[[0.0; 3], [0.0; 3]]),
        cubes(&[[0.0; 3], [0.0; 3], [0.0; 3]]),
        together(&[plane_grid(1.0, 4).unwrap(), plane_grid(1.0, 4).unwrap()]),
        twice(&shifted(&hourglass(), [0.5, 0.0, 0.0])),
        twice(&with_loose_parts()),
        twice(&three_at_one_edge()),
    ];
    for (number, body) in bodies.iter().enumerate() {
        assert!(is_symmetric(body), "{number}");
        let topology = Topology::of(body);
        let mirror = Mirror::of(&topology);
        for point in 0..body.point_count() as u32 {
            let image = mirror.image(point).unwrap();
            assert_eq!(mirror.image(image), Some(point), "{number}: {point}");
        }
        for face in 0..body.face_count() as u32 {
            let image = mirror.image_of_face(face).unwrap();
            assert_eq!(mirror.image_of_face(image), Some(face), "{number}: {face}");
        }
        // Selecting and moving any one of them takes its image along.
        for face in 0..body.face_count() as u32 {
            let mut session = mirrored(body.clone(), FACES);
            select(&mut session, Elements::Faces(vec![face]));
            let offset = [0.125, 0.25, 0.5];
            if session
                .execute(Command::MoveElements { offset, soft: None })
                .is_ok()
            {
                check(session.document());
                assert!(is_symmetric(mesh(&session)), "{number}: {face}");
            }
        }
    }
}

#[test]
fn joined_boxes_change_on_both_sides() {
    let mut document = Document::default();
    let ids = [0.0, -1.0, 1.0].map(|x| {
        let place = Transform::at([x, 0.0, 0.0]);
        document.add_mesh_object("shape.cube", cube(1.0).unwrap(), place)
    });
    let mut session = Session::new(document);
    let objects = ids.to_vec();
    run(
        &mut session,
        Command::JoinObjects {
            objects,
            into: ids[0],
        },
    );
    let object = ids[0];
    run(
        &mut session,
        Command::StartEditing {
            object,
            kind: FACES,
        },
    );
    run(&mut session, Command::SetMirror { on: true });
    for place in [[-1.0, 0.0, 1.0], [1.0, 0.0, 1.0], [-1.5, 0.0, 0.5]] {
        pick(&mut session, FACES, place);
        let info = session.document().edit_info().unwrap().unwrap();
        assert_eq!(info.selected, 2, "{place:?}");
        run(&mut session, extrude(0.5));
        assert!(is_symmetric(mesh(&session)), "{place:?}");
        let [right, left] = sides_of(mesh(&session));
        assert_eq!(right, left);
        assert_eq!(right, 12 + 4);
        session.undo().unwrap().unwrap();
    }
}

/// Two faces that lie on each other in the mirror are images of each other, not each of itself.
#[test]
fn faces_that_touch_in_the_mirror_are_split_alike() {
    // Bent inwards, so that there is more than one way to split it.
    let around = [
        [0.0, 0.0],
        [3.0, 0.0],
        [3.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 3.0],
    ];
    let points = around.iter().map(|&[y, z]| [0.0, y, z]).collect();
    let face = MeshData::new(points, vec![0, 6], (0..6).collect()).unwrap();
    for way in [TriangleWay::Corners, TriangleWay::Center] {
        let mut session = mirrored(twice(&face), FACES);
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        let height = if way == TriangleWay::Center { 0.1 } else { 0.0 };
        run(&mut session, Command::Triangulate { way, height });
        assert!(mesh(&session).face_count() >= 8);
        assert!(is_symmetric(mesh(&session)), "{way:?}");
    }
}

/// A gap in the middle of a wall, however narrow, stays one.
#[test]
fn a_narrow_gap_does_not_close() {
    for size in [1.0_f32, 4.0, 10.0, 100.0] {
        for part in [0.9e-4, 0.9e-5, 4e-6] {
            let gap = size * part;
            let across = [-size / 2.0, -gap, gap, size / 2.0];
            let points = across.iter().flat_map(|&x| [[x, 0.0, 0.0], [x, 1.0, 0.0]]);
            let corners = vec![0, 2, 3, 1, 4, 6, 7, 5];
            let wall = MeshData::new(points.collect(), vec![0, 4, 8], corners).unwrap();
            let mut session = mirrored(wall.clone(), FACES);
            select(&mut session, Elements::Faces(vec![1]));
            let info = session.document().edit_info().unwrap().unwrap();
            assert_eq!(info.selected, 2);
            let offset = [0.0, 0.0, 0.5];
            run(&mut session, Command::MoveElements { offset, soft: None });
            for (before, after) in wall.points().iter().zip(mesh(&session).points()) {
                assert_eq!(before[0], after[0], "{size} m, {gap} m");
                assert_eq!(after[2], 0.5);
            }
        }
    }
    // What rounding has left beside the mirror still is in it.
    let mut points = plane_grid(1.0, 2).unwrap().points().to_vec();
    let in_middle = points.iter().position(|&[x, ..]| x == 0.0).unwrap();
    points[in_middle][0] = 1e-7;
    let sheet = plane_grid(1.0, 2).unwrap().with_points(points).unwrap();
    let mut session = mirrored(sheet, POINTS);
    select(&mut session, Elements::Points(vec![in_middle as u32]));
    let offset = [0.2, 0.0, 0.1];
    run(&mut session, Command::MoveElements { offset, soft: None });
    assert!(mesh(&session).points()[in_middle][0].abs() <= 1e-7);
}

/// Models from elsewhere often have a middle line that is not quite in the middle.
#[test]
fn a_seam_beside_the_middle_is_held_as_well() {
    let even = plane_grid(1.0, 4).unwrap();
    let seam = (0_u32..).zip(even.points()).filter(|(_, at)| at[0] == 0.0);
    let seam: Vec<_> = seam.map(|(number, _)| number).collect();
    assert_eq!(seam.len(), 5);
    // All on one side, or in a zigzag: none of them has a partner over there.
    for sides in [[1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]] {
        for (size, part) in [1.0_f32, 10.0].into_iter().flat_map(|size| {
            let parts = [2e-5_f32, 5e-5, 9e-5];
            parts.map(|part| (size, part))
        }) {
            let what = format!("{size} m, {part}, {sides:?}");
            let points = even.points().iter();
            let mut points: Vec<_> = points.map(|at| at.map(|it| it * size)).collect();
            for (&number, side) in seam.iter().zip(sides.iter().cycle()) {
                points[number as usize][0] = side * part * size;
            }
            let sheet = even.with_points(points).unwrap();
            assert!(is_symmetric(&sheet), "{what}");

            // Along the mirror it goes, away from it it does not.
            let mut session = mirrored(sheet.clone(), POINTS);
            select(&mut session, Elements::Points(seam.clone()));
            let offset = [0.2 * size, 0.0, 0.1 * size];
            run(&mut session, Command::MoveElements { offset, soft: None });
            for &number in &seam {
                let [x, _, z] = mesh(&session).points()[number as usize];
                assert_eq!([x, z], [0.0, 0.1 * size], "{what}");
            }

            // Whatever touches it takes its image along.
            let mut session = mirrored(sheet, FACES);
            for face in 0..16 {
                select(&mut session, Elements::Faces(vec![face]));
                let info = session.document().edit_info().unwrap().unwrap();
                assert_eq!(info.selected, 2, "{what}: {face}");
                run(&mut session, extrude(0.1 * size));
                assert!(is_symmetric(mesh(&session)), "{what}: {face}");
                session.undo().unwrap().unwrap();
            }
        }
    }
}

/// Narrow faces that end in the mirror are still on one side each.
#[test]
fn narrow_faces_beside_the_mirror_are_two() {
    for part in [3e-4_f32, 1.5e-4, 5e-5, 1.5e-5] {
        let across = [-0.5, -part, 0.0, part, 0.5];
        let points = across.iter().flat_map(|&x| [[x, 0.0, 0.0], [x, 1.0, 0.0]]);
        let corners = (0..4).flat_map(|at| [2 * at, 2 * at + 2, 2 * at + 3, 2 * at + 1]);
        let starts = (0..=4).map(|face| 4 * face).collect();
        let sheet = MeshData::new(points.collect(), starts, corners.collect()).unwrap();
        for face in [1, 2] {
            let mut session = mirrored(sheet.clone(), FACES);
            select(&mut session, Elements::Faces(vec![face]));
            let info = session.document().edit_info().unwrap().unwrap();
            assert_eq!(info.selected, 2);
            // The middle is that of the leading side, not of both.
            let side = if face == 1 { -1.0 } else { 1.0 };
            let middle = info.middle.unwrap()[0] * side;
            assert!((middle / part - 0.5).abs() < 1e-3, "{part}: {middle}");
        }
    }
}

/// With one point that all faces share, looking for the image of each face must not look at all
/// of them.
#[test]
fn a_point_with_very_many_faces_takes_no_longer() {
    let count = 20_000_u32;
    let around = (0..count).map(|step| {
        let angle = (f64::from(step) + 0.5) / f64::from(count) * std::f64::consts::TAU;
        [angle.cos() as f32, angle.sin() as f32, 0.0]
    });
    let points = [[0.0; 3]].into_iter().chain(around).collect();
    let corners = (0..count).flat_map(|step| [0, step + 1, (step + 1) % count + 1]);
    let starts = (0..=count).map(|face| face * 3).collect();
    let fan = MeshData::new(points, starts, corners.collect()).unwrap();
    let mut session = mirrored(fan, FACES);
    // Minutes if it did, in a build for tests.
    let begin = std::time::Instant::now();
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    assert_eq!(selected(&session).len(), count as usize / 2 + 1);
    assert!(begin.elapsed().as_secs() < 20);
}

#[test]
fn near_points_become_one_on_both_sides() {
    // Two lines of points that lie near each other on the right, and the same on the left.
    let across = [-1.0, -0.6, -0.5, 0.0, 0.5, 0.6, 1.0_f32];
    let points = across.iter().flat_map(|&x| [[x, 0.0, 0.0], [x, 1.0, 0.0]]);
    let corners = (0..6_u32).flat_map(|at| [2 * at, 2 * at + 2, 2 * at + 3, 2 * at + 1]);
    let starts = (0..=6).map(|face| 4 * face).collect();
    let strip = MeshData::new(points.collect(), starts, corners.collect()).unwrap();
    let mut session = mirrored(strip, POINTS);
    select(&mut session, Elements::Points(vec![8, 9, 10, 11]));
    run(&mut session, Command::MergeNearPoints { distance: 0.2 });
    assert!(is_symmetric(mesh(&session)));
    let mut across: Vec<_> = mesh(&session).points().iter().map(|it| it[0]).collect();
    across.sort_by(f32::total_cmp);
    across.dedup();
    assert_eq!(across, [-1.0, -0.55, 0.0, 0.55, 1.0]);

    // Nothing selected: all of it, also where the images meet in the mirror.
    for (squares, distance) in [(4, 0.3), (5, 0.21), (5, 0.3), (9, 0.25), (8, 0.5)] {
        for transform in [Transform::default(), crooked()] {
            let mut session = edit(plane_grid(1.0, squares).unwrap(), transform);
            run(&mut session, Command::SetMirror { on: true });
            let before = mesh(&session).point_count();
            run(&mut session, Command::MergeNearPoints { distance });
            assert!(mesh(&session).point_count() < before);
            assert!(is_symmetric(mesh(&session)), "{squares}, {distance}");
        }
    }
    // Without a mirror nothing has changed: the first point of a row stays, the next joins it.
    let mut session = edit(plane_grid(1.0, 4).unwrap(), Transform::default());
    run(&mut session, Command::MergeNearPoints { distance: 0.26 });
    assert!(!is_symmetric(mesh(&session)));
}

#[test]
fn flat_places_become_one_face_on_both_sides() {
    let flat = |angle| Command::DissolveFlat { angle };
    // Eight sides of which two always fit together: which two depends on where one begins.
    let round = Shape::Cylinder {
        radius: 0.5,
        height: 1.0,
        segments: 8,
    };
    let mut session = mirrored(round.mesh().unwrap(), FACES);
    run(&mut session, flat(0.8));
    assert!(is_symmetric(mesh(&session)));
    assert!(mesh(&session).face_count() < 10);

    // What runs through the mirror becomes one face, not one on each side.
    let mut session = mirrored(cube(1.0).unwrap(), FACES);
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, Command::SubdivideElements { cuts: 3 });
    run(&mut session, flat(0.0));
    assert_eq!(counts(mesh(&session)), (8, 12, 6));
    let mut session = mirrored(plane_grid(1.0, 5).unwrap(), FACES);
    run(&mut session, flat(0.0));
    assert_eq!(counts(mesh(&session)), (4, 4, 1));
    // A roof: the ridge in the mirror stays, each side becomes one.
    let sheet = plane_grid(1.0, 4).unwrap();
    let points = sheet.points().iter().map(|&[x, y, _]| [x, y, -x.abs()]);
    let roof = sheet.with_points(points.collect()).unwrap();
    let mut session = mirrored(roof, FACES);
    run(&mut session, flat(0.1));
    assert_eq!(counts(mesh(&session)), (6, 7, 2));
    assert!(is_symmetric(mesh(&session)));
}

#[test]
fn bridges_are_built_on_both_sides() {
    let bridge = |cuts, twist| Command::BridgeEdges { cuts, twist };
    let add = |session: &mut Session, place| {
        let elements = at(session, FACES, place);
        let how = SelectHow::Add;
        run(session, Command::SelectElements { elements, how });
    };
    // Two pairs of boxes: from one to the other on the right, and the same on the left.
    let four = cubes(&[
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [1.0, 3.0, 0.0],
        [-1.0, 3.0, 0.0],
    ]);
    for (cuts, twist) in [(0, 0), (2, 0), (1, 1), (0, -1)] {
        let mut session = mirrored(four.clone(), FACES);
        pick(&mut session, FACES, [1.0, 0.5, 0.5]);
        add(&mut session, [1.0, 2.5, 0.5]);
        run(&mut session, bridge(cuts, twist));
        assert!(is_symmetric(mesh(&session)), "{cuts} {twist}");
        assert!(is_closed(mesh(&session)));
        assert_eq!(mesh(&session).face_count(), 20 + 8 * (cuts as usize + 1));
        if twist == 0 {
            assert_near(volume(mesh(&session)), 8.0);
        }
    }
    // Between the two sides themselves.
    let two = cubes(&[[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]]);
    for cuts in [0, 1, 2] {
        let mut session = mirrored(two.clone(), FACES);
        pick(&mut session, FACES, [0.5, 0.0, 0.5]);
        run(&mut session, bridge(cuts, 0));
        assert!(is_symmetric(mesh(&session)), "{cuts}");
        assert_near(volume(mesh(&session)), 3.0);
        session.undo().unwrap().unwrap();
        // Twisted it could not be its own mirror image.
        let error = fails(&mut session, bridge(cuts, 1));
        assert_eq!(error, CoreError::NotWithMirror);
    }
    // Straight at its own image an edge has no room for a bridge that looks to one side.
    for cuts in [0, 1] {
        let mut session = mirrored(two.clone(), EDGES);
        pick(&mut session, EDGES, [1.0, -0.5, 1.0]);
        let error = fails(&mut session, bridge(cuts, 0));
        assert_eq!(error, CoreError::NotWithMirror);
        // Beside each other they do.
        pick(&mut session, EDGES, [0.5, 0.0, 1.0]);
        run(&mut session, bridge(cuts, 0));
        assert!(is_symmetric(mesh(&session)));
        assert_eq!(mesh(&session).face_count(), 13 + cuts as usize);
    }
    // Two wedges that touch in the mirror. On each a line runs up to it and on along it: that makes
    // one bridge from side to side, not two halves.
    let mut points = vec![];
    for side in [1.0, -1.0] {
        let wedge = [[0.0, -0.5], [side, 0.5], [0.0, 0.5]];
        points.extend(wedge.map(|[x, y]| [x, y, 0.0]));
    }
    let corners = vec![0, 2, 1, 4, 5, 3, 0, 1, 4, 3];
    let wedges = MeshData::new(points, vec![0, 3, 6, 10], corners).unwrap();
    for cuts in [0, 1, 2] {
        let mut session = mirrored(wedges.clone(), EDGES);
        select(&mut session, Elements::Edges(vec![[3, 4], [3, 5]]));
        run(&mut session, bridge(cuts, 0));
        assert!(is_symmetric(mesh(&session)), "{cuts}");
    }
    // Along the mirror: a tunnel through a sheet of blocks, with one or two faces beside it.
    for squares in [3, 4] {
        let sheet = plane_grid(1.0, squares).unwrap();
        let mut session = mirrored(sheet, FACES);
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        run(&mut session, extrude(0.25));
        let whole = volume(mesh(&session));
        let middle = if squares == 3 { 0.0 } else { 0.125 };
        pick(&mut session, FACES, [middle, middle, 0.0]);
        let above = mesh(&session).bounds().unwrap().max[2];
        let below = mesh(&session).bounds().unwrap().min[2];
        pick(&mut session, FACES, [middle, middle, above]);
        add(&mut session, [middle, middle, below]);
        run(&mut session, bridge(1, 0));
        assert!(is_symmetric(mesh(&session)), "{squares}");
        assert!(is_closed(mesh(&session)));
        assert!(volume(mesh(&session)) < whole);
        session.undo().unwrap().unwrap();
        let error = fails(&mut session, bridge(1, 1));
        assert_eq!(error, CoreError::NotWithMirror);
    }
}

/// What decides between two equally good results must not be the first face or the lowest number:
/// that is another one on each side.
#[test]
fn numbers_do_not_matter() {
    // Two squares each that face opposite ways: turning either of them would do.
    let places = |side: f32| [1.0, 2.0, 3.0].map(|x| [x * side, 0.0, 0.0]);
    let above = |side: f32| places(side).map(|[x, ..]| [x, 1.0, 0.0]);
    let points = [places(1.0), above(1.0), places(-1.0), above(-1.0)].concat();
    let right = [[0, 1, 4, 3], [1, 4, 5, 2]];
    // The images, but the second one comes first.
    let left = [[8, 11, 10, 7], [9, 10, 7, 6]];
    let corners = [right, left].concat().concat();
    let sheets = MeshData::new(points, vec![0, 4, 8, 12, 16], corners).unwrap();
    assert!(is_symmetric(&sheets));
    let mut session = mirrored(sheets, FACES);
    run(&mut session, Command::FixFacing {});
    assert!(is_symmetric(mesh(&session)));

    // Boxes that touch in the mirror collapse until their faces lie on each other.
    let boxes = cubes(&[[0.5, 0.0, 0.0], [-0.5, 0.0, 0.0]]);
    let at = MergeAt::EachPiece;
    for one in 0..12 {
        for other in 0..12 {
            let mut session = mirrored(boxes.clone(), FACES);
            select(&mut session, Elements::Faces(vec![one, other]));
            run(&mut session, Command::MergePoints { at });
            check(session.document());
            assert!(is_symmetric(mesh(&session)), "{one} {other}");
        }
    }

    // Two points that have come together in the mirror and share a face go on together.
    let mut session = mirrored(cube(1.0).unwrap(), FACES);
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, Command::SubdivideElements { cuts: 2 });
    run(&mut session, Command::SelectKind { kind: POINTS });
    pick(&mut session, POINTS, [0.5, -0.5, 1.0]);
    let offset = [-0.2, 0.05, 0.1];
    run(&mut session, Command::MoveElements { offset, soft: None });
    pick(&mut session, POINTS, [1.0 / 6.0, -0.5, 1.0]);
    let offset = [-0.5, 0.05, 0.0];
    run(&mut session, Command::MoveElements { offset, soft: None });
    run(&mut session, Command::SelectKind { kind: FACES });
    for way in [ExtrudeWay::EvenThickness, ExtrudeWay::Together] {
        for face in 0..mesh(&session).face_count() as u32 {
            let mut session = Session::new(session.document().clone());
            select(&mut session, Elements::Faces(vec![face]));
            let how = SelectHow::Add;
            for beside in [face / 2, face + 9] {
                if beside < mesh(&session).face_count() as u32 {
                    let elements = Elements::Faces(vec![beside]);
                    run(&mut session, Command::SelectElements { elements, how });
                }
            }
            let (distance, direction) = (-0.1, None);
            run(
                &mut session,
                Command::ExtrudeElements {
                    distance,
                    way,
                    direction,
                },
            );
            assert!(is_symmetric(mesh(&session)), "{way:?} {face}");
        }
    }
}

/// An edge through the mirror with three faces: a row from the right ends there, and its image
/// from the left as well.
#[test]
fn rows_that_end_at_the_same_edge_are_cut_alike_or_not_at_all() {
    let points = vec![
        [-1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [2.0, 1.0, 1.0],
        [0.5, 1.0, 1.0],
        [-2.0, 1.0, 1.0],
        [-0.5, 1.0, 1.0],
        [1.0, -1.0, 0.0],
        [-1.0, -1.0, 0.0],
    ];
    let corners = vec![0, 1, 2, 3, 5, 4, 0, 1, 1, 0, 7, 6];
    let sheets = MeshData::new(points, vec![0, 4, 8, 12], corners).unwrap();
    assert!(is_symmetric(&sheets));
    for (edges, cuts, slide, is_possible) in [
        (vec![[2, 3]], 1, 0.0, true),
        (vec![[2, 3]], 2, 0.0, true),
        (vec![[2, 3]], 1, 0.3, false),
        (vec![[2, 3]], 2, -0.3, false),
        // This row runs through the mirror itself.
        (vec![[6, 7]], 1, 0.3, true),
        (vec![[2, 3], [6, 7]], 1, 0.3, false),
    ] {
        let mut session = mirrored(sheets.clone(), EDGES);
        select(&mut session, Elements::Edges(edges.clone()));
        let edge = None;
        let cut = Command::CutLoop { edge, cuts, slide };
        if is_possible {
            run(&mut session, cut);
            assert!(is_symmetric(mesh(&session)), "{edges:?} {cuts} {slide}");
        } else {
            assert_eq!(fails(&mut session, cut), CoreError::NotWithMirror);
        }
    }
}

/// Two faces with the same corners that look the same way, as they are left when some have been
/// turned and points dissolved: each has an image of its own.
#[test]
fn faces_that_are_there_twice_have_an_image_each() {
    let square = |x: f32| [[x, 0.0], [2.0 * x, 0.0], [2.0 * x, 1.0], [x, 1.0]];
    let points = [square(1.0), square(-1.0)].concat();
    let points = points.into_iter().map(|[x, y]| [x, y, 0.0]).collect();
    let (right, left) = ([0, 1, 2, 3], [7, 6, 5, 4]);
    let corners = [right, right, left, left].concat();
    let sheets = MeshData::new(points, vec![0, 4, 8, 12, 16], corners).unwrap();
    for faces in [vec![0], vec![1], vec![3], vec![0, 1], vec![2, 3]] {
        let mut session = mirrored(sheets.clone(), FACES);
        select(&mut session, Elements::Faces(faces.clone()));
        let info = session.document().edit_info().unwrap().unwrap();
        assert_eq!(info.selected as usize, 2 * faces.len(), "{faces:?}");
        run(&mut session, extrude(0.2));
        assert!(is_symmetric(mesh(&session)), "{faces:?}");
    }

    let mut session = mirrored(cubes(&[[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]]), FACES);
    select(&mut session, Elements::Faces(vec![0]));
    run(&mut session, Command::FlipFaces {});
    run(&mut session, Command::SelectKind { kind: POINTS });
    select(&mut session, Elements::Points(vec![2, 3, 12]));
    run(&mut session, Command::DissolveElements {});
    run(&mut session, Command::SelectKind { kind: FACES });
    let start = session.document().clone();
    let count = mesh(&session).face_count() as u32;
    for one in 0..count {
        for other in one..count {
            let mut session = Session::new(start.clone());
            select(&mut session, Elements::Faces(vec![one, other]));
            run(&mut session, extrude(0.072_477_39));
            assert!(is_symmetric(mesh(&session)), "{one} {other} of {count}");
        }
    }
}

/// A sheet that lies in the mirror cannot leave it: extruded, it lies on what has stayed behind.
/// The faces around it know better than those two which points belong together.
#[test]
fn a_sheet_in_the_mirror_does_not_mislead_its_neighbours() {
    let points = vec![
        [0.0, 0.0, 0.0],
        [0.0, -1.0, -1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
        [-1.0, 1.0, 1.0],
        [0.0, -1.0, 1.0],
    ];
    let corners = vec![0, 3, 2, 4, 3, 0, 1, 0, 5, 0, 2, 3, 4];
    let start = MeshData::new(points, vec![0, 3, 6, 9, 13], corners).unwrap();
    assert!(is_symmetric(&start));
    let mut session = mirrored(start, FACES);
    select(&mut session, Elements::Faces(vec![0, 2]));
    run(&mut session, extrude(0.1));
    assert!(is_symmetric(mesh(&session)));
}

/// Rows with one cut and rows with two that meet at an edge do not fit together. Without the
/// mirror all of them have one.
#[test]
fn rows_with_different_numbers_of_cuts_do_not_meet() {
    let cut = |edges: Vec<[u32; 2]>, mesh: &MeshData, on: bool, slide: f32| {
        let mut session = edit(mesh.clone(), Transform::default());
        run(&mut session, Command::SelectKind { kind: EDGES });
        if on {
            run(&mut session, Command::SetMirror { on });
        }
        select(&mut session, Elements::Edges(edges));
        let (edge, cuts) = (None, 1);
        (session, Command::CutLoop { edge, cuts, slide })
    };

    // Three faces at an edge through the mirror; one of them has no image.
    let points = vec![
        [-1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [1.2, 2.0, 0.0],
        [-0.7, 2.0, 0.0],
        [0.0, 1.0, 1.0],
    ];
    let corners = vec![0, 1, 2, 3, 3, 2, 4, 5, 3, 2, 6];
    let uneven = MeshData::new(points, vec![0, 4, 8, 11], corners).unwrap();
    let edges = vec![[0, 1], [4, 5]];
    let (mut session, tool) = cut(edges.clone(), &uneven, true, 0.3);
    assert_eq!(fails(&mut session, tool), CoreError::NotWithMirror);
    for (on, slide) in [(true, 0.0), (false, 0.0), (false, 0.3)] {
        let (mut session, tool) = cut(edges.clone(), &uneven, on, slide);
        run(&mut session, tool);
    }

    // A row through the mirror that ends on both sides where two more quads begin.
    let points = vec![
        [-1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [2.0, 1.0, 1.0],
        [0.5, 1.0, 1.0],
        [-2.0, 1.0, 1.0],
        [-0.5, 1.0, 1.0],
        [2.0, 2.0, 1.0],
        [0.5, 2.0, 1.0],
        [2.0, 1.0, 2.0],
        [0.5, 1.0, 2.0],
        [-2.0, 2.0, 1.0],
        [-0.5, 2.0, 1.0],
        [-2.0, 1.0, 2.0],
        [-0.5, 1.0, 2.0],
    ];
    let corners = [
        [0, 1, 2, 3],
        [5, 4, 0, 1],
        [3, 2, 6, 7],
        [11, 10, 4, 5],
        [2, 3, 9, 8],
        [12, 13, 5, 4],
    ];
    let starts = (0..=6).map(|face| 4 * face).collect();
    let even = MeshData::new(points, starts, corners.concat()).unwrap();
    assert!(is_symmetric(&even));
    let both = vec![[0, 1], [6, 7]];
    let (mut session, tool) = cut(both.clone(), &even, true, 0.3);
    assert_eq!(fails(&mut session, tool), CoreError::NotWithMirror);
    for (edges, slide) in [
        (vec![[0, 1]], 0.3),
        (vec![[6, 7]], 0.3),
        (both.clone(), 0.0),
    ] {
        let (mut session, tool) = cut(edges.clone(), &even, true, slide);
        run(&mut session, tool);
        assert!(is_symmetric(mesh(&session)), "{edges:?} {slide}");
    }
    let (mut session, tool) = cut(both, &even, false, 0.3);
    run(&mut session, tool);
}

/// Then its corners fit each other whichever way they are turned, but only one is right for the
/// faces around it.
#[test]
fn a_face_that_has_shrunk_to_a_point_keeps_its_place() {
    let mut session = mirrored(plane_grid(1.0, 5).unwrap(), FACES);
    select(&mut session, Elements::Faces(vec![0, 14, 16, 21]));
    run(&mut session, inset(0.099_826_33));
    let start = session.document().clone();
    let count = mesh(&session).face_count() as u32;
    for face in 0..count {
        let mut session = Session::new(start.clone());
        select(&mut session, Elements::Faces(vec![face]));
        run(&mut session, inset(0.01));
        assert!(is_symmetric(mesh(&session)), "{face} of {count}");
    }
}

/// A piece that hangs together with something on one side only, while its image is left alone:
/// that one has nothing to say about it.
#[test]
fn what_has_not_been_looked_at_decides_nothing() {
    let square = |x: f32, y: f32| {
        [
            [x, y, 0.0],
            [x + 1.0, y, 0.0],
            [x + 1.0, y + 1.0, 0.0],
            [x, y + 1.0, 0.0],
        ]
    };
    let column = [
        [-2.0, 0.0],
        [-1.0, 0.0],
        [-2.0, 1.0],
        [-1.0, 1.0],
        [-2.0, 2.0],
        [-1.0, 2.0],
        [-2.0, 3.0],
        [-1.0, 3.0],
    ];
    let column = column.map(|[x, y]| [x, y, 0.0]);
    let points = [
        &column[..],
        &square(1.0, 0.0),
        &square(1.0, 10.0),
        &square(-2.0, 10.0),
    ]
    .concat();
    let corners = [
        [0, 2, 3, 1],
        [2, 3, 5, 4],
        [4, 5, 7, 6],
        [8, 11, 10, 9],
        [12, 13, 14, 15],
        [16, 17, 18, 19],
    ];
    let mesh_before = MeshData::new(
        points,
        (0..=6).map(|face| 4 * face).collect(),
        corners.concat(),
    )
    .unwrap();
    let mut session = mirrored(mesh_before, FACES);
    select(&mut session, Elements::Faces(vec![1, 4]));
    run(&mut session, Command::FixFacing {});
    assert_eq!(mesh(&session).face(0).unwrap(), [0, 1, 3, 2]);
    assert_eq!(mesh(&session).face(3).unwrap(), [8, 11, 10, 9]);
}

/// Both once ended on one side only; found by chance in long rows of steps.
#[test]
fn rare_rows_of_steps_stay_alike() {
    let round = Shape::Cylinder {
        radius: 0.5,
        height: 1.0,
        segments: 8,
    };
    let round = round.mesh().unwrap();
    // Points scattered around the body, one of them in the mirror.
    let mut session = mirrored(round.clone(), POINTS);
    select(&mut session, Elements::Points(vec![1, 2, 8, 9, 13]));
    let result = session.execute(Command::FillGap { grid: false });
    assert!(is_symmetric(mesh(&session)), "{result:?}");

    // Two faces that reach through the mirror and have been bent a very little.
    for pivot in [[0.0; 3], [0.3, -0.2, 0.4], [-0.5, 0.5, 1.0]] {
        let mut session = mirrored(round.clone(), EDGES);
        let edges = vec![[5, 13], [3, 4], [9, 10], [0, 7]];
        select(&mut session, Elements::Edges(edges));
        run(&mut session, Command::DissolveElements {});
        run(&mut session, Command::SelectKind { kind: FACES });
        select(&mut session, Elements::Faces(vec![0]));
        let turn = Command::RotateElements {
            axis: [0.2, 1.0, 0.4],
            angle: -0.006_669_564,
            pivot,
            soft: None,
        };
        run(&mut session, turn);
        assert!(is_symmetric(mesh(&session)), "{pivot:?}: turned");
        select(&mut session, Elements::Faces(vec![0]));
        let soft = Some(Soft {
            radius: 0.1,
            falloff: Falloff::Smooth,
            connected: false,
        });
        let offset = [0.0, 0.0, 0.056_755_23];
        run(&mut session, Command::MoveElements { offset, soft });
        assert!(is_symmetric(mesh(&session)), "{pivot:?}: moved");
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        run(&mut session, extrude(-0.161_283_28));
        assert!(is_symmetric(mesh(&session)), "{pivot:?}: pulled");
    }
}

/// A closed line of edges, once around with these places.
fn line(places: Vec<[f32; 3]>) -> MeshData {
    let count = places.len() as u32;
    let edges = (0..count).map(|step| [step, (step + 1) % count]);
    let mesh = MeshData::new(places, vec![0], vec![]).unwrap();
    mesh.with_loose_edges(edges.collect()).unwrap()
}

#[test]
fn grids_fill_both_sides_alike() {
    let hoop = |sides: u32, x: f32, turn: f32| {
        let places = (0..sides).map(|step| {
            let angle = (step as f32 + turn) * std::f32::consts::TAU / sides as f32;
            let bulge = 0.1 * (3.0 * angle).sin();
            [
                x + 0.5 * angle.cos(),
                0.7 * angle.sin(),
                bulge * angle.sin(),
            ]
        });
        line(places.collect())
    };
    let fill = Command::FillGap { grid: true };
    for sides in [4, 6, 8, 10, 12, 14, 32] {
        // One on each side, and one that runs through the mirror: with points in it or without.
        for turn in [0.0, 0.5] {
            for shape in [twice(&hoop(sides, 1.0, turn)), hoop(sides, 0.0, turn)] {
                let count = sides as usize * shape.point_count() / sides as usize;
                let mut session = mirrored(shape, EDGES);
                run(&mut session, Command::SelectBy { by: SelectBy::All });
                run(&mut session, fill.clone());
                assert!(is_symmetric(mesh(&session)), "{sides} {turn}");
                assert!(mesh(&session).faces().all(|face| face.len() == 4));
                let topology = Topology::of(mesh(&session));
                let edges = 0..topology.edge_count() as u32;
                let open = edges.filter(|&edge| topology.sides(edge).len() == 1);
                assert_eq!(open.count(), count);
            }
        }
    }
    // Around a hole that lies in the mirror itself.
    let places = [
        [0.0, 0.0],
        [0.5, 0.0],
        [1.0, 0.0],
        [1.0, 1.0],
        [0.5, 1.0],
        [0.0, 1.0],
    ];
    let beside = MeshData::new(vec![[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]], vec![0], vec![]).unwrap();
    let hole = line(places.map(|[y, z]| [0.0, y, z]).to_vec());
    let mut session = mirrored(together(&[hole, beside]), EDGES);
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, fill.clone());
    assert_eq!(mesh(&session).face_count(), 2);
    assert!(is_symmetric(mesh(&session)));
    // The corners of a frame stay the corners of its grid.
    let across = [-0.75_f32, -0.25, 0.25, 0.75];
    let below = across.iter().map(|&x| [x, 0.0, 0.0]);
    let above = across.iter().rev().map(|&x| [x, 1.0, 0.0]);
    let mut session = mirrored(line(below.chain(above).collect()), EDGES);
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, fill);
    assert_eq!(counts(mesh(&session)), (8, 10, 3));
    assert!(is_symmetric(mesh(&session)));
}

/// Points and wires have no direction of their own; what they get instead has a mirror image
/// as well, however the object is turned.
#[test]
fn loose_parts_are_pulled_out_on_both_sides() {
    let points = vec![[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]];
    let alone = MeshData::new(points, vec![0], vec![]).unwrap();
    let points = vec![
        [1.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [-2.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 2.0, 0.0],
    ];
    let wires = MeshData::new(points, vec![0], vec![]).unwrap();
    let wires = wires
        .with_loose_edges(vec![[0, 1], [2, 3], [4, 5]])
        .unwrap();
    let turns = [
        [0.0; 3],
        [0.0, 45.0, 0.0],
        [0.0, 90.0, 0.0],
        [0.0, -90.0, 0.0],
        [30.0, 100.0, -50.0],
    ];
    for degrees in turns {
        let turned = Transform::default().with_degrees(degrees).unwrap();
        for (shape, kind) in [(&alone, POINTS), (&wires, POINTS), (&wires, EDGES)] {
            for one in 0..shape.point_count() as u32 {
                let mut session = edit(shape.clone(), turned);
                run(&mut session, Command::SelectKind { kind });
                run(&mut session, Command::SetMirror { on: true });
                let edges = shape.loose_edges().iter();
                let ends = edges.copied().find(|ends| ends.contains(&one));
                let elements = match (kind, ends) {
                    (EDGES, Some(ends)) => Elements::Edges(vec![ends]),
                    _ => Elements::Points(vec![one]),
                };
                select(&mut session, elements);
                run(&mut session, extrude(0.4));
                let after = mesh(&session);
                assert!(after.point_count() > shape.point_count());
                assert!(is_symmetric(after), "{degrees:?}: {one}");
                // All of the way, not only what is left of it in the mirror. The old points are
                // farther away from each other than that.
                for place in &after.points()[shape.point_count()..] {
                    let old = shape.points().iter();
                    let away = old.map(|it| space::exact(*it).distance(space::exact(*place)));
                    assert_near(away.fold(f64::INFINITY, f64::min), 0.4);
                }
            }
        }
    }
}

#[test]
fn what_changes_nothing_leaves_no_step() {
    let same = |session: &mut Session, command: Command| {
        let depth = session.depth();
        assert_eq!(fails(session, command), CoreError::NothingChanges);
        assert_eq!(session.depth(), depth);
    };
    let by = |offset| Command::MoveElements { offset, soft: None };
    // In the mirror nothing moves across it.
    let mut session = mirrored(plane_grid(1.0, 4).unwrap(), POINTS);
    pick(&mut session, POINTS, [0.0; 3]);
    same(&mut session, by([0.3, 0.0, 0.0]));
    run(&mut session, by([0.3, 0.1, 0.0]));
    session.undo().unwrap().unwrap();
    run(&mut session, Command::SelectKind { kind: EDGES });
    pick(&mut session, EDGES, [0.0, 0.125, 0.0]);
    same(&mut session, Command::SlideEdges { amount: 0.5 });
    // Without a mirror.
    let mut session = edit_cube();
    pick(&mut session, FACES, [0.0, 0.0, 1.0]);
    same(&mut session, by([0.0; 3]));
    let pivot = [0.0; 3];
    same(
        &mut session,
        Command::RotateElements {
            axis: [0.0, 0.0, 1.0],
            angle: 0.0,
            pivot,
            soft: None,
        },
    );
    same(
        &mut session,
        Command::ResizeElements {
            factor: [1.0; 3],
            pivot,
            soft: None,
        },
    );
    run(&mut session, by([0.0, 0.0, 0.1]));
}

#[test]
fn the_mirror_is_off_when_the_origin_has_left_it() {
    let origin = |session: &mut Session, at| {
        let object = session.document().editing().unwrap().object;
        let objects = vec![object];
        run(session, Command::SetOrigin { objects, at });
    };
    // Symmetric but for a small box far out on one side.
    let sheet = plane_grid(1.0, 2).unwrap();
    let small = shifted(&cube(0.2).unwrap(), [3.0, 0.0, 0.0]);
    let mut session = mirrored(together(&[sheet, small]), POINTS);
    pick(&mut session, POINTS, [0.5, 0.5, 0.0]);
    let before = session.document().clone();
    origin(&mut session, OriginAt::Center);
    let info = session.document().edit_info().unwrap().unwrap();
    // Everything that was shown as selected still is.
    assert!(!info.mirror);
    assert_eq!(info.selected, 2);
    session.undo().unwrap().unwrap();
    assert_eq!(*session.document(), before);

    // Up and down the mirror stays where it is.
    let mut session = mirrored(cube(1.0).unwrap(), POINTS);
    pick(&mut session, POINTS, [0.5, 0.5, 0.0]);
    origin(&mut session, OriginAt::Center);
    let info = session.document().edit_info().unwrap().unwrap();
    assert!(info.mirror);
    assert_eq!(info.selected, 2);
    assert!(is_symmetric(mesh(&session)));
}

/// "Son işlemi ayarla" may lead through nothing at all and out of it again.
#[test]
fn the_last_move_can_be_adjusted_through_nothing() {
    let by = |x: f32| Command::MoveElements {
        offset: [x, 0.0, 0.0],
        soft: None,
    };
    for is_saved in [false, true] {
        let mut session = mirrored(cube(1.0).unwrap(), FACES);
        pick(&mut session, FACES, [0.5, 0.0, 0.5]);
        let before = session.document().clone();
        // On its own a move that changes nothing is no step.
        assert_eq!(fails(&mut session, by(0.0)), CoreError::NothingChanges);
        run(&mut session, by(0.01));
        // After saving, the journal does not know the step that is adjusted.
        let file = is_saved.then(|| session.save(None).unwrap());
        if is_saved {
            session.mark_saved();
        }
        let depth = session.depth();
        session.adjust_last(by(0.0)).unwrap();
        assert_eq!(session.document(), &before);
        assert_eq!(session.depth(), depth);
        session.adjust_last(by(-0.01)).unwrap();
        assert!(is_symmetric(mesh(&session)));
        assert_near(volume(mesh(&session)), 0.98);
        session.adjust_last(by(0.0)).unwrap();
        // What a crash leaves behind can be replayed.
        let mut other = Session::default();
        let journal = session.take_journal();
        let recovery = other.recover(file.as_deref(), &journal).unwrap();
        assert_eq!(recovery.lost, 0);
        assert_eq!(other.document(), session.document());
        session.undo().unwrap().unwrap();
        assert_eq!(session.document(), &before);
    }
}

/// Two bodies that touch in the mirror have two points at each corner there.
#[test]
fn welding_bodies_that_touch_is_even_or_refused() {
    let bodies = cubes(&[[0.5, 0.0, 0.0], [-0.5, 0.0, 0.0]]);
    let mut done = 0;
    for point in 0..16 {
        for to in 0..16 {
            let mut session = mirrored(bodies.clone(), POINTS);
            select(&mut session, Elements::Points(vec![point]));
            let before = session.document().clone();
            match session.execute(Command::WeldPoints { to }) {
                Ok(_) => {
                    done += 1;
                    assert!(is_symmetric(mesh(&session)), "{point} to {to}");
                }
                Err(_) => assert_eq!(session.document(), &before),
            }
        }
    }
    assert!(done > 50, "{done}");
}

/// Seen from the mirror, edges of different lengths can point the same way there. Both points take
/// the same one, or the bodies come apart.
#[test]
fn points_of_bodies_that_touch_slide_together() {
    let bodies = cubes(&[[0.5, 0.0, 0.0], [-0.5, 0.0, 0.0]]);
    let mut slid = 0;
    for &edge in Topology::of(&bodies).edges() {
        let mut session = mirrored(bodies.clone(), EDGES);
        select(&mut session, Elements::Edges(vec![edge]));
        let at = MergeAt::Center;
        run(&mut session, Command::MergePoints { at });
        for face in 0..mesh(&session).face_count() as u32 {
            for way in [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
                for direction in [way, way.map(|it: f32| -it)] {
                    select(&mut session, Elements::Faces(vec![face]));
                    let amount = 0.25;
                    let slide = Command::SlidePoints { direction, amount };
                    if session.execute(slide).is_ok() {
                        slid += 1;
                        let is_even = is_symmetric(mesh(&session));
                        assert!(is_even, "{edge:?}, face {face}, {direction:?}");
                        session.undo().unwrap().unwrap();
                    }
                }
            }
        }
    }
    assert!(slid > 500, "{slid}");
}
