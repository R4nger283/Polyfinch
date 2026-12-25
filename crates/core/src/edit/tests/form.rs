//! Thicker and thinner, evened out, round, and scattered.

use super::*;
use crate::edit::mirror::Mirror;

fn inflate(distance: f32) -> Command {
    let soft = None;
    Command::InflateElements { distance, soft }
}

fn relax(strength: f32, repeats: u32, rim: bool) -> Command {
    Command::RelaxElements {
        strength,
        repeats,
        rim,
        soft: None,
    }
}

fn to_sphere(share: f32) -> Command {
    Command::ElementsToSphere { share, soft: None }
}

fn scatter(distance: f32, seed: u32) -> Command {
    Command::ScatterElements {
        distance,
        seed,
        soft: None,
    }
}

/// Everything of it selected.
fn whole(mesh: MeshData, kind: ElementKind, transform: Transform) -> Session {
    let mut session = edit(mesh, transform);
    run(&mut session, Command::SelectKind { kind });
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    session
}

/// Every point in the world.
fn world(session: &Session) -> Vec<glam::DVec3> {
    let document = session.document();
    let object = document.object(document.editing().unwrap().object).unwrap();
    let space = Space::of(object.transform);
    let points = mesh(session).points().iter();
    points.map(|&point| space.to_world(point)).collect()
}

/// Every point has its mirror image.
fn is_symmetric(mesh: &MeshData) -> bool {
    let topology = Topology::of(mesh);
    let mirror = Mirror::of(&topology);
    (0..mesh.point_count() as u32).all(|point| mirror.image(point).is_some())
}

#[test]
fn a_body_grows_evenly_on_all_sides() {
    let mut session = whole(cube(1.0).unwrap(), POINTS, Transform::default());
    let depth = session.depth();
    run(&mut session, inflate(0.1));
    assert_near(volume(mesh(&session)), 1.2_f64.powi(3));
    assert_eq!(selected(&session).len(), 8);
    run(&mut session, inflate(-0.3));
    assert_near(volume(mesh(&session)), 0.6_f64.powi(3));
    session.undo().unwrap().unwrap();
    session.undo().unwrap().unwrap();
    assert_eq!(session.depth(), depth);
    assert_eq!(*mesh(&session), cube(1.0).unwrap());

    // Every wall is 10 cm farther out, also of a stretched and turned one: 2 x 0.5 x 1.5 m.
    let mut session = whole(cube(1.0).unwrap(), FACES, crooked());
    run(&mut session, inflate(0.1));
    let size = mesh(&session).bounds().unwrap().size();
    for (axis, expected) in [2.2, 0.7, 1.7].into_iter().enumerate() {
        let scale = f64::from(crooked().scale[axis]);
        assert_near(f64::from(size[axis]) * scale, expected);
    }
}

#[test]
fn only_the_selected_faces_say_where_it_goes() {
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, inflate(0.25));
    assert_near(volume(mesh(&session)), 1.25);
    // A cap with many corners; a sheet moves to its front as a whole.
    let round = cylinder();
    let before = volume(&round);
    let cap = (0..).zip(round.faces()).find(|(_, face)| face.len() > 4);
    let cap = cap.unwrap().0;
    let mut session = edit(round, Transform::default());
    select(&mut session, Elements::Faces(vec![cap]));
    run(&mut session, inflate(0.5));
    assert!((volume(mesh(&session)) - 1.5 * before).abs() < 1e-5);
    let mut session = whole(plane_grid(1.0, 3).unwrap(), EDGES, Transform::default());
    run(&mut session, inflate(0.2));
    let points = mesh(&session).points();
    assert!(points.iter().all(|point| (point[2] - 0.2).abs() < 1e-6));
}

#[test]
fn wires_and_points_have_no_front() {
    let mut session = whole(with_loose_parts(), POINTS, Transform::default());
    run(&mut session, inflate(0.5));
    let points = mesh(&session).points();
    assert!(points[..4].iter().all(|point| point[2] == 0.5));
    assert_eq!(points[4..], with_loose_parts().points()[4..]);
    select(&mut session, Elements::Points(vec![4, 5, 6]));
    let error = fails(&mut session, inflate(0.5));
    assert_eq!(error, CoreError::NothingChanges);
}

