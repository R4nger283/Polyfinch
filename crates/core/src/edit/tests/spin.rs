//! Pulled around an axis: vases, rings, bends and springs.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::DVec3;

use super::*;
use crate::shapes::ShapeError;

/// Around the upright axis through the origin of the object.
fn spin(angle: f32, steps: u32, rise: f32) -> Command {
    around([0.0, 0.0, 1.0], None, angle, steps, rise)
}

fn around(axis: [f32; 3], pivot: Option<[f32; 3]>, angle: f32, steps: u32, rise: f32) -> Command {
    Command::SpinElements {
        angle,
        steps,
        axis,
        pivot,
        rise,
    }
}

/// A line through these places, given as distance from the Z axis and height. All of it selected.
fn profile(places: &[[f32; 2]], is_closed: bool, transform: Transform) -> Session {
    let points: Vec<_> = places.iter().map(|&[x, z]| [x, 0.0, z]).collect();
    let count = points.len() as u32;
    let mut edges: Vec<_> = (1..count).map(|end| [end - 1, end]).collect();
    if is_closed {
        edges.push([0, count - 1]);
    }
    let line = MeshData::new(points, vec![0], vec![]).unwrap();
    let mut session = edit(line.with_loose_edges(edges).unwrap(), transform);
    run(&mut session, Command::SelectKind { kind: EDGES });
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    session
}

/// A square of 0.4 m, one metre from the Z axis, that looks to the front.
fn square() -> MeshData {
    let points = vec![
        [1.0, 0.0, 0.0],
        [1.4, 0.0, 0.0],
        [1.4, 0.0, 0.4],
        [1.0, 0.0, 0.4],
    ];
    MeshData::new(points, vec![0, 4], vec![0, 1, 2, 3]).unwrap()
}

fn places(face: &[u32], mesh: &MeshData) -> Vec<DVec3> {
    let points = face.iter().map(|&point| mesh.points()[point as usize]);
    points.map(space::exact).collect()
}

/// Every new thing has an area, and no two points lie at the same place.
fn check_clean(mesh: &MeshData) {
    for face in mesh.faces() {
        let normal = space::area_normal(&places(face, mesh));
        assert!(normal.length() > 1e-7, "{face:?} is {}", normal.length());
    }
    let all: Vec<_> = mesh.points().iter().copied().map(space::exact).collect();
    for (number, place) in all.iter().enumerate() {
        let mut others = all[number + 1..].iter();
        assert!(!others.any(|other| other.distance(*place) < 1e-5));
    }
}

fn open_edges(mesh: &MeshData) -> usize {
    let topology = Topology::of(mesh);
    let edges = 0..topology.edge_count() as u32;
    edges
        .filter(|&edge| topology.joined_sides(edge).is_none())
        .count()
}

/// What a body around an axis would hold if it were cut into so many wedges.
fn wedges(area: f64, middle: f64, angle: f64, steps: f64) -> f64 {
    // The middle of each straight piece runs nearer to the axis; exact for a rectangle.
    area * middle * steps * (angle / steps).sin()
}

/// `volume` splits a face from its first corner. For a wall that is not flat the other diagonal gives
/// another number, as much too large as the first one is too small: the surface lies in the middle.
fn volume_of_twisted(mesh: &MeshData) -> f64 {
    let mut starts = vec![0];
    let mut corners = vec![];
    for face in mesh.faces() {
        corners.extend(face[1..].iter().chain(&face[..1]));
        starts.push(corners.len() as u32);
    }
    let other = MeshData::new(mesh.points().to_vec(), starts, corners).unwrap();
    (volume(mesh) + volume(&other)) / 2.0
}

