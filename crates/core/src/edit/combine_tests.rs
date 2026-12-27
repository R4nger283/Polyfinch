use std::f64::consts::{FRAC_PI_4, TAU};
use std::time::Instant;

use glam::Quat;

use super::super::topology::Topology;
use super::*;
use crate::command::Command;
use crate::document::{Document, ObjectId};
use crate::edit::Elements;
use crate::error::CoreError;
use crate::session::Session;
use crate::shapes::{Shape, cube};

fn at(position: [f32; 3]) -> Transform {
    Transform::at(position)
}

fn turned(self_: Transform, axis: [f32; 3], angle: f32) -> Transform {
    self_.rotated(axis, angle, [0.0; 3]).unwrap()
}

fn other(mesh: MeshData, transform: Transform) -> Other {
    Other {
        mesh: Arc::new(mesh),
        transform,
        slots: vec![],
    }
}

fn rod(radius: f32, height: f32, sides: u32) -> MeshData {
    let shape = Shape::Cylinder {
        radius,
        height,
        segments: sides,
    };
    shape.mesh().unwrap()
}

fn ball(radius: f32, segments: u32) -> MeshData {
    let shape = Shape::Sphere {
        radius,
        segments,
        rings: segments / 2,
    };
    shape.mesh().unwrap()
}

fn made(first: &MeshData, transform: Transform, others: &[Other], how: Combining) -> MeshData {
    let new = combine(first, transform, others, how).unwrap().unwrap();
    new.validate().unwrap();
    assert!(is_even(&new), "open edges");
    new
}

/// Whether every edge is used as often in one direction as in the other one.
fn is_even(mesh: &MeshData) -> bool {
    let mut count: HashMap<[u32; 2], i32> = HashMap::new();
    for face in mesh.faces() {
        for corner in 0..face.len() {
            let (a, b) = (face[corner], face[(corner + 1) % face.len()]);
            *count.entry([a.min(b), a.max(b)]).or_default() += if a < b { 1 } else { -1 };
        }
    }
    count.values().all(|it| *it == 0)
}

/// 2 for a ball, 0 for a ring, 4 for two balls.
fn holes(mesh: &MeshData) -> i64 {
    let topology = Topology::of(mesh);
    mesh.point_count() as i64 - topology.edge_count() as i64 + mesh.face_count() as i64
}

fn volume(mesh: &MeshData, transform: Transform) -> f64 {
    let space = Space::of(transform);
    let start = mesh.points().first().map(|it| space.to_world(*it));
    let start = start.unwrap_or_default();
    let place = |point: u32| space.to_world(mesh.points()[point as usize]) - start;
    let fan = |face: &[u32]| {
        let first = place(face[0]);
        let pairs = face[1..].windows(2);
        pairs
            .map(|pair| first.dot(place(pair[0]).cross(place(pair[1]))))
            .sum::<f64>()
    };
    mesh.faces().map(fan).sum::<f64>() / 6.0
}

fn surface(mesh: &MeshData, transform: Transform) -> f64 {
    let space = Space::of(transform);
    let place = |&point: &u32| space.to_world(mesh.points()[point as usize]);
    let area = |face: &[u32]| {
        let corners: Vec<_> = face.iter().map(place).collect();
        area_normal(&corners).length() / 2.0
    };
    mesh.faces().map(area).sum()
}

#[track_caller]
fn assert_near(actual: f64, expected: f64) {
    let limit = 1e-5 * expected.abs().max(1e-9);
    assert!(
        (actual - expected).abs() < limit,
        "{actual}, not {expected}"
    );
}

/// Of a rod with a radius of 0.25.
fn area(sides: u32) -> f64 {
    f64::from(sides) / 2.0 * 0.0625 * (TAU / f64::from(sides)).sin()
}

