//! Rounding edges off: how wide the strips become, how they meet, and what is left alone.

use glam::{DQuat, DVec3};

use super::*;

fn bevel(width: f32, segments: u32) -> Command {
    Command::BevelEdges { width, segments }
}

fn start(mesh: MeshData, transform: Transform) -> Session {
    let mut session = edit(mesh, transform);
    run(&mut session, Command::SelectKind { kind: EDGES });
    session
}

fn select_all(session: &mut Session) {
    run(session, Command::SelectBy { by: SelectBy::All });
}

/// The edges whose ends both are where `is_there` says.
fn edges_where(mesh: &MeshData, is_there: impl Fn([f32; 3]) -> bool) -> Elements {
    let topology = Topology::of(mesh);
    let edges = topology.edges().iter().copied();
    let is_there = |point: u32| is_there(mesh.points()[point as usize]);
    let edges: Vec<_> = edges
        .filter(|ends| ends.iter().all(|&end| is_there(end)))
        .collect();
    assert!(!edges.is_empty());
    Elements::Edges(edges)
}

/// Edges that only one face has.
fn open_edges(mesh: &MeshData) -> usize {
    let topology = Topology::of(mesh);
    let edges = 0..topology.edge_count() as u32;
    edges
        .filter(|&edge| topology.sides(edge).len() == 1)
        .count()
}

/// No face without a surface, none turned against its neighbours.
fn is_clean(mesh: &MeshData) -> bool {
    let place = |point: &u32| space::exact(mesh.points()[*point as usize]);
    mesh.faces().all(|face| {
        let corners: Vec<_> = face.iter().map(place).collect();
        space::area_normal(&corners).length() > 1e-8
    })
}

/// A block with a corner cut out of it: an L that stands on the floor, 1 m high.
fn corner_block() -> MeshData {
    let outline = [
        [0.0, 0.0],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 2.0],
    ];
    let points = [0.0, 1.0].iter();
    let points = points.flat_map(|&z| outline.map(|[x, y]| [x, y, z]));
    let mut corners: Vec<u32> = (0..6).rev().chain(6..12).collect();
    for side in 0..6 {
        let next = (side + 1) % 6;
        corners.extend([side, next, next + 6, side + 6]);
    }
    let starts = [0, 6].into_iter().chain((0..=6).map(|side| 12 + 4 * side));
    MeshData::new(points.collect(), starts.collect(), corners).unwrap()
}

const TOP: [[u32; 2]; 4] = [[4, 5], [5, 6], [6, 7], [4, 7]];

#[test]
fn one_edge_of_a_cube() {
    let mut session = start(cube(1.0).unwrap(), Transform::default());
    select(&mut session, Elements::Edges(vec![[4, 5]]));
    run(&mut session, bevel(0.1, 1));
    // The faces at both ends get one more corner, nothing else is new.
    assert_eq!(counts(mesh(&session)), (10, 15, 7));
    assert!(is_closed(mesh(&session)));
    assert_near(volume(mesh(&session)), 1.0 - 0.1 * 0.1 / 2.0);
    assert_eq!(selected(&session).len(), 4);
    session.undo().unwrap().unwrap();
    assert_eq!(*mesh(&session), cube(1.0).unwrap());

    run(&mut session, bevel(0.1, 3));
    assert_eq!(counts(mesh(&session)), (14, 21, 9));
    assert!(is_closed(mesh(&session)));
    // A twelve-sided wheel fits into the corner.
    let wheel = 3.0 * 0.1 * 0.1 * f64::to_radians(30.0).sin() / 2.0;
    assert_near(volume(mesh(&session)), 1.0 - (0.1 * 0.1 - wheel));
}