#[test]
fn a_line_becomes_a_vase() {
    let vase = [[0.0, 0.0], [0.5, 0.0], [0.7, 1.0], [0.4, 1.5]];
    let upside_down: Vec<_> = vase.into_iter().rev().collect();
    // It does not matter from which end the line was drawn, nor which way it turns.
    for (line, angle) in [(&vase[..], TAU), (&upside_down[..], TAU), (&vase[..], -TAU)] {
        let mut session = profile(line, false, Transform::default());
        let before = session.document().clone();
        run(&mut session, spin(angle, 32, 0.0));
        let after = mesh(&session);
        assert_eq!(after.point_count(), 3 * 32 + 1);
        assert_eq!(after.face_count(), 3 * 32);
        assert!(after.loose_edges().is_empty());
        check_clean(after);
        // Only the mouth is open.
        assert_eq!(open_edges(after), 32);
        for face in after.faces() {
            let corners = places(face, after);
            let normal = space::area_normal(&corners);
            let middle = corners.iter().sum::<DVec3>() / corners.len() as f64;
            match middle.z < 1e-6 {
                true => assert!(normal.z < 0.0, "the bottom looks down"),
                false => assert!(normal.dot(middle.with_z(0.0)) > 0.0, "walls look out"),
            }
        }
        assert_eq!(selected(&session).len(), Topology::of(after).edge_count());
        // One step.
        session.undo().unwrap().unwrap();
        assert_eq!(*session.document(), before);
    }
}

#[test]
fn a_turn_that_ends_early_stays_open() {
    let mut session = profile(&[[0.5, 0.0], [0.5, 1.0]], false, Transform::default());
    run(&mut session, spin(FRAC_PI_2, 4, 0.0));
    assert_eq!(counts(mesh(&session)), (10, 13, 4));
    // The end is selected and stands a quarter turn farther.
    let Elements::Edges(end) = selected(&session).clone() else {
        panic!("edges expected")
    };
    assert_eq!(end.len(), 1);
    let [x, y, _] = mesh(&session).points()[end[0][0] as usize];
    assert!(x.abs() < 1e-6 && (y - 0.5).abs() < 1e-6);
    // From there it goes on around the same axis.
    session.repeat_last().unwrap();
    check(session.document());
    let bounds = mesh(&session).bounds().unwrap();
    assert!((bounds.min[0] + 0.5).abs() < 1e-6 && bounds.min[1].abs() < 1e-6);
}

#[test]
fn outlines_become_closed_bodies() {
    let ring = [[1.0, 0.0], [1.4, 0.0], [1.4, 0.4], [1.0, 0.4]];
    for angle in [TAU, -TAU] {
        let mut session = profile(&ring, true, Transform::default());
        run(&mut session, spin(angle, 24, 0.0));
        assert!(is_closed(mesh(&session)));
        check_clean(mesh(&session));
        let expected = wedges(0.16, 1.2, std::f64::consts::TAU, 24.0);
        assert_near(volume(mesh(&session)), expected);
    }
    // The side on the axis is not needed any more.
    let half = [[0.0, 0.0], [0.6, 0.3], [0.6, 0.7], [0.0, 1.0]];
    let mut session = profile(&half, true, Transform::default());
    run(&mut session, spin(TAU, 16, 0.0));
    let body = mesh(&session);
    assert!(is_closed(body) && body.loose_edges().is_empty());
    assert_eq!(body.point_count(), 2 * 16 + 2);
    check_clean(body);
    assert!(volume(body) > 0.5);
    // Without a full turn it is where the piece can be closed.
    let mut session = profile(&half, true, Transform::default());
    run(&mut session, spin(PI, 16, 0.0));
    assert_eq!(mesh(&session).loose_edges(), [[0, 3]]);
}

#[test]
fn what_lies_flat_looks_up() {
    for line in [[[0.0, 0.0], [1.0, 0.0]], [[1.0, 0.0], [0.4, 0.0]]] {
        let mut session = profile(&line, false, Transform::default());
        run(&mut session, spin(TAU, 12, 0.0));
        let plate = mesh(&session);
        check_clean(plate);
        for face in plate.faces() {
            assert!(space::area_normal(&places(face, plate)).z > 0.0);
        }
    }
}

#[test]
fn a_face_becomes_a_ring_or_a_bend() {
    let all = std::f64::consts::TAU;
    for (angle, share) in [
        (TAU, 1.0),
        (-TAU, 1.0),
        (FRAC_PI_2, 0.25),
        (-1.0, 1.0 / all),
    ] {
        let mut session = edit(square(), Transform::default());
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        run(&mut session, spin(angle, 20, 0.0));
        let body = mesh(&session);
        assert!(is_closed(body), "{angle}");
        check_clean(body);
        assert_near(volume(body), wedges(0.16, 1.2, all * share, 20.0));
        let (faces, chosen) = match angle.abs() == TAU {
            true => (80, 80),
            false => (82, 1),
        };
        assert_eq!(
            (body.face_count(), selected(&session).len()),
            (faces, chosen)
        );
    }
}