#[test]
fn a_rod_cuts_a_hole_and_nothing_else_changes() {
    let plate = cube(1.0).unwrap();
    for height in [2.0, 1.0] {
        let new = made(
            &plate,
            at([0.0; 3]),
            &[other(rod(0.25, height, 32), at([0.0; 3]))],
            Combining::Cut,
        );
        assert_near(volume(&new, at([0.0; 3])), 1.0 - area(32));
        assert_eq!(holes(&new), 0, "it does not go through");
        let corners = |count: usize| new.faces().filter(|face| face.len() == count).count();
        // Four sides of the plate and the wall of the hole. The other two are in pieces.
        assert!(corners(4) >= 4 + 32);
        assert!(new.face_count() <= 4 + 32 + 2 * 3, "{}", new.face_count());
        assert_eq!(new.point_count(), 8 + 64);
    }
}

/// Wherever the two of them stand and however they are turned: there is never a thin skin.
#[test]
fn what_is_flush_stays_flush() {
    let plate = cube(1.0).unwrap();
    let places = [
        at([0.1, 0.2, 0.3]),
        at([1234.567, -987.654, 55.55]),
        turned(at([3.3, 0.7, 12.1]), [0.3, 0.5, 0.8], 1.1),
    ];
    for place in places {
        for size in [1.0, 0.013, 71.3] {
            let whole = Transform {
                scale: [size, size, size * 0.3],
                ..place
            };
            // It has the same height, but in other numbers.
            let hole = Transform {
                scale: [size * 0.7, size * 0.7, size * 0.3 / 1.7],
                ..place
            };
            let hole = [other(rod(0.25, 1.7, 16), hole)];
            let new = made(&plate, whole, &hole, Combining::Cut);
            assert_eq!(holes(&new), 0, "{whole:?}");
        }
    }
}

#[test]
fn joined_bodies_have_no_walls_inside() {
    let box_ = cube(1.0).unwrap();
    let cases = [
        // Beside each other, with a whole wall or a part of one between them.
        ([1.0, 0.0, 0.0], 2.0, 1.0, None),
        ([1.0, 0.5, 0.25], 2.0, 1.0, None),
        ([0.5, 0.5, 0.5], 1.875, 0.875, Some(0.125)),
        // The same.
        ([0.0, 0.0, 0.0], 1.0, 0.0, Some(1.0)),
        // Only an edge, or a corner, or nothing.
        ([1.0, 1.0, 0.0], 2.0, 1.0, None),
        ([1.0, 1.0, 1.0], 2.0, 1.0, None),
        ([3.0, 0.0, 0.0], 2.0, 1.0, None),
    ];
    for (place, all, left, both) in cases {
        let here = at([0.0; 3]);
        let others = [other(box_.clone(), at(place))];
        let size = |how| {
            combine(&box_, here, &others, how).map(|new| {
                let new = new.unwrap_or_else(|| box_.clone());
                assert!(is_even(&new));
                volume(&new, here)
            })
        };
        assert_near(size(Combining::Join).unwrap(), all);
        match left {
            0.0 => assert_eq!(size(Combining::Cut), Err(Flaw::NothingLeft)),
            _ => assert_near(size(Combining::Cut).unwrap(), left),
        }
        match both {
            None => assert_eq!(size(Combining::Overlap), Err(Flaw::Apart)),
            Some(both) => assert_near(size(Combining::Overlap).unwrap(), both),
        }
    }
}

#[test]
fn a_body_inside_becomes_a_hollow() {
    let here = at([0.0; 3]);
    let inner = [other(cube(0.5).unwrap(), here)];
    let new = made(&cube(1.0).unwrap(), here, &inner, Combining::Cut);
    assert_near(volume(&new, here), 0.875);
    assert_eq!(new.face_count(), 12);
    // And that one can be filled again.
    let new = made(&new, here, &inner, Combining::Join);
    assert_near(volume(&new, here), 1.0);
}