#[test]
fn the_rim_of_a_face() {
    for (segments, faces) in [(1, 6 + 4), (3, 6 + 12)] {
        let mut session = start(cube(1.0).unwrap(), Transform::default());
        select(&mut session, Elements::Edges(TOP.to_vec()));
        run(&mut session, bevel(0.1, segments));
        // The strips meet at a slant, without a patch in the corner.
        assert_eq!(mesh(&session).face_count(), faces);
        assert!(is_closed(mesh(&session)) && is_clean(mesh(&session)));
        if segments == 1 {
            // The top layer is a cut-off pyramid.
            let (low, high) = (1.0_f64, 0.8_f64 * 0.8);
            let layer = 0.1 * (low + high + (low * high).sqrt()) / 3.0;
            assert_near(volume(mesh(&session)), 0.9 + layer);
        }
    }
    // A selected face means its edges, and faces are selected again afterwards.
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, bevel(0.1, 1));
    assert_eq!(*selected(&session), Elements::Faces(vec![6, 7, 8, 9]));
}

#[test]
fn all_edges_of_a_cube() {
    let mut session = start(cube(1.0).unwrap(), Transform::default());
    select_all(&mut session);
    run(&mut session, bevel(0.1, 1));
    assert_eq!(counts(mesh(&session)), (24, 48, 26));
    assert!(is_closed(mesh(&session)) && is_clean(mesh(&session)));
    let (edges, corners) = (12.0 * 0.8 * 0.005, 8.0 * 0.001 * 5.0 / 6.0);
    assert_near(volume(mesh(&session)), 1.0 - edges - corners);
    session.undo().unwrap().unwrap();

    for segments in 2..=7 {
        run(&mut session, bevel(0.1, segments));
        let mesh = mesh(&session);
        assert!(is_closed(mesh) && is_clean(mesh), "{segments}");
        // Every point in a corner lies on a ball.
        for point in mesh.points() {
            let place = space::exact(*point) - glam::DVec3::new(0.0, 0.0, 0.5);
            let beyond = (place.abs() - 0.4).max(glam::DVec3::ZERO);
            assert!(
                (beyond.length() - 0.1).abs() < 1e-6,
                "{segments}: {point:?}"
            );
        }
        session.undo().unwrap().unwrap();
    }
}

#[test]
fn an_edge_inside_a_sheet() {
    for segments in [1, 3] {
        let mut session = start(plane_grid(3.0, 3).unwrap(), Transform::default());
        let middle = edges_where(mesh(&session), |[x, y, _]| {
            x.abs() < 0.6 && y < 0.0 && y > -0.6
        });
        assert_eq!(middle.len(), 1);
        select(&mut session, middle);
        run(&mut session, bevel(0.2, segments));
        // Everything stays flat and in its place.
        assert_near(area(mesh(&session)), 9.0);
        assert_eq!(open_edges(mesh(&session)), 12);
        assert!(is_clean(mesh(&session)));

        // From one side to the other.
        let mut session = start(plane_grid(3.0, 3).unwrap(), Transform::default());
        let line = edges_where(mesh(&session), |[_, y, _]| y < 0.0 && y > -0.6);
        select(&mut session, line);
        run(&mut session, bevel(0.2, segments));
        assert_near(area(mesh(&session)), 9.0);
        assert_eq!(mesh(&session).face_count(), 9 + 3 * segments as usize);
        assert_eq!(open_edges(mesh(&session)), 12 + 2 * segments as usize);

        // All of them; the outer ones have only one face and stay.
        let mut session = start(plane_grid(3.0, 3).unwrap(), Transform::default());
        select_all(&mut session);
        run(&mut session, bevel(0.2, segments));
        assert_near(area(mesh(&session)), 9.0);
        assert!(is_clean(mesh(&session)));
    }
}

fn area(mesh: &MeshData) -> f64 {
    let place = |point: &u32| space::exact(mesh.points()[*point as usize]);
    let part = |face: &[u32]| {
        let corners: Vec<_> = face.iter().map(place).collect();
        space::area_normal(&corners).length() / 2.0
    };
    mesh.faces().map(part).sum()
}