#[test]
fn a_face_with_a_side_on_the_axis_becomes_a_cylinder() {
    let points = square().points().to_vec();
    let points = points.iter().map(|&[x, y, z]| [x - 1.0, y, z]).collect();
    let square = square().with_points(points).unwrap();
    for (angle, share) in [(TAU, 1.0), (FRAC_PI_2, 0.25)] {
        let mut session = edit(square.clone(), Transform::default());
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        run(&mut session, spin(angle, 12, 0.0));
        let body = mesh(&session);
        assert!(is_closed(body), "{angle}");
        check_clean(body);
        let turn = std::f64::consts::TAU * share;
        assert_near(volume(body), wedges(0.16, 0.2, turn, 12.0));
    }
}

#[test]
fn a_face_of_a_body_takes_the_surface_along() {
    // The upper face around its right side: a pipe bend.
    let hinge = |angle| around([0.0, 1.0, 0.0], Some([0.5, 0.0, 1.0]), angle, 10, 0.0);
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, hinge(FRAC_PI_2));
    let bend = mesh(&session);
    assert!(is_closed(bend));
    check_clean(bend);
    assert_near(
        volume(bend),
        1.0 + wedges(1.0, 0.5, std::f64::consts::FRAC_PI_2, 10.0),
    );
    assert_eq!(*selected(&session), Elements::Faces(vec![1]));
    let info = session.document().edit_info().unwrap().unwrap();
    let direction = info.direction.unwrap();
    assert!((direction[0] - 1.0).abs() < 1e-5, "{direction:?}");

    // The other way it digs into the body, and all faces still agree.
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, hinge(-0.5));
    assert!(is_closed(mesh(&session)));
    assert!(volume(mesh(&session)) < 0.9);

    // All around, the body stays as it was, with a ring at its side.
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    let far = around([0.0, 1.0, 0.0], Some([3.0, 0.0, 1.0]), TAU, 16, 0.0);
    run(&mut session, far);
    let both = mesh(&session);
    assert_eq!(both.face_count(), 6 + 4 * 16);
    let ring = wedges(1.0, 3.0, std::f64::consts::TAU, 16.0);
    assert!((volume(both) - 1.0 - ring).abs() < 1e-4);
}

#[test]
fn several_faces_turn_as_one() {
    let mut session = edit(plane_grid(1.0, 3).unwrap(), Transform::default());
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    let beside = |angle| around([0.0, 1.0, 0.0], Some([2.0, 0.0, 0.0]), angle, 6, 0.0);
    run(&mut session, beside(TAU));
    let ring = mesh(&session);
    // Nothing of the sheet is left inside.
    assert_eq!(ring.face_count(), 12 * 6);
    assert_eq!(ring.point_count(), 12 * 6);
    assert!(is_closed(ring) && volume(ring) > 0.0);
    session.undo().unwrap().unwrap();
    run(&mut session, beside(1.0));
    let piece = mesh(&session);
    assert_eq!(piece.face_count(), 9 + 9 + 12 * 6);
    assert!(is_closed(piece) && volume(piece) > 0.0);
}

#[test]
fn with_a_rise_it_becomes_a_spring() {
    // Three turns, each 0.6 m higher.
    let mut session = edit(square(), Transform::default());
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, spin(3.0 * TAU, 60, 0.6));
    let spring = mesh(&session);
    assert!(is_closed(spring));
    check_clean(spring);
    assert_eq!(spring.face_count(), 4 * 60 + 2);
    assert_near(f64::from(spring.bounds().unwrap().max[2]), 3.0 * 0.6 + 0.4);
    let expected = wedges(0.16, 1.2, 3.0 * std::f64::consts::TAU, 60.0);
    assert_near(volume_of_twisted(spring), expected);

    // Upwards means upwards, whichever way it turns, and a negative rise goes down.
    for (angle, rise, end) in [(-TAU, 0.6, 0.6), (PI, -1.0, -0.5)] {
        let mut session = profile(&[[1.0, 0.0], [1.5, 0.0]], false, Transform::default());
        run(&mut session, spin(angle, 16, rise));
        let info = session.document().edit_info().unwrap().unwrap();
        assert!((info.middle.unwrap()[2] - end).abs() < 1e-6);
        check_clean(mesh(&session));
    }

    // On the axis itself the steps lie above each other.
    let mut session = profile(&[[0.0, 0.0], [1.0, 0.0]], false, Transform::default());
    run(&mut session, spin(2.0 * TAU, 40, 1.0));
    check_clean(mesh(&session));
    assert_eq!(mesh(&session).face_count(), 40);

    // A flat face twists while it rises: a column that stays closed.
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, spin(FRAC_PI_2, 12, 4.0));
    assert!(is_closed(mesh(&session)));
    assert_near(f64::from(mesh(&session).bounds().unwrap().max[2]), 2.0);
    assert!(volume(mesh(&session)) > 1.9);
}