#[test]
fn a_ball_that_only_touches_changes_nothing() {
    let here = at([0.0; 3]);
    let touching = [other(ball(0.5, 32), at([0.0, 0.0, 1.0]))];
    let new = combine(&cube(1.0).unwrap(), here, &touching, Combining::Cut).unwrap();
    let new = new.unwrap_or_else(|| cube(1.0).unwrap());
    assert_near(volume(&new, here), 1.0);
    let far = [other(ball(0.5, 32), at([0.0, 0.0, 9.0]))];
    let cube = cube(1.0).unwrap();
    assert_eq!(combine(&cube, here, &far, Combining::Cut), Ok(None));
    assert_eq!(combine(&cube, here, &[], Combining::Join), Ok(None));
}

#[test]
fn what_is_open_is_refused() {
    let here = at([0.0; 3]);
    let whole = cube(1.0).unwrap();
    let corners = whole.faces().skip(1).flatten().copied().collect();
    let starts = (0..6).map(|it| 4 * it).collect();
    let open = MeshData::new(whole.points().to_vec(), starts, corners).unwrap();
    let small = at([0.4, 0.0, 0.0]);
    for how in [Combining::Join, Combining::Cut, Combining::Overlap] {
        let result = combine(&open, here, &[other(whole.clone(), small)], how);
        assert_eq!(result, Err(Flaw::Open));
        let result = combine(&whole, here, &[other(open.clone(), small)], how);
        assert_eq!(result, Err(Flaw::OtherOpen(0)));
        let nothing = MeshData::new(vec![], vec![0], vec![]).unwrap();
        let result = combine(&nothing, here, &[other(nothing.clone(), small)], how);
        assert!(matches!(result, Err(_) | Ok(None)));
    }
}

/// The user sees a body, whatever its faces think where their front is.
#[test]
fn faces_that_look_the_wrong_way_do_not_matter() {
    let here = at([0.0; 3]);
    let whole = cube(1.0).unwrap();
    let with_turned = |is_turned: &dyn Fn(usize) -> bool| {
        let faces = whole.faces().enumerate();
        let corners = faces.flat_map(|(number, face)| {
            let mut face = face.to_vec();
            if is_turned(number) {
                face.reverse();
            }
            face
        });
        let starts = (0..7).map(|it| 4 * it).collect();
        MeshData::new(whole.points().to_vec(), starts, corners.collect()).unwrap()
    };
    let hole = [other(rod(0.25, 2.0, 16), here)];
    for first in [with_turned(&|_| true), with_turned(&|face| face == 2)] {
        let new = made(&first, here, &hole, Combining::Cut);
        assert_near(volume(&new, here), 1.0 - area(16));
        let new = made(
            &rod(0.25, 2.0, 16),
            here,
            &[other(first, here)],
            Combining::Overlap,
        );
        assert_near(volume(&new, here), area(16));
    }
}

#[test]
fn points_in_the_same_place_are_no_opening() {
    let here = at([0.0; 3]);
    let whole = cube(1.0).unwrap();
    let points: Vec<_> = whole
        .corners()
        .iter()
        .map(|&it| whole.points()[it as usize])
        .collect();
    let starts = (0..7).map(|it| 4 * it).collect();
    let loose = MeshData::new(points, starts, (0..24).collect()).unwrap();
    let new = made(
        &loose,
        here,
        &[other(rod(0.25, 2.0, 16), here)],
        Combining::Cut,
    );
    assert_near(volume(&new, here), 1.0 - area(16));
    assert_eq!(new.point_count(), 8 + 32);
}

#[test]
fn surfaces_and_marks_look_as_before() {
    let here = at([0.0; 3]);
    let whole = cube(1.0).unwrap().with_smooth(vec![true; 6]).unwrap();
    let marked = whole.faces().next().unwrap();
    let marked = [marked[0], marked[1]];
    let whole = whole.with_edge_looks(vec![(marked, Look::Soft)]).unwrap();
    let hole = rod(0.25, 2.0, 16);
    let hole = hole
        .clone()
        .with_smooth(vec![true; hole.face_count()])
        .unwrap();
    let new = made(&whole, here, &[other(hole, here)], Combining::Cut);
    assert!((0..new.face_count()).all(|face| new.is_smooth(face)));
    // Both rims of the hole.
    assert_eq!(new.edges_that_look(Look::Sharp).count(), 32);
    let soft: Vec<_> = new.edges_that_look(Look::Soft).collect();
    let place = |mesh: &MeshData, edge: [u32; 2]| {
        let mut ends = edge.map(|point| mesh.points()[point as usize].map(f32::to_bits));
        ends.sort_unstable();
        ends
    };
    assert_eq!(soft.len(), 1);
    assert_eq!(place(&new, soft[0]), place(&whole, marked));
}