#[test]
fn around_a_cap_and_down_the_side_of_a_cylinder() {
    for segments in [1, 4] {
        let mut session = start(cylinder(), Transform::default());
        let rim = edges_where(mesh(&session), |[_, _, z]| z > 0.9);
        assert_eq!(rim.len(), 12);
        select(&mut session, rim);
        run(&mut session, bevel(0.05, segments));
        assert_eq!(mesh(&session).face_count(), 14 + 12 * segments as usize);
        assert!(is_closed(mesh(&session)) && is_clean(mesh(&session)));

        // One edge of the rim ends where the rim goes on almost straight.
        let mut session = start(cylinder(), Transform::default());
        let one = edges_where(mesh(&session), |[x, y, z]| z > 0.9 && x > 0.4 && y > -0.1);
        assert_eq!(one.len(), 1);
        select(&mut session, one);
        run(&mut session, bevel(0.05, segments));
        assert!(is_closed(mesh(&session)) && is_clean(mesh(&session)));

        let mut session = start(cylinder(), Transform::default());
        select_all(&mut session);
        run(&mut session, bevel(0.02, segments));
        assert!(is_closed(mesh(&session)) && is_clean(mesh(&session)));
        assert!(volume(mesh(&session)) < volume(&cylinder()));
    }
}

#[test]
fn edges_that_cannot_be_round_are_left_out() {
    // The wire and the outline of the square: there is no second face anywhere.
    let mut session = start(with_loose_parts(), Transform::default());
    select_all(&mut session);
    assert_eq!(fails(&mut session, bevel(0.1, 1)), CoreError::CannotBevel);

    // Three faces at one edge.
    let mut session = start(three_at_one_edge(), Transform::default());
    select_all(&mut session);
    assert_eq!(fails(&mut session, bevel(0.1, 2)), CoreError::CannotBevel);

    // A wall on a floor of two parts, and the walls of a box around one of them: the edge with
    // three faces stays where it is and nothing comes apart there.
    let mut fan = cube(1.0).unwrap();
    let mut points = fan.points().to_vec();
    let [a, b] = [4, 5].map(|point: usize| points[point]);
    points.extend([a, b].map(|[x, y, z]| [x, y, z + 1.0]));
    let mut corners = fan.corners().to_vec();
    corners.extend([4, 5, 9, 8]);
    fan = MeshData::new(points, (0..=7).map(|face| face * 4).collect(), corners).unwrap();
    for segments in [1, 3] {
        let mut session = start(fan.clone(), Transform::default());
        assert_eq!(open_edges(&fan), 3);
        select_all(&mut session);
        run(&mut session, bevel(0.1, segments));
        assert_eq!(open_edges(mesh(&session)), 3);
        assert!(is_clean(mesh(&session)));
        let topology = Topology::of(mesh(&session));
        let shared = edges_where(mesh(&session), |place| place == a || place == b);
        let Elements::Edges(shared) = shared else {
            panic!("edges expected")
        };
        let [from, to] = shared[0];
        let shared = topology.edge_between(from, to).unwrap();
        assert_eq!(topology.sides(shared).len(), 3);
    }
}

#[test]
fn wires_and_single_points_stay() {
    let parts = together(&[cube(1.0).unwrap(), with_loose_parts()]);
    let mut session = start(parts, Transform::default());
    select_all(&mut session);
    run(&mut session, bevel(0.1, 2));
    let mesh = mesh(&session);
    assert_eq!(mesh.loose_edges().len(), 2);
    assert_eq!(mesh.face_count(), 6 + 12 * 2 + 8 * 3 + 1);
    let last = mesh.points().iter().filter(|point| **point == [5.0; 3]);
    assert_eq!(last.count(), 1);
}

#[test]
fn bodies_that_touch_in_a_point() {
    for segments in [1, 2, 3] {
        let mut session = start(hourglass(), Transform::default());
        select_all(&mut session);
        run(&mut session, bevel(0.1, segments));
        assert!(is_closed(mesh(&session)) && is_clean(mesh(&session)));
        // Only one of them is rounded there; the other keeps its corner.
        let mut session = start(hourglass(), Transform::default());
        select(&mut session, Elements::Edges(vec![[5, 6]]));
        run(&mut session, bevel(0.1, segments));
        assert!(is_closed(mesh(&session)) && is_clean(mesh(&session)));
    }
}

