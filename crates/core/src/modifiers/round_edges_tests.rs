//! The effect that takes the sharpness off edges. How the strips and patches lie is tested with
//! the tool, in `edit/tests/bevel.rs`.

use super::*;

const SLIGHTLY: f32 = std::f32::consts::FRAC_PI_6;

fn round(width: f32, segments: u32) -> Modifier {
    Modifier::RoundEdges {
        width,
        segments,
        angle: SLIGHTLY,
    }
}

#[test]
fn a_cube_gets_round_edges() {
    let cube = cube(1.0).unwrap();
    let flat = made(round(0.1, 1), &cube);
    assert_eq!(flat.face_count(), 6 + 12 + 8);
    assert!(is_closed(&flat));
    let (edges, corners) = (12.0 * 0.8 * 0.005, 8.0 * 0.001 * 5.0 / 6.0);
    assert!((volume(&flat) - (1.0 - edges - corners)).abs() < 1e-6);
    // A slant is meant to be seen as one.
    assert!(!flat.has_smooth_faces());

    let soft = made(round(0.1, 4), &cube);
    assert!(is_closed(&soft));
    assert_eq!(soft.bounds(), cube.bounds());
    let smooth = (0..soft.face_count()).filter(|&it| soft.is_smooth(it));
    // All but what is left of the six sides.
    assert_eq!(smooth.count(), soft.face_count() - 6);
}

#[test]
fn only_edges_that_bend_enough_are_rounded() {
    // Between the sides of a drum there are 15 degrees, at both ends 90.
    let drum = Shape::Cylinder {
        radius: 1.0,
        height: 1.0,
        segments: 24,
    };
    let drum = drum.mesh().unwrap();
    let new = made(round(0.05, 1), &drum);
    assert_eq!(new.face_count(), 26 + 48);
    assert!(is_closed(&new));

    let ball = Shape::Sphere {
        radius: 1.0,
        segments: 32,
        rings: 16,
    };
    let ball = ball.mesh().unwrap();
    let one = [1.0; 3];
    let refused = Err(ModifierProblem::NothingToRound);
    assert_eq!(round(0.05, 1).run_checked(&ball, one), refused);
    let flat = plane_grid(1.0, 3).unwrap();
    assert_eq!(round(0.05, 1).run_checked(&flat, one), refused);
}

#[test]
fn stretching_the_object_does_not_change_the_width() {
    let (mut session, ids) = scene(1);
    add(&mut session, &ids, round(0.1, 1));
    let resize = Command::SetSize {
        object: ids[0],
        size: [4.0, 1.0, 0.5],
    };
    session.execute(resize).unwrap();
    let mesh = session.document().mesh_of(ids[0]).unwrap();
    let scale = session.document().object(ids[0]).unwrap().transform.scale;
    for axis in 0..3 {
        let half = [2.0, 0.5, 0.25][axis];
        let middle = [0.0, 0.0, 0.25][axis];
        // Every point lies on a side, or as far from it as the strips are wide.
        for point in mesh.points() {
            let away = (point[axis] * scale[axis] - middle).abs();
            let from_side = half - away;
            assert!(
                from_side.abs() < 1e-5 || (from_side - 0.1).abs() < 1e-5,
                "{axis}: {from_side}"
            );
        }
    }
}

#[test]
fn a_width_without_room_becomes_as_wide_as_fits() {
    let cube = cube(1.0).unwrap();
    let new = made(round(3.0, 2), &cube);
    assert!(is_closed(&new));
    assert_eq!(new.bounds(), cube.bounds());
}

#[test]
fn it_copes_with_every_mesh() {
    for mesh in &odd_meshes() {
        for segments in [1, 3] {
            for scale in [[1.0; 3], [100.0, 0.01, 1.0]] {
                match round(0.1, segments).run_checked(mesh, scale) {
                    Ok(Some(new)) => new.validate().unwrap(),
                    Ok(None) => {}
                    Err(problem) => assert_eq!(problem, ModifierProblem::NothingToRound),
                }
            }
        }
    }
}