#[test]
fn loose_edges_and_points_stay() {
    let here = at([0.0; 3]);
    let whole = cube(1.0).unwrap();
    let mut points = whole.points().to_vec();
    points.extend([[5.0, 0.0, 0.0], [6.0, 0.0, 0.0], [7.0, 0.0, 0.0]]);
    let starts = whole.face_starts().to_vec();
    let mesh = MeshData::new(points, starts, whole.corners().to_vec()).unwrap();
    let mesh = mesh.with_loose_edges(vec![[8, 9], [0, 8]]).unwrap();
    let new = made(
        &mesh,
        here,
        &[other(rod(0.25, 2.0, 16), here)],
        Combining::Cut,
    );
    assert_eq!(new.loose_edges().len(), 2);
    let has = |x: f32| new.points().contains(&[x, 0.0, 0.0]);
    assert!([5.0, 6.0, 7.0].map(has).iter().all(|it| *it));
}

#[test]
fn a_hundred_turned_boxes_become_one() {
    let whole = cube(1.0).unwrap();
    let boxes: Vec<_> = (0..100)
        .map(|number| {
            let number = number as f32;
            let place = [
                (number * 0.37).sin(),
                (number * 0.51).cos(),
                (number * 0.23).sin(),
            ];
            let transform = turned(at([0.0; 3]), [0.3, 1.0, number * 0.1], number * 0.7);
            other(whole.clone(), transform.moved(place).unwrap())
        })
        .collect();
    let new = made(&whole, at([0.0; 3]), &boxes, Combining::Join);
    let size = volume(&new, at([0.0; 3]));
    assert!((20.0..35.0).contains(&size), "{size}");
}

/// Cubes in one mesh, each a quarter further to the right, with walls of each other inside.
/// `cargo test --release -p polyfinch-core how_long_combining_takes -- --ignored --nocapture`
#[test]
#[ignore = "only for measuring"]
fn how_long_combining_takes() {
    let fine = other(ball(0.5, 512), at([0.3, 0.0, 0.0]));
    let small = other(rod(0.1, 3.0, 32), at([0.0, 0.0, -1.0]));
    let turning = |count: u32, angle: f32| {
        let modifier = crate::modifiers::Modifier::RepeatAround {
            count,
            axis: crate::Axis::Z,
            angle,
            center: [0.0; 3],
            rise: 0.0,
            join: false,
        };
        let mut session = Session::default();
        let shape = Shape::Cube { size: 1.0 };
        let position = [0.2, 0.0, 0.0];
        session.execute(Command::add(shape, position)).unwrap();
        let objects = vec![*session.document().selection().first().unwrap()];
        let id = objects[0];
        session
            .execute(Command::AddModifier { objects, modifier })
            .unwrap();
        session.document().mesh_of(id).unwrap().as_ref().clone()
    };
    let cases = [
        ("a ball of 260 000 triangles, a rod", ball(0.5, 512), &small),
        ("two of these balls", ball(0.5, 512), &fine),
        ("100 cubes on 1/8 turn, a rod", turning(100, 0.76), &small),
        ("300 cubes on 1/8 turn, a rod", turning(300, 0.76), &small),
        ("1000 cubes on 1/8 turn, a rod", turning(1000, 0.76), &small),
        (
            "1000 cubes on almost a whole turn, a rod",
            turning(1000, 6.0),
            &small,
        ),
    ];
    for (name, first, other) in cases {
        let start = std::time::Instant::now();
        let new = combine(&first, at([0.0; 3]), &[(*other).clone()], Combining::Cut);
        let faces = new.map(|it| it.map(|it| it.face_count()));
        eprintln!("{name}: {:?}, {faces:?}", start.elapsed());
    }
}