#[test]
fn an_edge_that_leads_inwards() {
    let full = 3.0;
    let inner = |[x, y, _]: [f32; 3]| x == 1.0 && y == 1.0;
    let block = corner_block();
    assert!(is_closed(&block));
    assert_near(volume(&block), full);
    for (segments, more) in [(1, 0.005), (2, 0.01 * (1.0 - f64::sqrt(0.5)))] {
        let mut session = start(block.clone(), Transform::default());
        select(&mut session, edges_where(&block, inner));
        run(&mut session, bevel(0.1, segments));
        // Here the strip fills the corner instead of cutting it off.
        assert!(is_closed(mesh(&session)) && is_clean(mesh(&session)));
        assert_near(volume(mesh(&session)), full + more);
    }
    // The upper rim, along the inner corner as well; then everything.
    let layer = |segments, elements: Option<Elements>| {
        let mut session = start(block.clone(), Transform::default());
        match elements {
            Some(elements) => select(&mut session, elements),
            None => select_all(&mut session),
        }
        run(&mut session, bevel(0.1, segments));
        assert!(is_closed(mesh(&session)) && is_clean(mesh(&session)));
        volume(mesh(&session))
    };
    let rim = || Some(edges_where(&block, |[_, _, z]| z == 1.0));
    // 8 m of edge, five corners outwards and one inwards: each takes or gives a third of a cube.
    assert_near(layer(1, rim()), full - 8.0 * 0.005 + 4.0 * 0.001 / 3.0);
    assert!(layer(4, rim()) > layer(1, rim()));
    assert!(layer(1, None) < full && layer(4, None) < full);
    // One edge of the rim that ends at the inner corner is cut off straight there.
    let one = edges_where(&block, |[x, y, z]| z == 1.0 && y == 1.0 && x >= 1.0);
    assert_near(layer(1, Some(one)), full - 0.005);
}

#[test]
fn the_width_is_real_in_a_stretched_object() {
    let transform = crooked();
    for segments in [1, 4] {
        let mut session = start(cube(1.0).unwrap(), transform);
        select(&mut session, Elements::Edges(vec![[4, 5]]));
        run(&mut session, bevel(0.1, segments));
        // 0.5 m deep and 1.5 m high because of the stretching.
        let points = mesh(&session).points();
        let new = &points[6..];
        let back = new.iter().map(|point| f64::from(point[1]));
        let low = new.iter().map(|point| f64::from(point[2]));
        assert_near(back.fold(f64::NEG_INFINITY, f64::max), -0.5 + 0.1 / 0.5);
        assert_near(low.fold(f64::INFINITY, f64::min), 1.0 - 0.1 / 1.5);
        assert!(is_closed(mesh(&session)));
    }
}

#[test]
fn a_strip_becomes_as_wide_as_fits() {
    let mut session = start(cube(1.0).unwrap(), Transform::default());
    select_all(&mut session);
    for segments in [1, 3] {
        run(&mut session, bevel(50.0, segments));
        assert!(is_closed(mesh(&session)) && is_clean(mesh(&session)));
        let bounds = mesh(&session).bounds().unwrap();
        assert_eq!((bounds.min[2], bounds.max[2]), (0.0, 1.0));
        session.undo().unwrap().unwrap();
    }
    // The strip on the wide arm of the block stops before the inner corner.
    let block = corner_block();
    let mut session = start(block.clone(), Transform::default());
    let outer = edges_where(&block, |[x, _, z]| x == 0.0 && z == 1.0);
    select(&mut session, outer);
    run(&mut session, bevel(50.0, 1));
    assert!(is_closed(mesh(&session)));
    assert!(
        mesh(&session)
            .points()
            .iter()
            .all(|point| point[0] <= 2.0 && point[2] >= 0.0)
    );
    assert!(volume(mesh(&session)) > 2.0 - 1e-6);
}