#[test]
fn points_become_circles_and_coils() {
    let points = vec![[1.0, 0.0, 0.0], [0.0, 0.0, 2.0]];
    let two = MeshData::new(points, vec![0], vec![]).unwrap();
    let mut session = edit(two.clone(), Transform::default());
    run(&mut session, Command::SelectKind { kind: POINTS });
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, spin(TAU, 12, 0.0));
    // The one on the axis has nowhere to go and stays alone.
    assert_eq!(counts(mesh(&session)), (13, 12, 0));
    assert_eq!(selected(&session).len(), 12);
    session.undo().unwrap().unwrap();
    run(&mut session, spin(2.0 * TAU, 24, 0.5));
    assert_eq!(counts(mesh(&session)), (2 + 48, 48, 0));
    assert_eq!(selected(&session).len(), 2);

    let mut session = edit(two, Transform::default());
    run(&mut session, Command::SelectKind { kind: POINTS });
    select(&mut session, Elements::Points(vec![1]));
    let error = fails(&mut session, spin(TAU, 12, 0.0));
    assert_eq!(error, CoreError::CannotSpin);
}

#[test]
fn it_is_round_in_the_world_also_for_a_stretched_object() {
    // The axis of the object itself, which does not stand upright.
    let space = Space::of(crooked());
    let axis = space.shift_out(DVec3::Z);
    let line = [[0.0, 0.0], [0.5, 0.0], [0.6, 1.0]];
    let mut session = profile(&line, false, crooked());
    let command = around(axis.as_vec3().into(), None, TAU, 16, 0.0);
    run(&mut session, command);
    let vase = mesh(&session);
    assert_eq!(vase.point_count(), 2 * 16 + 1);
    let away = |number: usize| {
        let place = space.to_world(vase.points()[number]) - space.to_world([0.0; 3]);
        place.reject_from(axis).length()
    };
    let near = |radius: f64| {
        let points = 0..vase.point_count();
        points
            .filter(|&it| (away(it) - radius).abs() < 1e-5)
            .count()
    };
    // Stretched to twice the width.
    assert_eq!((near(1.0), near(1.2), near(0.0)), (16, 16, 1));

    // Around the upright axis nothing lies on it but the origin.
    let mut session = edit(square(), crooked());
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, spin(TAU, 16, 0.0));
    assert!(is_closed(mesh(&session)));
    assert!(volume(mesh(&session)) > 0.0);
}

#[test]
fn new_faces_agree_with_those_beside_them() {
    // The right side of an upright sheet, pulled on around an axis behind it.
    let points = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
    ];
    for corners in [vec![0, 1, 2, 3], vec![3, 2, 1, 0]] {
        let sheet = MeshData::new(points.clone(), vec![0, 4], corners).unwrap();
        let sheet = sheet.with_smooth(vec![true]).unwrap();
        let mut session = edit(sheet, Transform::default());
        run(&mut session, Command::SelectKind { kind: EDGES });
        select(&mut session, Elements::Edges(vec![[1, 2]]));
        let bend = around([0.0, 0.0, 1.0], Some([1.0, 1.0, 0.0]), FRAC_PI_2, 6, 0.0);
        run(&mut session, bend);
        let bent = mesh(&session);
        let topology = Topology::of(bent);
        let edges = 0..topology.edge_count() as u32;
        let inner = edges.filter(|&edge| topology.sides(edge).len() == 2);
        let inner: Vec<_> = inner.collect();
        assert_eq!(inner.len(), 6);
        assert!(inner.iter().all(|&it| topology.joined_sides(it).is_some()));
        assert!((0..7).all(|face| bent.is_smooth(face)));
    }
}

