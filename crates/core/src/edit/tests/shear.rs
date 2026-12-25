//! Leaning over.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use glam::DVec3;

use super::*;

fn shear(along: Axis, up: Axis, angle: f32, pivot: [f32; 3]) -> Command {
    Command::ShearElements {
        along,
        up,
        angle,
        pivot,
        soft: None,
    }
}

/// Every point in the world.
fn world(session: &Session) -> Vec<DVec3> {
    let document = session.document();
    let object = document.object(document.editing().unwrap().object).unwrap();
    let space = Space::of(object.transform);
    let points = mesh(session).points().iter();
    points.map(|&point| space.to_world(point)).collect()
}

fn whole(mesh: MeshData, transform: Transform) -> Session {
    let mut session = edit(mesh, transform);
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    session
}

#[test]
fn a_cube_leans_over_but_keeps_its_foot() {
    let mut session = whole(cube(1.0).unwrap(), Transform::default());
    let before = session.document().clone();
    run(&mut session, shear(Axis::X, Axis::Z, FRAC_PI_4, [0.0; 3]));
    let start = cube(1.0).unwrap();
    for (old, new) in start.points().iter().zip(mesh(&session).points()) {
        // One metre high: one metre to the right.
        assert!((new[0] - old[0] - old[2]).abs() < 1e-6);
        assert_eq!(new[1..], old[1..]);
    }
    assert_near(volume(mesh(&session)), 1.0);
    assert_eq!(selected(&session).len(), 6);
    session.undo().unwrap().unwrap();
    assert_eq!(*session.document(), before);

    // Around the middle both ends move, in opposite directions.
    run(
        &mut session,
        shear(Axis::Y, Axis::Z, -FRAC_PI_4, [7.0, 7.0, 0.5]),
    );
    let bounds = mesh(&session).bounds().unwrap();
    assert_near(f64::from(bounds.max[1]), 1.0);
    assert_near(f64::from(bounds.min[1]), -1.0);
}

#[test]
fn directions_are_those_of_the_world() {
    for (along, up) in [(Axis::X, Axis::Z), (Axis::Z, Axis::Y), (Axis::Y, Axis::X)] {
        let mut session = whole(cylinder(), crooked());
        let before = world(&session);
        let pivot = [3.0, -2.0, 1.0];
        run(&mut session, shear(along, up, 0.5, pivot));
        for (old, new) in before.iter().zip(world(&session)) {
            let height = old[up as usize] - f64::from(pivot[up as usize]);
            let expected = DVec3::AXES[along as usize] * height * f64::from(0.5_f32).tan();
            assert!((new - old).distance(expected) < 1e-5);
        }
    }
}

#[test]
fn only_what_is_selected_moves_or_its_surroundings_softly() {
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, shear(Axis::X, Axis::Z, FRAC_PI_4, [0.0; 3]));
    let bounds = mesh(&session).bounds().unwrap();
    assert_eq!((bounds.min[0], bounds.max[0]), (-0.5, 1.5));

    let wall = plane_grid(1.0, 10).unwrap();
    let up = |point: &[f32; 3]| [point[0], 0.0, point[1] + 0.5];
    let points = wall.points().iter().map(up).collect();
    let wall = wall.with_points(points).unwrap();
    let is_top = |&(_, point): &(u32, &[f32; 3])| point[2] > 0.99;
    let top = (0..).zip(wall.points()).filter(is_top);
    let top: Vec<_> = top.map(|(number, _)| number).collect();
    let before = wall.points().to_vec();
    let mut session = edit(wall, Transform::default());
    select(&mut session, Elements::Points(top));
    let soft = Some(Soft {
        radius: 0.5,
        falloff: Falloff::Linear,
        connected: false,
    });
    let mut command = shear(Axis::X, Axis::Z, FRAC_PI_4, [0.0; 3]);
    if let Command::ShearElements { soft: it, .. } = &mut command {
        *it = soft;
    }
    run(&mut session, command);
    for (old, new) in before.iter().zip(mesh(&session).points()) {
        let share = (1.0 - (1.0 - old[2]) / 0.5).max(0.0);
        assert!((new[0] - old[0] - old[2] * share).abs() < 1e-5);
    }
}

#[test]
fn with_a_mirror_both_sides_lean_apart() {
    let mut session = edit_cube();
    run(&mut session, Command::SetMirror { on: true });
    select(&mut session, Elements::Faces(vec![1]));
    // The upper face lies on both sides: its two halves go apart.
    run(&mut session, shear(Axis::X, Axis::Z, 0.2, [0.0; 3]));
    let bounds = mesh(&session).bounds().unwrap();
    assert_near(f64::from(bounds.max[0]), 0.5 + 0.2_f64.tan());
    assert_near(f64::from(bounds.min[0]), -0.5 - 0.2_f64.tan());
}

#[test]
fn what_cannot_lean_is_refused() {
    let mut session = edit_cube();
    let good = shear(Axis::X, Axis::Z, 0.3, [0.0; 3]);
    assert_eq!(fails(&mut session, good), CoreError::NoElements);
    // A flat face at the height of the pivot stays where it is.
    select(&mut session, Elements::Faces(vec![1]));
    for (command, expected) in [
        (
            shear(Axis::X, Axis::Z, 0.3, [0.0, 0.0, 1.0]),
            CoreError::NothingChanges,
        ),
        (
            shear(Axis::X, Axis::Z, 0.0, [0.0; 3]),
            CoreError::NothingChanges,
        ),
        (shear(Axis::Z, Axis::Z, 0.3, [0.0; 3]), CoreError::SameAxis),
        (
            shear(Axis::X, Axis::Z, FRAC_PI_2, [0.0; 3]),
            CoreError::LeanOutOfRange { max: 89 },
        ),
        (
            shear(Axis::X, Axis::Z, f32::NAN, [0.0; 3]),
            CoreError::LeanOutOfRange { max: 89 },
        ),
        (
            shear(Axis::X, Axis::Z, 0.3, [0.0, f32::NAN, 0.0]),
            CoreError::ObjectOutOfRange,
        ),
        (
            shear(Axis::X, Axis::Z, 1.5, [0.0, 0.0, 1e6]),
            CoreError::ObjectOutOfRange,
        ),
    ] {
        assert_eq!(
            fails(&mut session, command.clone()),
            expected,
            "{command:?}"
        );
    }
}