#[test]
fn forms_that_change_nothing_or_are_impossible_are_refused() {
    let mut session = edit_cube();
    for command in [
        inflate(0.1),
        relax(0.5, 1, false),
        to_sphere(0.5),
        scatter(0.1, 1),
    ] {
        assert_eq!(fails(&mut session, command), CoreError::NoElements);
    }
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    for command in [
        inflate(0.0),
        relax(0.0, 1, false),
        to_sphere(0.0),
        // Its corners lie on a ball already.
        to_sphere(1.0),
    ] {
        assert_eq!(fails(&mut session, command), CoreError::NothingChanges);
    }
    for value in [-0.1, 1.1, f32::NAN] {
        for command in [relax(value, 1, false), to_sphere(value)] {
            let error = fails(&mut session, command);
            assert!(matches!(error, CoreError::ValueOutOfRange { .. }));
        }
    }
    for repeats in [0, 101] {
        let error = fails(&mut session, relax(0.5, repeats, false));
        assert!(matches!(error, CoreError::ValueOutOfRange { .. }));
    }
    for distance in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let error = fails(&mut session, scatter(distance, 1));
        assert!(matches!(error, CoreError::Shape(_)));
    }
    let error = fails(&mut session, inflate(f32::NAN));
    assert_eq!(error, CoreError::ObjectOutOfRange);
    // A flat sheet is even already, and all points of a single face are on its rim.
    let mut session = whole(plane_grid(1.0, 3).unwrap(), FACES, Transform::default());
    let error = fails(&mut session, relax(1.0, 5, false));
    assert_eq!(error, CoreError::NothingChanges);
}

/// A sheet of 4 x 4 with one point of its rim and its middle pulled up.
fn bumpy() -> (MeshData, [u32; 2]) {
    let sheet = plane_grid(1.0, 4).unwrap();
    let mut points = sheet.points().to_vec();
    let at = |x: f32, y: f32| {
        let is_there = |it: &[f32; 3]| (it[0] - x).abs() < 1e-4 && (it[1] - y).abs() < 1e-4;
        points.iter().position(is_there).unwrap()
    };
    let (middle, rim) = (at(0.0, 0.0), at(0.0, 0.5));
    points[middle][2] = 0.8;
    points[rim][2] = 0.4;
    let mesh = sheet.with_points(points).unwrap();
    (mesh, [middle as u32, rim as u32])
}

#[test]
fn bumps_are_evened_out_but_the_rim_stays() {
    let (sheet, [middle, rim]) = bumpy();
    let height = |session: &Session, point: u32| mesh(session).points()[point as usize][2];
    for (strength, left) in [(0.5, 0.4), (1.0, 0.0)] {
        let mut session = whole(sheet.clone(), POINTS, Transform::default());
        run(&mut session, relax(strength, 1, false));
        assert_near(f64::from(height(&session, middle)), left);
        assert_eq!(height(&session, rim), 0.4_f32);
    }
    let outline = |mesh: &MeshData| {
        let topology = Topology::of(mesh);
        let rim = (0..topology.edge_count() as u32).filter(|&it| topology.sides(it).len() == 1);
        let ends = rim.flat_map(|edge| topology.ends(edge));
        ends.map(|point| mesh.points()[point as usize])
            .collect::<Vec<_>>()
    };
    let mut session = whole(sheet.clone(), POINTS, Transform::default());
    run(&mut session, relax(0.7, 20, false));
    assert_eq!(outline(mesh(&session)), outline(&sheet));
    // When asked for, the line of the rim becomes even as well.
    let mut session = whole(sheet, POINTS, Transform::default());
    run(&mut session, relax(1.0, 1, true));
    assert_near(f64::from(height(&session, rim)), 0.0);
}