#[test]
fn what_makes_no_sense_is_refused() {
    let line = [[0.5, 0.0], [0.6, 1.0]];
    let mut session = profile(&line, false, Transform::default());
    let steps = |steps, min| {
        CoreError::Shape(ShapeError::SegmentsOutOfRange {
            segments: steps,
            min,
            max: 1000,
        })
    };
    let up = [0.0, 0.0, 1.0];
    let far = Some([f32::NAN, 0.0, 0.0]);
    for (command, expected) in [
        (spin(0.0, 32, 0.0), CoreError::NothingChanges),
        (spin(f32::NAN, 32, 0.0), CoreError::ObjectOutOfRange),
        (spin(TAU, 32, f32::INFINITY), CoreError::ObjectOutOfRange),
        (around(up, far, TAU, 32, 0.0), CoreError::ObjectOutOfRange),
        (around([0.0; 3], None, TAU, 32, 0.0), CoreError::NoDirection),
        (
            spin(1.01 * TAU, 32, 0.0),
            CoreError::TurnOutOfRange { max: 100 },
        ),
        (
            spin(101.0 * TAU, 1000, 1.0),
            CoreError::TurnOutOfRange { max: 100 },
        ),
        (spin(TAU, 2, 0.0), steps(2, 3)),
        (spin(1.0, 0, 0.0), steps(0, 1)),
        (spin(TAU, 1001, 0.0), steps(1001, 3)),
        (spin(10.0 * TAU, 20, 1.0), steps(20, 23)),
        (spin(TAU, 32, 2e6), CoreError::ObjectOutOfRange),
    ] {
        assert_eq!(
            fails(&mut session, command.clone()),
            expected,
            "{command:?}"
        );
    }
    // Three steps are enough for a full turn, one for a quarter.
    run(&mut session, spin(TAU, 3, 0.0));
    session.undo().unwrap().unwrap();
    run(&mut session, spin(FRAC_PI_2, 1, 0.0));

    // What lies across the axis would only turn within itself, and so would its rim.
    let body = cylinder();
    let cap = body.faces().position(|face| face.len() > 4).unwrap() as u32;
    let mut session = edit(body, Transform::default());
    select(&mut session, Elements::Faces(vec![cap]));
    assert_eq!(
        fails(&mut session, spin(TAU, 12, 0.0)),
        CoreError::CannotSpin
    );
    run(&mut session, Command::SelectKind { kind: EDGES });
    let Elements::Edges(mut rim) = selected(&session).clone() else {
        panic!("edges expected")
    };
    rim.pop();
    select(&mut session, Elements::Edges(rim));
    assert_eq!(
        fails(&mut session, spin(1.0, 12, 0.0)),
        CoreError::CannotSpin
    );
    // A whole body has no side to start from, and a line on the axis no way to go.
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    assert_eq!(
        fails(&mut session, spin(1.0, 12, 0.0)),
        CoreError::CannotSpin
    );
    let across = [[-0.2, 0.0], [0.5, 1.0]];
    for line in [[[0.0, 0.0], [0.0, 1.0]], across] {
        let mut session = profile(&line, false, Transform::default());
        assert_eq!(
            fails(&mut session, spin(TAU, 12, 0.0)),
            CoreError::CannotSpin
        );
    }
    // With a rise such a line becomes a spiral ramp.
    let mut session = profile(&across, false, Transform::default());
    run(&mut session, spin(TAU, 12, 3.0));
    // The upper face beside the axis would stay in its own plane.
    let hinge = around([0.0, 0.0, 1.0], Some([2.0, 0.3, 0.0]), 1.0, 4, 0.0);
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    assert_eq!(fails(&mut session, hinge), CoreError::CannotSpin);

    let mut session = edit_cube();
    assert_eq!(
        fails(&mut session, spin(TAU, 12, 0.0)),
        CoreError::NoElements
    );
    run(&mut session, Command::SetMirror { on: true });
    select(&mut session, Elements::Faces(vec![1]));
    let hinge = around([0.0, 1.0, 0.0], Some([0.5, 0.0, 1.0]), 1.0, 4, 0.0);
    assert_eq!(fails(&mut session, hinge), CoreError::NotWithMirror);
}

/// A circle of 1 m around a place on the axis, from its top all the way around.
fn circle() -> Vec<[f32; 2]> {
    let angles = (0..16).map(|corner| corner as f32 * TAU / 16.0);
    angles
        .map(|angle| [angle.sin() / 2.0, 1.0 + angle.cos() / 2.0])
        .collect()
}