#[test]
fn how_much_room_there_is_can_be_asked_before() {
    let room = |session: &Session| session.document().bevel_room();
    let mut session = start(cube(1.0).unwrap(), Transform::default());
    assert_eq!(room(&session), Ok(None));
    select(&mut session, Elements::Edges(vec![[4, 5]]));
    // Up to the edges on the other side of both faces.
    let one = room(&session).unwrap().unwrap();
    assert!((0.99..1.0).contains(&one), "{one}");
    select_all(&mut session);
    let all = room(&session).unwrap().unwrap();
    assert!((0.49..0.5).contains(&all), "{all}");
    // Whoever asks for more gets just that, with any number of segments.
    for segments in [1, 4] {
        run(&mut session, bevel(all, segments));
        let exact = mesh(&session).clone();
        session.undo().unwrap().unwrap();
        run(&mut session, bevel(50.0, segments));
        let points = exact.points().iter().zip(mesh(&session).points());
        for (a, b) in points {
            assert!((0..3).all(|axis| (a[axis] - b[axis]).abs() < 1e-6));
        }
        session.undo().unwrap().unwrap();
    }

    // The same object 1 km and 1 mm large, in the world and in its own space.
    for size in [1000.0, 0.001] {
        let mut large = start(cube(size).unwrap(), Transform::default());
        select_all(&mut large);
        let room = room(&large).unwrap().unwrap() / size;
        assert!((0.49..0.5).contains(&room), "{size}: {room}");
        run(&mut large, bevel(size / 10.0, 4));
        assert!(is_closed(mesh(&large)));
    }

    // Nothing but open edges, and nobody who edits.
    let mut session = start(plane_grid(1.0, 1).unwrap(), Transform::default());
    select_all(&mut session);
    assert_eq!(room(&session), Ok(None));
    run(&mut session, Command::StopEditing {});
    assert_eq!(room(&session), Err(CoreError::NotEditing));
}

#[test]
fn a_selected_line_may_end_or_turn_anywhere() {
    // On a body of 3 x 3 x 3: along an edge, up to the middle of it, around a corner and
    // across a face, with every number of segments.
    let mut session = edit_cube();
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, Command::SubdivideElements { cuts: 2 });
    let body = mesh(&session).clone();
    let topology = Topology::of(&body);
    for first in topology.edges().iter().step_by(5) {
        for second in topology.edges().iter().step_by(7) {
            for segments in [1, 2, 3] {
                let mut session = start(body.clone(), Transform::default());
                select(&mut session, Elements::Edges(vec![*first, *second]));
                run(&mut session, bevel(0.05, segments));
                assert!(is_closed(mesh(&session)), "{first:?} {second:?} {segments}");
                assert!(is_clean(mesh(&session)), "{first:?} {second:?} {segments}");
                assert!(volume(mesh(&session)) < 1.0 + 1e-6);
                assert!(volume(mesh(&session)) > 0.99);
            }
        }
    }
    let mut session = start(body, Transform::default());
    select_all(&mut session);
    run(&mut session, bevel(0.05, 4));
    assert!(is_closed(mesh(&session)) && is_clean(mesh(&session)));
}

#[test]
fn a_part_of_an_edge_becomes_a_notch() {
    // Two faces of a cube share an edge that is divided in three.
    let mut points = cube(1.0).unwrap().points().to_vec();
    let corners = cube(1.0).unwrap().corners().to_vec();
    let lerp = |share: f32| {
        std::array::from_fn(|axis| points[4][axis] * (1.0 - share) + points[5][axis] * share)
    };
    let new = [lerp(0.25), lerp(0.75)];
    points.extend(new);
    let (mut starts, mut all) = (vec![0], vec![]);
    for face in corners.chunks(4) {
        for (index, &corner) in face.iter().enumerate() {
            all.push(corner);
            match (corner, face[(index + 1) % 4]) {
                (4, 5) => all.extend([8, 9]),
                (5, 4) => all.extend([9, 8]),
                _ => {}
            }
        }
        starts.push(all.len() as u32);
    }
    let body = MeshData::new(points, starts, all).unwrap();
    assert!(is_closed(&body));
    for segments in [1, 3] {
        let mut session = start(body.clone(), Transform::default());
        select(&mut session, Elements::Edges(vec![[8, 9]]));
        run(&mut session, bevel(0.1, segments));
        assert!(is_closed(mesh(&session)) && is_clean(mesh(&session)));
        let left = volume(mesh(&session));
        assert!(left < 1.0 - 0.001 && left > 0.99, "{left}");
    }
}