fn overlapping(count: u32) -> MeshData {
    heap(count, |number, [x, y, z]| [x + number as f32 / 4.0, y, z])
}

/// Cubes of 1 m as one mesh, each of them changed by `place`.
fn heap(count: u32, place: impl Fn(u32, [f32; 3]) -> [f32; 3]) -> MeshData {
    let whole = cube(1.0).unwrap();
    let (mut points, mut starts, mut corners) = (vec![], vec![0], vec![]);
    for number in 0..count {
        let first = points.len() as u32;
        points.extend(whole.points().iter().map(|&point| place(number, point)));
        for face in whole.faces() {
            corners.extend(face.iter().map(|corner| corner + first));
            starts.push(corners.len() as u32);
        }
    }
    MeshData::new(points, starts, corners).unwrap()
}

/// Plates through each other in all three directions, `count` in each. They fill half of the cube
/// of 1 m around the origin in every direction.
fn grid(count: u32) -> MeshData {
    heap(3 * count, |number, [x, y, z]| {
        let thin = (x / 2.0 + (number / 3) as f32 + 0.5) / count as f32 - 0.5;
        let mut place = [thin, y, z - 0.5];
        place.rotate_right(number as usize % 3);
        place
    })
}

#[test]
fn a_grid_of_plates_is_one_body_unless_it_gets_too_large() {
    let small = other(cube(0.001).unwrap(), at([0.0; 3]));
    let whole = made(&grid(4), at([0.0; 3]), &[small], Combining::Join);
    // Only what lies in no plate in any direction is empty.
    assert_near(volume(&whole, at([0.0; 3])), 1.0 - 0.5_f64.powi(3));

    let solids = |count: u32| {
        let grid = grid(count);
        let body = Body::of(&grid, |point| point.map(f64::from).into());
        let pieces = body.triangles.chunks(12).zip(body.faces.chunks(12));
        let pieces = pieces.map(|(triangles, faces)| body.imported(0, triangles, faces));
        pieces.collect::<Vec<_>>()
    };
    assert!(matches!(whole_of(solids(4), 5000), Ok(Some(_))));
    assert_eq!(whole_of(solids(12), 5000).err(), Some(Flaw::TooManyFaces));

    // It gives up while that still takes seconds: every step multiplies the triangles.
    let began = Instant::now();
    let small = other(cube(0.001).unwrap(), at([0.0; 3]));
    let large = combine(&grid(40), at([0.0; 3]), &[small], Combining::Join);
    assert_eq!(large.err(), Some(Flaw::TooManyFaces));
    let seconds = began.elapsed().as_secs();
    assert!(seconds < 60, "{seconds} s");
}

#[test]
fn pieces_that_overlap_count_once() {
    let here = at([0.0; 3]);
    let row = overlapping(5);
    let long = at([0.5, 0.0, 0.0]).resized([4.0, 1.0, 1.0], [0.5, 0.0, 0.0]);
    let long = other(cube(1.0).unwrap(), long.unwrap());
    // The row is 2 m long, and the box around it 4 m.
    let left = made(
        &long.mesh,
        long.transform,
        &[other(row.clone(), here)],
        Combining::Cut,
    );
    assert_near(volume(&left, long.transform), 2.0);
    let small = [other(rod(0.25, 2.0, 4), at([0.5, 0.0, -0.5]))];
    let whole = made(&row, here, &small, Combining::Join);
    let hole = made(&row, here, &small, Combining::Cut);
    assert_near(volume(&whole, here) - volume(&hole, here), 0.125 * 2.0);
}

