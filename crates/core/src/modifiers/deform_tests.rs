//! The effects that bend, twist and taper.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use super::*;

const ENDS: [End; 6] = [
    End::Top,
    End::Bottom,
    End::Right,
    End::Left,
    End::Back,
    End::Front,
];

fn bent(angle: f32, steps: u32) -> Modifier {
    Modifier::Bend {
        end: End::Top,
        angle,
        direction: 0.0,
        steps,
    }
}

fn twisted(angle: f32, steps: u32) -> Modifier {
    Modifier::Twist {
        end: End::Top,
        angle,
        steps,
    }
}

fn tapered(size: f32) -> Modifier {
    Modifier::Taper {
        end: End::Top,
        size,
    }
}

/// 1 m wide and 4 m high, standing on the ground.
fn pole() -> MeshData {
    stretched(&cube(1.0).unwrap(), [1.0, 1.0, 4.0])
}

fn stretched(mesh: &MeshData, scale: [f32; 3]) -> MeshData {
    let place = |point: &[f32; 3]| std::array::from_fn(|axis| point[axis] * scale[axis]);
    mesh.with_points(mesh.points().iter().map(place).collect())
        .unwrap()
}

fn is_near(a: [f32; 3], b: [f32; 3], within: f32) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= within)
}

/// Whether both have the same points in the same places, in whatever order.
fn looks_like(a: &MeshData, b: &MeshData, within: f32) -> bool {
    let has = |mesh: &MeshData, point: &[f32; 3]| {
        let mut points = mesh.points().iter();
        points.any(|other| is_near(*other, *point, within))
    };
    a.face_count() == b.face_count()
        && a.point_count() == b.point_count()
        && a.points().iter().all(|it| has(b, it))
        && b.points().iter().all(|it| has(a, it))
}

#[test]
fn a_pole_bends_like_an_arch() {
    let pole = pole();
    let new = made(bent(FRAC_PI_2, 12), &pole);
    // Every side in 12 pieces, and the two ends.
    assert_eq!(new.face_count(), 4 * 12 + 2);
    assert!(is_closed(&new));
    // The line through the middle is as long as before: a quarter of a circle.
    let radius = 4.0 / FRAC_PI_2;
    let bounds = new.bounds().unwrap();
    assert!(is_near(bounds.min, [-0.5, -0.5, 0.0], 1e-5));
    assert!(is_near(bounds.max, [radius, 0.5, radius + 0.5], 1e-5));
    assert!((volume(&new) - 4.0).abs() < 0.02);
    // What stands on the ground still stands there.
    let on_ground = |mesh: &MeshData| {
        let points = mesh.points().iter().filter(|it| it[2] == 0.0);
        points.copied().collect::<Vec<_>>()
    };
    assert_eq!(on_ground(&new), on_ground(&pole));
}

/// A cube of two halves has faces as high as one and a half of three slices. Whether those are cut
/// must not depend on how a coordinate is rounded far away.
#[test]
fn a_shape_is_cut_alike_wherever_it_is() {
    let halves = made(
        Modifier::Mirror {
            axis: Axis::Z,
            keep: AxisSide::Positive,
            offset: 0.0,
        },
        &cube(5680.548).unwrap(),
    );
    let count = |up: f32| {
        let place = |&[x, y, z]: &[f32; 3]| [x, y, z + up];
        let moved = halves.with_points(halves.points().iter().map(place).collect());
        made(bent(2.0, 3), &moved.unwrap()).face_count()
    };
    for up in [100.0, 323.72815, 12_715.689, 44_185.2] {
        assert_eq!(count(up), count(0.0), "{up} m higher");
    }
}

#[test]
fn it_bends_to_any_side_and_from_any_end() {
    let cube = cube(1.0).unwrap();
    let mut seen = vec![];
    for end in ENDS {
        for direction in [0.0, FRAC_PI_2, PI, -FRAC_PI_2] {
            let bend = Modifier::Bend {
                end,
                angle: 1.0,
                direction,
                steps: 4,
            };
            let new = made(bend, &cube);
            assert!(is_closed(&new));
            let bounds = new.bounds().unwrap();
            assert!(!seen.contains(&bounds), "{end:?} {direction}");
            seen.push(bounds);
            // The other end stays where it is.
            let axis = end.axis();
            let is_start = |point: &&[f32; 3]| {
                let is_low = end.direction()[axis] > 0.0;
                let old = cube.bounds().unwrap();
                point[axis] == if is_low { old.min[axis] } else { old.max[axis] }
            };
            let stays = |point: &[f32; 3]| new.points().contains(point);
            assert!(cube.points().iter().filter(is_start).all(stays), "{end:?}");
        }
    }
    // To the right, and as far to the left when it is bent the other way.
    let [right, left] = [1.0, -1.0].map(|angle| made(bent(angle, 4), &cube).bounds().unwrap());
    assert!(right.max[0] > 0.6 && left.min[0] < -0.6);
    assert!((right.max[0] + left.min[0]).abs() < 1e-6);
}