#[test]
fn smooth_faces_leave_smooth_strips() {
    let mut session = edit(cylinder(), Transform::default());
    let sides: Vec<_> = (0..14_u32)
        .filter(|&face| mesh(&session).face(face as usize).unwrap().len() == 4)
        .collect();
    select(&mut session, Elements::Faces(sides));
    run(&mut session, Command::SetFacesSmooth { smooth: true });
    run(&mut session, Command::SelectKind { kind: EDGES });
    let rim = edges_where(mesh(&session), |[_, _, z]| z > 0.9);
    select(&mut session, rim);
    run(&mut session, bevel(0.05, 2));
    let mesh = mesh(&session);
    let smooth = (0..mesh.face_count()).filter(|&face| mesh.is_smooth(face));
    assert_eq!(smooth.count(), 12 + 24);
}

#[test]
fn what_makes_no_sense_changes_nothing() {
    let mut session = start(cube(1.0).unwrap(), Transform::default());
    assert_eq!(fails(&mut session, bevel(0.1, 1)), CoreError::NeedsEdges);
    select_all(&mut session);
    let range = CoreError::SegmentsOutOfRange { max: 32 };
    assert_eq!(fails(&mut session, bevel(0.1, 0)), range);
    assert_eq!(fails(&mut session, bevel(0.1, 33)), range);
    for width in [0.0, -0.1, 1e-9] {
        assert_eq!(
            fails(&mut session, bevel(width, 1)),
            CoreError::NothingChanges
        );
    }
    for width in [f32::NAN, f32::INFINITY] {
        assert_eq!(
            fails(&mut session, bevel(width, 1)),
            CoreError::ObjectOutOfRange
        );
    }
    // A point alone has no edge.
    run(&mut session, Command::SelectKind { kind: POINTS });
    select(&mut session, Elements::Points(vec![3]));
    assert_eq!(fails(&mut session, bevel(0.1, 1)), CoreError::NeedsEdges);

    // One step back.
    select_all(&mut session);
    let depth = session.depth();
    run(&mut session, bevel(0.1, 2));
    assert_eq!(session.depth(), depth + 1);
    session.undo().unwrap().unwrap();
    assert_eq!(*mesh(&session), cube(1.0).unwrap());

    let command = bevel(0.25, 4);
    let json = serde_json::to_string(&command).unwrap();
    assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), command);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(300), failure_persistence: None, ..Default::default() })]

    /// Whatever the tools made of a closed body: with rounded edges it is still closed.
    #[test]
    fn any_closed_body_stays_closed(
        shape in 0..3_usize,
        steps in prop::collection::vec((any_elements(), any_tool()), 0..5),
        last in any_elements(),
        width in 0.001_f32..0.5,
        segments in 1..6_u32,
    ) {
        let bodies = [cube(1.0).unwrap(), cylinder(), hourglass()];
        let mut session = edit(bodies[shape].clone(), crooked());
        let mark = |session: &mut Session, kind, picks: &[prop::sample::Index]| {
            if let Some(elements) = choose(mesh(session), kind, picks) {
                select(session, elements);
            }
        };
        for ((kind, picks), tool) in steps {
            mark(&mut session, kind, &picks);
            let _ = session.execute(tool);
            if mesh(&session).face_count() > 2000 {
                break;
            }
        }
        mark(&mut session, last.0, &last.1);
        let before = mesh(&session).clone();
        if session.execute(bevel(width, segments)).is_ok() {
            check(session.document());
            let after = mesh(&session);
            prop_assert!(after.face_count() > before.face_count());
            if open_edges(&before) == 0 {
                prop_assert_eq!(open_edges(after), 0);
            }
            if is_closed(&before) {
                prop_assert!(is_closed(after));
            }
        }
    }
}