#[test]
fn half_a_turn_of_a_line_on_both_sides_looks_out_everywhere() {
    let roof = vec![[-0.5, 0.6], [0.0, 1.5], [0.5, 0.6]];
    for (line, is_ring) in [(circle(), true), (roof, false)] {
        for angle in [PI, -PI] {
            let mut session = profile(&line, is_ring, Transform::default());
            run(&mut session, spin(angle, 16, 0.0));
            let body = mesh(&session);
            assert_eq!(body.face_count(), (line.len() - usize::from(!is_ring)) * 16);
            for face in body.faces() {
                let corners = places(face, body);
                let middle = corners.iter().sum::<DVec3>() / corners.len() as f64;
                let out = space::area_normal(&corners).dot(middle - DVec3::Z);
                assert!(out > 0.0, "{face:?} looks inwards");
            }
        }
    }
    // With a rise both sides are one surface, joined along the axis.
    let mut session = profile(
        &[[-0.5, 0.0], [0.0, 0.1], [0.5, 0.0]],
        false,
        Transform::default(),
    );
    run(&mut session, spin(PI, 8, 2.0));
    let topology = Topology::of(mesh(&session));
    let edges = 0..topology.edge_count() as u32;
    let inner = edges.filter(|&edge| topology.sides(edge).len() == 2);
    let inner: Vec<_> = inner.collect();
    assert_eq!(inner.len(), 2 * 7 + 8);
    assert!(inner.iter().all(|&it| topology.joined_sides(it).is_some()));
}

#[test]
fn an_edge_on_the_axis_does_not_part_two_walls() {
    // A line across the axis, and one along it that makes no wall. Whichever was drawn first.
    let [left, middle, right, top] = [
        [-0.5, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        [0.5, 0.0, 0.0],
        [0.0, 0.0, 1.0],
    ];
    for (points, edges) in [
        ([left, middle, right, top], [[0, 1], [1, 2], [1, 3]]),
        ([middle, left, right, top], [[0, 1], [0, 2], [0, 3]]),
        ([left, right, middle, top], [[0, 2], [1, 2], [2, 3]]),
    ] {
        for (angle, rise) in [(PI, 2.0), (-PI, 2.0), (PI, -2.0)] {
            let line = MeshData::new(points.to_vec(), vec![0], vec![]).unwrap();
            let line = line.with_loose_edges(edges.to_vec()).unwrap();
            let mut session = edit(line, Transform::default());
            run(&mut session, Command::SelectKind { kind: EDGES });
            run(&mut session, Command::SelectBy { by: SelectBy::All });
            run(&mut session, spin(angle, 8, rise));
            let topology = Topology::of(mesh(&session));
            let edges = 0..topology.edge_count() as u32;
            let inner = edges.filter(|&edge| topology.sides(edge).len() == 2);
            let inner: Vec<_> = inner.collect();
            assert_eq!(inner.len(), 2 * 7 + 8);
            assert!(inner.iter().all(|&it| topology.joined_sides(it).is_some()));
        }
    }
}

#[test]
fn a_full_turn_never_lies_on_itself() {
    let roof = vec![[-0.5, 0.0], [0.0, 0.5], [0.5, 0.0]];
    let uneven = vec![[-0.5, 0.0], [0.0, 0.5], [0.3, 0.1]];
    for (line, is_ring) in [(circle(), true), (roof, false), (uneven, false)] {
        for transform in [Transform::default(), Transform::at([3.0, -7.0, 2.0])] {
            let mut session = profile(&line, is_ring, transform);
            let error = fails(&mut session, spin(TAU, 16, 0.0));
            assert_eq!(error, CoreError::AcrossAxis);
        }
    }
    // Also if both sides are lines of their own.
    let points = [-0.5, -0.4, 0.4, 0.5].map(|x: f32| [x, 0.0, x.abs()]);
    let two = MeshData::new(points.to_vec(), vec![0], vec![]).unwrap();
    let two = two.with_loose_edges(vec![[0, 1], [2, 3]]).unwrap();
    let mut session = edit(two, Transform::default());
    run(&mut session, Command::SelectKind { kind: EDGES });
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    let error = fails(&mut session, spin(TAU, 16, 0.0));
    assert_eq!(error, CoreError::AcrossAxis);

    // A line that only comes to the axis and goes back on the same side is no problem.
    let wedge = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]];
    let mut session = profile(&wedge, true, Transform::default());
    run(&mut session, spin(TAU, 16, 0.0));
    assert!(is_closed(mesh(&session)));
    check_clean(mesh(&session));
    assert!(volume(mesh(&session)) > 1.9);
}