/// Any two bodies: together they are as large as both of them without what they share.
#[test]
fn the_volumes_fit_together() {
    let mut state = 7_u64;
    let mut below = |limit: u64| {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = state;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (value ^ (value >> 31)) % limit
    };
    let mut failed = vec![];
    for run in 0..1500 {
        let body = |below: &mut dyn FnMut(u64) -> u64| {
            let (mesh, counted) = match below(5) {
                0 | 1 => (cube(1.0).unwrap(), 1.0),
                2 => (rod(0.5, 1.0, [3, 4, 8, 32][below(4) as usize]), 1.0),
                3 => {
                    let count = 2 + below(6) as u32;
                    let seen = 1.0 + f64::from(count - 1) / 4.0;
                    (overlapping(count), seen / f64::from(count))
                }
                _ => (ball(0.5, 16), 1.0),
            };
            let on_grid = below(3) > 0;
            let mut number = |range: f32| match on_grid {
                true => (below(9) as f32 - 4.0) / 4.0 * range,
                false => (below(2001) as f32 - 1000.0) / 1000.0 * range,
            };
            let place = [number(1.0), number(1.0), number(1.0)];
            let angle = number(1.0) * 4.0 * FRAC_PI_4 as f32;
            let scale = [0; 3].map(|_| [1.0, 1.0, 1.0, 0.01, 0.3, 4.0][below(6) as usize]);
            let axis = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.3, 0.5, 0.8]][below(3) as usize];
            let far = [0.0, 0.0, 0.0, 1000.0][below(4) as usize];
            let turn = Quat::from_axis_angle(glam::Vec3::from(axis).normalize(), angle);
            let transform = Transform {
                position: [place[0] + far, place[1], place[2]],
                rotation: turn.to_array(),
                scale,
            };
            (mesh, transform.checked().unwrap(), counted)
        };
        let ((a, here, a_share), (b, there, b_share)) = (body(&mut below), body(&mut below));
        let others = [other(b.clone(), there)];
        let mut size = |how| match combine(&a, here, &others, how) {
            Ok(None) => volume(&a, here) * a_share,
            Ok(Some(new)) => {
                new.validate().unwrap();
                if !is_even(&new) {
                    failed.push((run, "open"));
                }
                volume(&new, here)
            }
            Err(Flaw::NothingLeft | Flaw::Apart) => 0.0,
            Err(flaw) => panic!("run {run}: {flaw:?}"),
        };
        let (all, left, both) = (
            size(Combining::Join),
            size(Combining::Cut),
            size(Combining::Overlap),
        );
        let (first, second) = (volume(&a, here) * a_share, volume(&b, there) * b_share);
        // Far out positions are less exact, and thin plates feel that most: all of their surface
        // may be off by what 32 bits cannot say, and by what counts as touching.
        let reach = |it: Transform| exact(it.position).abs().max_element() + 4.0;
        let grain = reach(here).max(reach(there)) * ROUNDING;
        let limit = 1e-5 * first.max(second) + grain * (surface(&a, here) + surface(&b, there));
        if (all - (first + second - both)).abs() > limit {
            failed.push((run, "together"));
        }
        if (left - (first - both)).abs() > limit {
            failed.push((run, "what is left"));
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

/// A plate 2 m wide on the ground, and a rod that stands in it.
fn plate_and_rod(shift: f32) -> (Session, ObjectId, ObjectId) {
    let mut session = Session::new(Document::default());
    let plate = Command::AddObject {
        shape: Shape::Cube { size: 2.0 },
        position: [0.0; 3],
        on: None,
    };
    let rod = Command::AddObject {
        shape: Shape::Cylinder {
            radius: 0.25,
            height: 4.0,
            segments: 16,
        },
        position: [shift, 0.0, -1.0],
        on: None,
    };
    session.execute(plate).unwrap();
    session.execute(rod).unwrap();
    let ids: Vec<_> = session.document().object_ids().collect();
    (session, ids[0], ids[1])
}

#[test]
fn the_command_leaves_one_object() {
    for (how, height) in [
        (Combining::Join, 4.0),
        (Combining::Cut, 2.0),
        (Combining::Overlap, 2.0),
    ] {
        let (mut session, plate, rod) = plate_and_rod(0.5);
        let follow = Command::AddObject {
            shape: Shape::Cube { size: 0.1 },
            position: [5.0, 0.0, 0.0],
            on: None,
        };
        session.execute(follow).unwrap();
        let last = session.document().object_ids().last().unwrap();
        let (objects, to) = (vec![last], rod);
        session
            .execute(Command::AttachObjects { objects, to })
            .unwrap();
        let before = session.document().object(plate).unwrap().transform;
        let (objects, into) = (vec![rod, plate], plate);
        let combine = Command::CombineObjects { objects, into, how };
        session.execute(combine).unwrap();
        let document = session.document();
        assert_eq!(document.object_ids().collect::<Vec<_>>(), [plate, last]);
        assert_eq!(document.object(plate).unwrap().transform, before);
        assert_eq!(document.object(last).unwrap().follows, Some(plate));
        assert!(is_even(document.mesh_of(plate).unwrap()));
        let size = document.exact_bounds(plate).unwrap().unwrap();
        assert!((size.max[2] - size.min[2] - height).abs() < 1e-5, "{how:?}");
        session.undo().unwrap();
        assert_eq!(session.document().object_ids().count(), 3);
    }
}

/// Every part has another number afterwards.
#[test]
fn nothing_stays_selected_while_editing() {
    let (mut session, plate, rod) = plate_and_rod(0.0);
    let kind = crate::edit::ElementKind::Edges;
    let object = plate;
    session
        .execute(Command::StartEditing { object, kind })
        .unwrap();
    let elements = Elements::Edges([[0, 1], [0, 4]].into());
    let how = crate::edit::SelectHow::Replace;
    session
        .execute(Command::SelectElements { elements, how })
        .unwrap();
    let (objects, how) = (vec![plate, rod], Combining::Cut);
    session
        .execute(Command::CombineObjects {
            objects,
            into: plate,
            how,
        })
        .unwrap();
    let edit = session.document().edit().unwrap();
    assert_eq!(
        (edit.object, &*edit.elements),
        (plate, &Elements::none(kind))
    );
}

#[test]
fn the_command_says_why_not() {
    let run = |session: &mut Session, objects: Vec<ObjectId>, into, how| {
        session.execute(Command::CombineObjects { objects, into, how })
    };
    let (mut session, plate, rod) = plate_and_rod(5.0);
    let both = vec![plate, rod];
    let result = run(&mut session, both.clone(), plate, Combining::Cut);
    assert_eq!(result.err(), Some(CoreError::NotTouching));
    let result = run(&mut session, both.clone(), plate, Combining::Overlap);
    assert_eq!(result.err(), Some(CoreError::NotTouching));
    let result = run(&mut session, vec![plate], plate, Combining::Join);
    assert_eq!(result.err(), Some(CoreError::TooFewSelected { needed: 2 }));

    let sheet = Command::AddObject {
        shape: Shape::Plane {
            size: 1.0,
            segments: 1,
        },
        position: [0.0, 0.0, 1.0],
        on: None,
    };
    session.execute(sheet).unwrap();
    let sheet = session.document().object_ids().last().unwrap();
    let result = run(&mut session, vec![plate, sheet], plate, Combining::Cut);
    assert_eq!(result.err(), Some(CoreError::NotClosed(sheet)));
    let result = run(&mut session, vec![plate, sheet], sheet, Combining::Join);
    assert_eq!(result.err(), Some(CoreError::NotClosed(sheet)));

    let (mut session, plate, rod) = plate_and_rod(0.0);
    let size = Command::SetSize {
        object: rod,
        size: [9.0; 3],
    };
    session.execute(size).unwrap();
    let result = run(&mut session, vec![plate, rod], plate, Combining::Cut);
    assert_eq!(result.err(), Some(CoreError::NothingLeft));
}