#[test]
fn a_box_is_twisted() {
    let new = made(twisted(FRAC_PI_2, 8), &pole());
    assert_eq!(new.face_count(), 4 * 8 + 2);
    assert!(is_closed(&new));
    // Halfway up it is turned by an eighth, so its corners stand out.
    let middle: Vec<_> = new.points().iter().filter(|it| it[2] == 2.0).collect();
    assert_eq!(middle.len(), 4);
    for point in middle {
        let away = point[0].hypot(point[1]);
        assert!((away - 0.5_f32.sqrt()).abs() < 1e-6);
        assert!(point[0].abs().min(point[1].abs()) < 1e-6);
    }
    // A quarter turn at the top puts corners where corners were.
    let bounds = new.bounds().unwrap();
    assert!(is_near(
        bounds.max,
        [0.5_f32.sqrt(), 0.5_f32.sqrt(), 4.0],
        1e-6
    ));
    // Seen from above, the top turns counter-clockwise.
    let little = made(twisted(0.1, 1), &pole());
    let corner = little
        .points()
        .iter()
        .find(|it| it[2] == 4.0 && it[0] > 0.5);
    let corner = corner.unwrap();
    assert!(corner[1] < 0.0, "{corner:?}");
}

#[test]
fn an_end_becomes_smaller_or_a_tip() {
    let cube = cube(1.0).unwrap();
    let new = made(tapered(0.5), &cube);
    assert_eq!(new.face_count(), 6);
    let top: Vec<_> = new.points().iter().filter(|it| it[2] == 1.0).collect();
    assert!(
        top.iter()
            .all(|it| it[0].abs() == 0.25 && it[1].abs() == 0.25)
    );

    let pyramid = made(tapered(0.0), &cube);
    assert_eq!((pyramid.face_count(), pyramid.point_count()), (5, 5));
    assert!(is_closed(&pyramid));
    assert!((volume(&pyramid) - 1.0 / 3.0).abs() < 1e-6);
    let wide = made(tapered(2.0), &cube);
    let size = wide.bounds().unwrap().size();
    assert!(is_near(size, [2.0, 2.0, 1.0], 1e-6));
}

#[test]
fn only_what_is_rough_gets_cut() {
    let count = |steps| made(bent(1.0, steps), &pole()).face_count();
    assert_eq!([1, 2, 5].map(count), [6, 4 * 2 + 2, 4 * 5 + 2]);
    // Already in 12 rows, which is as good as 10 or 14.
    let fine = edit::cut_into_strips(&pole(), 2, 12).unwrap().unwrap();
    for steps in [1, 10, 12, 14] {
        assert_eq!(
            made(twisted(0.5, steps), &fine).face_count(),
            fine.face_count()
        );
    }
    // Rows that are nearly where a cut would be are used instead.
    let uneven = pole();
    let uneven = edit::cut_into_strips(&uneven, 2, 2).unwrap().unwrap();
    let moved = |point: &[f32; 3]| match point[2] == 2.0 {
        true => [point[0], point[1], 2.05],
        false => *point,
    };
    let uneven = uneven.with_points(uneven.points().iter().map(moved).collect());
    let new = made(bent(1.0, 4), &uneven.unwrap());
    assert_eq!(new.face_count(), 4 * 4 + 2);
}

#[test]
fn what_would_change_nothing_does_nothing() {
    let cube = cube(1.0).unwrap();
    let sheet = plane_grid(2.0, 3).unwrap();
    let none = |modifier: Modifier, mesh: &MeshData| {
        assert_eq!(modifier.run(mesh, [1.0; 3]), Ok(None), "{modifier:?}");
    };
    for modifier in [bent(0.0, 12), twisted(0.0, 12), tapered(1.0)] {
        none(modifier, &cube);
    }
    // A flat object has no height.
    for modifier in [bent(1.0, 12), twisted(1.0, 12), tapered(0.5)] {
        none(modifier, &sheet);
    }
}