/// A many-sided body with something of everything: sharp and blunt edges, points with many
/// neighbours.
#[test]
fn a_ball_with_all_edges_rounded_stays_a_ball() {
    let ball = Shape::Sphere {
        radius: 1.0,
        segments: 24,
        rings: 12,
    };
    let mut session = start(ball.mesh().unwrap(), Transform::default());
    select_all(&mut session);
    for segments in [1, 2, 3] {
        run(&mut session, bevel(0.01, segments));
        let mesh = mesh(&session);
        assert!(is_closed(mesh) && is_clean(mesh));
        for point in mesh.points() {
            let away = (space::exact(*point) - glam::DVec3::Z).length();
            assert!(away < 1.0 + 1e-6 && away > 0.98, "{point:?}");
        }
        session.undo().unwrap().unwrap();
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(300), failure_persistence: None, ..Default::default() })]

    /// Both sides of a symmetric body come out alike.
    #[test]
    fn both_sides_are_rounded_alike(
        shape in 0..4_usize,
        picks in any_elements(),
        width in 0.01_f32..0.5,
        segments in 1..5_u32,
    ) {
        let small = Shape::Cylinder { radius: 0.5, height: 1.0, segments: 8 };
        let bodies = [cube(1.0), plane_grid(1.0, 4), small.mesh(), Ok(cylinder())];
        let mut session = edit(bodies[shape].clone().unwrap(), Transform::default());
        run(&mut session, Command::SelectKind { kind: picks.0 });
        run(&mut session, Command::SetMirror { on: true });
        if let Some(elements) = choose(mesh(&session), picks.0, &picks.1) {
            select(&mut session, elements);
        }
        if session.execute(bevel(width, segments)).is_ok() {
            check(session.document());
            let mesh = mesh(&session);
            for &[x, y, z] in mesh.points() {
                let has_image = |other: &[f32; 3]| {
                    let away = [other[0] + x, other[1] - y, other[2] - z];
                    away.iter().all(|it| it.abs() < 1e-4)
                };
                prop_assert!(mesh.points().iter().any(has_image), "{:?}", [x, y, z]);
            }
        }
    }
}

#[test]
fn the_tip_of_a_cone_becomes_a_dome() {
    for sides in [3, 4, 6, 9] {
        let cone = Shape::Cone {
            radius: 0.6,
            height: 1.0,
            segments: sides,
        };
        let mut session = start(cone.mesh().unwrap(), Transform::default());
        select_all(&mut session);
        run(&mut session, bevel(0.1, 4));
        assert!(is_closed(mesh(&session)) && is_clean(mesh(&session)));
        // No dent: the highest point is the one in the middle, and it is a single one.
        let points = mesh(&session).points().iter();
        let top = points.max_by(|a, b| a[2].total_cmp(&b[2])).unwrap();
        assert!(
            top[0].abs() < 1e-4 && top[1].abs() < 1e-4,
            "{sides}: {top:?}"
        );
        assert!(top[2] < 1.0);
    }
}