#[test]
fn steps_too_small_to_see_change_nothing() {
    for pivot in [[0.5, 0.0, 1.0], [40.0, 0.0, 1.0]] {
        for degrees in [
            1e-10, 1e-7, 1e-6, 1e-5, 1e-4, 1e-3, 1e-2, 0.1, 1.0, 90.0_f32,
        ] {
            for steps in [1, 8, 1000] {
                let angle = degrees.to_radians();
                let mut session = edit_cube();
                select(&mut session, Elements::Faces(vec![1]));
                let hinge = around([0.0, 1.0, 0.0], Some(pivot), angle, steps, 0.0);
                let way = f64::from(angle) * f64::from(pivot[0] + 0.5) / f64::from(steps);
                match session.execute(hinge) {
                    Ok(_) => assert!(way > 3e-7, "{degrees} in {steps} is too small"),
                    Err(error) => {
                        assert_eq!(error, CoreError::NothingChanges);
                        assert!(way < 6e-7, "{degrees} in {steps} is enough");
                    }
                }
                let mesh = mesh(&session);
                let areas = mesh.faces().map(|face| {
                    let normal = space::area_normal(&places(face, mesh));
                    normal.length()
                });
                let smallest = areas.fold(f64::INFINITY, f64::min);
                assert!(smallest > 1e-8, "{degrees} in {steps}: {smallest}");
            }
        }
    }
}

#[test]
fn a_hundred_turns_are_possible() {
    // As a number of 32 bits this is a little more than 100 turns.
    let angle = 36_000.0_f32.to_radians();
    for (angle, rise) in [(angle, 1.5), (-angle, 1.5), (angle, -1.5)] {
        let mut session = edit(square(), Transform::default());
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        run(&mut session, spin(angle, 1000, rise));
        let spring = mesh(&session);
        assert!(is_closed(spring));
        let bounds = spring.bounds().unwrap();
        let height = f64::from(bounds.max[2] - bounds.min[2]);
        assert!((height - 150.4).abs() < 1e-3, "{height}");
        let more = spin(angle * 1.0001, 1000, rise);
        session.undo().unwrap().unwrap();
        let error = fails(&mut session, more);
        assert_eq!(error, CoreError::TurnOutOfRange { max: 100 });
    }
}

#[test]
fn a_result_that_nobody_could_use_is_refused() {
    let mut session = edit(plane_grid(1.0, 90).unwrap(), Transform::default());
    run(&mut session, Command::SelectKind { kind: EDGES });
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    // Only the rim counts for faces.
    let beside = |steps| around([0.0, 1.0, 0.0], Some([2.0, 0.0, 0.0]), 1.0, steps, 0.0);
    run(&mut session, beside(4));
    session.undo().unwrap().unwrap();
    let Elements::Edges(edges) = selected(&session).clone() else {
        panic!("edges expected")
    };
    // Without the edges at one corner none of the faces there is whole.
    let points = mesh(&session).points().to_vec();
    let edges: Vec<_> = edges
        .into_iter()
        .filter(|ends| (points[ends[0] as usize][0] - points[ends[1] as usize][0]).abs() < 1e-6)
        .collect();
    let mut long = beside(1000);
    if let Command::SpinElements { axis, .. } = &mut long {
        *axis = [1.0, 1.0, 0.0];
    }
    select(&mut session, Elements::Edges(edges));
    assert_eq!(fails(&mut session, long), CoreError::TooManyFaces);
}