#[test]
fn a_cube_that_is_evened_out_shrinks_but_stays_whole() {
    for transform in [Transform::default(), crooked()] {
        let mut session = whole(cube(1.0).unwrap(), FACES, transform);
        run(&mut session, relax(0.5, 3, false));
        let after = volume(mesh(&session));
        assert!(after > 0.0 && after < 0.9, "{after}");
        assert!(is_closed(mesh(&session)));
    }
    // An edge with three faces is a rim; a wire is evened out between its ends.
    let mut session = whole(three_at_one_edge(), POINTS, Transform::default());
    let error = fails(&mut session, relax(1.0, 1, false));
    assert_eq!(error, CoreError::NothingChanges);
    let points = vec![[0.0; 3], [1.0, 0.0, 1.0], [2.0, 0.0, 0.0]];
    let wire = MeshData::new(points, vec![0], vec![]).unwrap();
    let wire = wire.with_loose_edges(vec![[0, 1], [1, 2]]).unwrap();
    let mut session = whole(wire, POINTS, Transform::default());
    run(&mut session, relax(1.0, 1, false));
    let expected = [[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
    assert_eq!(mesh(&session).points(), expected);
}

#[test]
fn everything_becomes_a_ball_also_in_a_stretched_object() {
    for transform in [Transform::default(), crooked()] {
        let mut session = whole(cube(1.0).unwrap(), FACES, transform);
        run(&mut session, Command::SubdivideElements { cuts: 3 });
        let half = {
            let mut session = Session::new(session.document().clone());
            run(&mut session, to_sphere(0.5));
            world(&session)
        };
        let start = world(&session);
        run(&mut session, to_sphere(1.0));
        let points = world(&session);
        let middle =
            |points: &[glam::DVec3]| points.iter().sum::<glam::DVec3>() / points.len() as f64;
        let from = middle(&start);
        let away: Vec<_> = points.iter().map(|point| point.distance(from)).collect();
        assert!(away.iter().all(|it| (it - away[0]).abs() < 1e-5));
        for ((before, half), after) in start.iter().zip(half).zip(&points) {
            assert!(half.distance(before.midpoint(*after)) < 1e-5);
        }
        let error = fails(&mut session, to_sphere(1.0));
        assert_eq!(error, CoreError::NothingChanges);
    }
}

#[test]
fn chance_has_a_limit_and_repeats_itself() {
    for (mesh_before, transform) in [
        (plane_grid(1.0, 20).unwrap(), Transform::default()),
        (hourglass(), crooked()),
    ] {
        let after = |seed| {
            let mut session = whole(mesh_before.clone(), POINTS, transform);
            let before = world(&session);
            run(&mut session, scatter(0.02, seed));
            let after = world(&session);
            let away = before.iter().zip(&after).map(|(a, b)| a.distance(*b));
            let most = away.clone().fold(0.0, f64::max);
            assert!(most < 0.02 + 1e-6 && most > 0.012, "{most}");
            // In all directions.
            let sum: glam::DVec3 = before.iter().zip(&after).map(|(a, b)| *b - *a).sum();
            assert!(sum.length() / (before.len() as f64) < 0.01);
            after
        };
        assert_eq!(after(1), after(1));
        assert_ne!(after(1), after(2));
    }
}

#[test]
fn neighbours_come_along_softly() {
    let sheet = plane_grid(1.0, 10).unwrap();
    let is_middle = |point: &[f32; 3]| point[0].abs() < 1e-4 && point[1].abs() < 1e-4;
    let middle = sheet.points().iter().position(is_middle).unwrap() as u32;
    let mut session = edit(sheet, Transform::default());
    select(&mut session, Elements::Points(vec![middle]));
    let soft = Some(Soft {
        radius: 0.3,
        falloff: Falloff::Linear,
        connected: false,
    });
    let distance = 0.4;
    run(&mut session, Command::InflateElements { distance, soft });
    for &[x, y, z] in mesh(&session).points() {
        let near = (1.0 - x.hypot(y) / 0.3).max(0.0);
        assert!((z - 0.4 * near).abs() < 1e-5, "{x} {y} {z}");
    }
}

#[test]
fn with_a_mirror_both_sides_keep_the_same_form() {
    let commands = [
        inflate(0.1),
        relax(0.5, 3, true),
        to_sphere(0.7),
        scatter(0.05, 3),
    ];
    for command in commands {
        for (shape, face) in [
            (plane_grid(1.0, 4).unwrap(), 3),
            (cube(1.0).unwrap(), 2),
            (cylinder(), 4),
        ] {
            let mut session = edit(shape, crooked());
            run(&mut session, Command::SetMirror { on: true });
            select(&mut session, Elements::Faces(vec![face]));
            run(&mut session, Command::SubdivideElements { cuts: 2 });
            let bend = Command::MoveElements {
                offset: [0.05, 0.02, 0.1],
                soft: Some(Soft {
                    radius: 0.6,
                    falloff: Falloff::Sharp,
                    connected: false,
                }),
            };
            run(&mut session, bend);
            assert!(is_symmetric(mesh(&session)));
            let name = command.name();
            run(&mut session, command.clone());
            assert!(is_symmetric(mesh(&session)), "{name} {face}");
        }
    }

    // Each side becomes a ball of its own.
    let two = [-2.0, 2.0].map(|x| {
        let cube = cube(1.0).unwrap();
        let points = cube
            .points()
            .iter()
            .map(|point| [point[0] + x, point[1], point[2]]);
        cube.with_points(points.collect()).unwrap()
    });
    let mut session = whole(together(&two), FACES, Transform::default());
    run(&mut session, Command::SubdivideElements { cuts: 1 });
    run(&mut session, Command::SetMirror { on: true });
    run(&mut session, to_sphere(1.0));
    let bounds = mesh(&session).bounds().unwrap();
    assert!(bounds.max[0] > 2.6 && bounds.max[0] < 2.9, "{bounds:?}");
    assert!(is_symmetric(mesh(&session)));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(400), failure_persistence: None, ..Default::default() })]

    /// The advanced tools keep all points in pairs. Without splitting faces between their
    /// corners: one that lies across the mirror has no even way for that.
    #[test]
    fn advanced_tools_keep_both_sides_alike(
        shape in 0..3_usize,
        steps in prop::collection::vec((any_elements(), any_choice(), prop_oneof![
            4 => any_form(),
            1 => (-0.1_f32..0.1).prop_map(|height| {
                Command::Triangulate { way: TriangleWay::Center, height }
            }),
            1 => (0.0_f32..1.5).prop_map(|bend| Command::JoinTriangles { bend, slant: 1.0 }),
        ]), 1..7),
    ) {
        let shapes = [cube(1.0).unwrap(), plane_grid(1.0, 4).unwrap(), cylinder()];
        let mut session = edit(shapes[shape].clone(), crooked());
        run(&mut session, Command::SetMirror { on: true });
        for ((kind, picks), choice, tool) in steps {
            if let Some(elements) = choose(mesh(&session), kind, &picks) {
                select(&mut session, elements);
            }
            if session.execute(choice).is_ok() {
                check(session.document());
            }
            let command = tool.clone();
            let before = mesh(&session).points().to_vec();
            if session.execute(tool).is_ok() {
                check(session.document());
                let points = mesh(&session).points();
                for &[x, y, z] in points {
                    let has_image = |other: &[f32; 3]| {
                        let away = [other[0] + x, other[1] - y, other[2] - z];
                        away.iter().all(|it| it.abs() < 1e-3)
                    };
                    prop_assert!(points.iter().any(has_image), "{:?} {:?}", command, [x, y, z]);
                }
                // A pair that has come together in the mirror is no pair any more: from then on
                // each of the two is its own image, for all tools.
                let is_in = |point: &[f32; 3]| point[0].abs() < 1e-3;
                if before.iter().zip(points).any(|(old, new)| !is_in(old) && is_in(new)) {
                    break;
                }
            }
        }
    }
}