#[test]
fn a_quarter_turn_is_one_in_a_stretched_object_too() {
    let scale = [2.0, 0.5, 4.0];
    let cube = cube(1.0).unwrap();
    for modifier in [bent(FRAC_PI_2, 6), twisted(1.0, 6), tapered(0.3)] {
        let new = modifier.run(&cube, scale).unwrap().unwrap();
        let plain = made(modifier, &stretched(&cube, scale));
        assert!(
            looks_like(&stretched(&new, scale), &plain, 1e-5),
            "{modifier:?}"
        );
    }
}

/// Fixing a turn into the points changes nothing that can be seen, whichever way it turns.
#[test]
fn they_go_along_when_the_points_are_turned() {
    let quarter = std::f32::consts::FRAC_PI_2;
    let effects = |end| {
        [
            Modifier::Bend {
                end,
                angle: 1.0,
                direction: 0.7,
                steps: 3,
            },
            Modifier::Twist {
                end,
                angle: 0.8,
                steps: 3,
            },
            Modifier::Taper { end, size: 0.4 },
        ]
    };
    for effect in ENDS.into_iter().flat_map(effects) {
        for turns in 0..64 {
            let [x, y, z] = [turns % 4, turns / 4 % 4, turns / 16].map(|it| it as f32 * quarter);
            let rotation = glam::Quat::from_euler(glam::EulerRot::XYZ, x, y, z);
            let mut document = Document::default();
            let transform = Transform {
                position: [3.0, 1.0, -2.0],
                rotation: rotation.to_array(),
                scale: [1.0, 2.0, 3.0],
            };
            let id = document.add_mesh_object("shape.cube", cube(1.0).unwrap(), transform);
            let mut session = Session::new(document);
            add(&mut session, &[id], effect);
            let seen = |session: &Session| {
                let document = session.document();
                let Transform {
                    position,
                    rotation,
                    scale,
                } = document.object(id).unwrap().transform;
                let turn = glam::DQuat::from_array(rotation.map(f64::from));
                let mesh = document.mesh_of(id).unwrap();
                let place = |it: &[f32; 3]| {
                    let place = turn * (exact(*it) * exact(scale)) + exact(position);
                    place.as_vec3().to_array()
                };
                mesh.with_points(mesh.points().iter().map(place).collect())
                    .unwrap()
            };
            let before = seen(&session);
            let fix = Command::ApplyTransform {
                objects: vec![id],
                position: true,
                rotation: true,
                scale: turns % 2 == 0,
            };
            session.execute(fix).unwrap();
            let after = seen(&session);
            assert!(looks_like(&before, &after, 1e-4), "{effect:?} {turns}");
        }
    }
}

#[test]
fn a_size_can_be_given_to_what_is_bent() {
    // Not every size is possible: a knee is as wide as it is high.
    let stretched_by = [
        [3.0, 1.0, 2.0],
        [0.7, 1.5, 0.4],
        [0.02, 0.005, 0.015],
        [40.0, 10.0, 60.0],
    ];
    for effect in [
        bent(FRAC_PI_2, 12),
        bent(1.0, 5),
        twisted(1.0, 12),
        tapered(2.0),
    ] {
        for scale in stretched_by {
            let new = effect.run(&pole(), scale).unwrap().unwrap();
            let size = stretched(&new, scale).bounds().unwrap().size();
            let mut document = Document::default();
            let id = document.add_mesh_object("shape.cube", pole(), Transform::default());
            let mut session = Session::new(document);
            add(&mut session, &[id], effect);
            session
                .execute(Command::SetSize { object: id, size })
                .unwrap();
            let seen = session.document().object_infos().unwrap()[0].size;
            let off = seen.iter().zip(size).map(|(a, b)| (a / b - 1.0).abs());
            // A square bar that is twisted this far is almost always as wide as it is deep.
            let is_twist = matches!(effect, Modifier::Twist { .. });
            let limit = if is_twist { 0.05 } else { 1e-3 };
            assert!(
                off.fold(0.0, f32::max) < limit,
                "{effect:?}: {seen:?}, not {size:?}"
            );
        }
    }
}

#[test]
fn a_full_turn_makes_a_ring() {
    let long = stretched(&cube(1.0).unwrap(), [1.0, 1.0, 20.0]);
    let new = made(bent(TAU, 24), &long);
    assert!(is_closed(&new));
    let size = new.bounds().unwrap().size();
    let across = 2.0 * (20.0 / TAU + 0.5);
    assert!(
        (size[0] - across).abs() < 0.1 && (size[2] - across).abs() < 0.1,
        "{size:?}"
    );
}