#[test]
fn the_same_turn_on_another_object_goes_around_its_own_middle() {
    let mut document = Document::default();
    let [first, second] = [[0.0; 3], [5.0, 1.0, 0.0]].map(|place| {
        let transform = Transform::at(place);
        document.add_mesh_object("object.unnamed", square(), transform)
    });
    let mut session = Session::new(document);
    let kind = FACES;
    let start = |session: &mut Session, object| {
        run(session, Command::StartEditing { object, kind });
        run(session, Command::SelectBy { by: SelectBy::All });
    };
    start(&mut session, first);
    let up = [0.0, 0.0, 1.0];
    run(&mut session, around(up, Some([0.0; 3]), TAU, 8, 0.0));
    let ring = mesh(&session).clone();
    start(&mut session, second);
    session.repeat_last().unwrap();
    let again = mesh(&session);
    assert_eq!(again.face_count(), ring.face_count());
    for (a, b) in ring.points().iter().zip(again.points()) {
        assert!(space::exact(*a).distance(space::exact(*b)) < 1e-6);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(400), failure_persistence: None, ..Default::default() })]

    /// Any line beside the axis, in any object, becomes one clean surface.
    #[test]
    fn a_full_turn_closes_without_a_seam(
        heights in prop::collection::vec((0.05_f32..2.0, 0.1_f32..1.0), 2..7),
        begins_on_axis in any::<bool>(),
        steps in 3..40_u32,
        backwards in any::<bool>(),
        is_crooked in any::<bool>(),
    ) {
        let mut line = vec![];
        let mut height = 0.0;
        for (radius, up) in heights {
            line.push([radius, height]);
            height += up;
        }
        if begins_on_axis {
            line.insert(0, [0.0, -0.1]);
        }
        let transform = if is_crooked { crooked() } else { Transform::default() };
        let axis = Space::of(transform).shift_out(DVec3::Z).as_vec3();
        // Only around its own axis a stretched line stays beside it.
        let mut session = profile(&line, false, transform);
        let angle = if backwards { -TAU } else { TAU };
        run(&mut session, around(axis.into(), None, angle, steps, 0.0));
        let vase = mesh(&session);
        check_clean(vase);
        let rings = line.len() - usize::from(begins_on_axis);
        prop_assert_eq!(vase.point_count(), rings * steps as usize + usize::from(begins_on_axis));
        prop_assert_eq!(vase.face_count(), (line.len() - 1) * steps as usize);
        let rims = 2 - usize::from(begins_on_axis);
        prop_assert_eq!(open_edges(vase), rims * steps as usize);
        prop_assert!(selected(&session).len() == Topology::of(vase).edge_count());
    }

    /// A sheet whose middle lies on the axis sweeps as much forwards as backwards.
    #[test]
    fn a_sheet_around_the_axis_is_refused_however_it_is_turned(
        degrees in prop::array::uniform3(-180.0_f32..180.0),
        position in prop::array::uniform3(-9.0_f32..9.0),
        scale in prop::array::uniform3(0.05_f32..5.0),
        segments in 1..4_u32,
        is_full in any::<bool>(),
    ) {
        let transform = Transform { scale, ..Transform::at(position) };
        let transform = transform.with_degrees(degrees).unwrap();
        let mut session = edit(plane_grid(1.0, segments).unwrap(), transform);
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        let angle = if is_full { TAU } else { 1.0 };
        let error = fails(&mut session, spin(angle, 32, 0.0));
        prop_assert_eq!(error, CoreError::CannotSpin);
    }

    /// Any part of any mesh around any axis: whole, and closed bodies stay closed.
    #[test]
    fn closed_bodies_stay_closed(
        faces in prop::collection::vec(0..14_u32, 1..5),
        is_round in any::<bool>(),
        axis in prop::array::uniform3(-1.0_f32..1.0),
        pivot in prop::array::uniform3(-2.0_f32..2.0),
        angle in -3.0_f32..3.0,
        steps in 2..6_u32,
        rise in prop_oneof![Just(0.0_f32), -1.0_f32..1.0],
    ) {
        let body = if is_round { cylinder() } else { cube(1.0).unwrap() };
        let count = body.face_count() as u32;
        let mut session = edit(body, crooked());
        select(&mut session, Elements::Faces(faces.iter().map(|face| face % count).collect()));
        if session.execute(around(axis, Some(pivot), angle, steps, rise)).is_ok() {
            check(session.document());
            let mesh = mesh(&session);
            let topology = Topology::of(mesh);
            // Two selected faces that only share a point or two corners may leave more than two
            // faces at an edge, but never one alone.
            for edge in 0..topology.edge_count() as u32 {
                prop_assert_eq!(topology.sides(edge).len() % 2, 0);
            }
        }
    }
}