#[test]
fn an_edge_may_end_in_the_middle_of_a_straight_line() {
    for step in 0..40 {
        // Turned, so that rounding decides to which side the straight corners lean.
        let turn = DQuat::from_scaled_axis(DVec3::new(0.3, 0.7, 0.2) * f64::from(step));
        let turned = |place: DVec3| (turn * place).as_vec3().to_array();
        let block = cube(1.0).unwrap();
        let points = block.points().iter().map(|&it| turned(space::exact(it)));
        let block = block.with_points(points.collect()).unwrap();
        for (is_cut_across, segments) in [(false, 1), (false, 3), (true, 1), (true, 3)] {
            let mut session = start(block.clone(), Transform::default());
            if is_cut_across {
                // Only the face at the top, so that the one beside it has the straight corner.
                run(&mut session, Command::SelectKind { kind: FACES });
                let top = Topology::of(&block);
                let is_top = |face: &u32| merge::sorted(top.points(*face)) == [4, 5, 6, 7];
                let top = (0..6).filter(is_top).collect();
                select(&mut session, Elements::Faces(top));
                run(
                    &mut session,
                    Command::Bisect {
                        place: turned(DVec3::Z * 0.5),
                        direction: turned(DVec3::X),
                        keep: BisectKeep::Both,
                        close: false,
                    },
                );
                run(&mut session, Command::SelectKind { kind: EDGES });
            } else {
                select(&mut session, Elements::Edges(vec![[4, 5]]));
                run(&mut session, Command::SubdivideElements { cuts: 1 });
            }
            let topology = Topology::of(mesh(&session));
            let half = topology.edges().iter().copied();
            let half = half.filter(|ends| ends[0] == 4 && ends[1] > 7).collect();
            select(&mut session, Elements::Edges(half));
            run(&mut session, bevel(0.05, segments));
            for &point in mesh(&session).points() {
                let place = turn.inverse() * space::exact(point);
                let is_inside = (place - DVec3::Z * 0.5).abs().max_element() < 0.5 + 1e-5;
                assert!(is_inside, "{step} {is_cut_across} {segments}: {place}");
            }
        }
    }
}

/// Seen along its mean direction such a face folds back, and what is inwards at one edge is
/// outwards at the next. A fold of a quarter turn is neither a sharp corner nor a blunt one.
#[test]
fn the_rim_of_a_face_that_goes_around_a_body_stays_near_it() {
    const WIDTH: f32 = 0.005;
    for segments in [3, 4, 6, 8, 12] {
        let round = Shape::Cylinder {
            radius: 0.5,
            height: 1.0,
            segments,
        };
        for (count, edge) in (2..segments).flat_map(|it| (0..segments).map(move |edge| (it, edge)))
        {
            let mut session = edit(round.mesh().unwrap(), Transform::default());
            let sides = Topology::of(mesh(&session));
            let is_side = |face: &u32| {
                let points = sides.points(*face).iter();
                points.filter(|&&point| point < segments).count() == 2
            };
            let faces = 0..mesh(&session).face_count() as u32;
            let around: Vec<_> = faces.filter(is_side).take(count as usize).collect();
            select(&mut session, Elements::Faces(around));
            run(&mut session, Command::DissolveElements {});
            let before = mesh(&session).clone();
            run(&mut session, Command::SelectKind { kind: EDGES });
            let mut ends = [edge, (edge + 1) % segments];
            ends.sort_unstable();
            select(&mut session, Elements::Edges(vec![ends]));
            run(&mut session, bevel(WIDTH, 1));
            let edges = Topology::of(&before);
            let edges = edges.edges().iter();
            let edges: Vec<_> = edges
                .map(|ends| ends.map(|end| space::exact(before.points()[end as usize])))
                .collect();
            for &point in mesh(&session).points() {
                let place = space::exact(point);
                let away = edges.iter().map(|&[a, b]| {
                    let along = ((place - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                    place.distance(a.lerp(b, along))
                });
                let away = away.fold(f64::INFINITY, f64::min);
                let what = format!("{count} of {segments}, {ends:?}: {point:?}");
                assert!(away < f64::from(WIDTH) * 3.0, "{what} is {away} away");
                // The far end of a face that goes more than half around is seen from behind. There
                // the rim may lie beside the body, but not farther than it is wide.
                let beside = (-point[2]).max(point[2] - 1.0);
                let most = if count * 2 > segments { WIDTH } else { 0.0 };
                assert!(beside < most + 1e-6, "{what} is {beside} beside it");
            }
        }
    }
}
