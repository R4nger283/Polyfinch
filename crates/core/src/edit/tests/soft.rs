//! Soft selection.

use super::*;

/// A sheet of 10 x 10 squares, 1 m wide, with its middle point selected.
fn sheet() -> (Session, u32) {
    let mesh = plane_grid(1.0, 10).unwrap();
    let is_middle = |point: &[f32; 3]| point[0].abs() < 1e-4 && point[1].abs() < 1e-4;
    let middle = mesh.points().iter().position(is_middle).unwrap() as u32;
    let mut session = edit(mesh, Transform::default());
    select(&mut session, Elements::Points(vec![middle]));
    (session, middle)
}

fn pull_up(soft: Soft) -> Command {
    Command::MoveElements {
        offset: [0.0, 0.0, 0.4],
        soft: Some(soft),
    }
}

fn soft(radius: f32) -> Soft {
    Soft {
        radius,
        falloff: Falloff::Linear,
        connected: false,
    }
}

#[test]
fn a_hill_rises_around_the_selection() {
    let (mut session, middle) = sheet();
    run(&mut session, pull_up(soft(0.3)));
    for &[x, y, z] in mesh(&session).points() {
        let near = (1.0 - x.hypot(y) / 0.3).max(0.0);
        assert!((z - 0.4 * near).abs() < 1e-5, "{x} {y} {z}");
    }
    assert_eq!(*selected(&session), Elements::Points(vec![middle]));
    session.undo().unwrap().unwrap();
    assert!(mesh(&session).points().iter().all(|point| point[2] == 0.0));
}

#[test]
fn turning_and_stretching_fade_out_too() {
    let (mut session, _) = sheet();
    run(
        &mut session,
        Command::RotateElements {
            axis: [0.0, 0.0, 1.0],
            angle: std::f32::consts::PI,
            pivot: [0.0; 3],
            soft: Some(soft(0.4)),
        },
    );
    // Half as far as the radius: half of the angle.
    let has = |session: &Session, [x, y]: [f32; 2]| {
        let mut points = mesh(session).points().iter();
        points.any(|point| (point[0] - x).abs() < 1e-5 && (point[1] - y).abs() < 1e-5)
    };
    assert!(has(&session, [0.0, 0.2]) && has(&session, [-0.2, 0.0]));

    let (mut session, _) = sheet();
    let factor = [3.0, 1.0, 1.0];
    let resize = |soft| Command::ResizeElements {
        factor,
        pivot: [0.0; 3],
        soft,
    };
    run(&mut session, resize(Some(soft(0.4))));
    // At a distance of 0.1 three quarters of the way from 1 to 3.
    assert!(has(&session, [0.25, 0.0]) && has(&session, [0.5, 0.0]));
}

#[test]
fn what_does_not_hang_together_can_stay() {
    // Two sheets, one above the other.
    let low = plane_grid(1.0, 4).unwrap();
    let count = low.point_count();
    let high = low.points().iter().map(|&[x, y, _]| [x, y, 0.1]);
    let high = low.with_points(high.collect()).unwrap();
    let both = together(&[low, high]);
    for connected in [false, true] {
        let mut session = edit(both.clone(), Transform::default());
        select(&mut session, Elements::Points(vec![0]));
        let soft = Soft {
            connected,
            ..soft(0.5)
        };
        run(&mut session, pull_up(soft));
        let points = mesh(&session).points();
        assert_eq!(points[count][2] > 0.11, !connected);
        assert!(points[1][2] > 0.1);
    }
}

#[test]
fn what_only_touches_does_not_hang_together() {
    // As joined boxes are: four pairs of points at one place, and the lower box has its top there.
    let low = cube(1.0).unwrap();
    let high = low.points().iter().map(|&[x, y, z]| [x, y, z + 1.0]);
    let high = low.with_points(high.collect()).unwrap();
    let both = together(&[low, high]);
    let points = both.points();
    let is_top = |face: &[u32]| face.iter().all(|&it| points[it as usize][2] == 1.0);
    // The first of the two faces that lie there.
    let top = both.faces().position(is_top).unwrap() as u32;
    for connected in [false, true] {
        let mut session = edit(both.clone(), Transform::default());
        select(&mut session, Elements::Faces(vec![top]));
        let soft = Soft {
            connected,
            ..soft(0.5)
        };
        run(&mut session, pull_up(soft));
        let moved = |range: std::ops::Range<usize>| {
            let mut range = range;
            range.any(|point| mesh(&session).points()[point] != both.points()[point])
        };
        assert!(moved(0..8));
        assert_eq!(moved(8..16), !connected);
    }
}

#[test]
fn distances_are_real_ones_and_a_wrong_radius_is_refused() {
    // Twice as wide as it was made.
    let stretched = Transform {
        scale: [2.0, 1.0, 1.0],
        ..Transform::default()
    };
    let mut session = edit(plane_grid(1.0, 10).unwrap(), stretched);
    let points = mesh(&session).points();
    let at = |x: f32| {
        let mut points = points.iter();
        points
            .position(|point| (point[0] - x).abs() < 1e-4 && point[1].abs() < 1e-4)
            .unwrap()
    };
    let [middle, beside] = [at(0.0), at(0.1)];
    select(&mut session, Elements::Points(vec![middle as u32]));
    run(&mut session, pull_up(soft(0.4)));
    assert_near(f64::from(mesh(&session).points()[beside][2]), 0.2);
    for radius in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        fails(&mut session, pull_up(soft(radius)));
    }
}
