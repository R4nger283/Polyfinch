//! The effects that put copies in a row or around a centre.

use super::*;

const TURN: f32 = std::f32::consts::TAU;

fn row(count: u32, beside: Beside, gap: [f32; 3]) -> Modifier {
    Modifier::Repeat {
        count,
        beside,
        gap,
        join: true,
    }
}

fn round(count: u32, angle: f32, center: [f32; 3]) -> Modifier {
    Modifier::RepeatAround {
        count,
        axis: Axis::Z,
        angle,
        center,
        rise: 0.0,
        join: true,
    }
}

fn apart(modifier: Modifier) -> Modifier {
    let mut modifier = modifier;
    if let Modifier::Repeat { join, .. } | Modifier::RepeatAround { join, .. } = &mut modifier {
        *join = false;
    }
    modifier
}

fn counts(mesh: &MeshData) -> [usize; 3] {
    [
        mesh.point_count(),
        mesh.face_count(),
        mesh.loose_edges().len(),
    ]
}

/// A slice of a cake: its tip in the origin, 60 degrees wide.
fn slice() -> MeshData {
    let (y, x) = (TURN / 6.0).sin_cos();
    let low = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [x, y, 0.0]];
    let high = low.map(|[x, y, _]| [x, y, 0.5]);
    mesh(
        &[low, high].concat(),
        &[
            &[2, 1, 0],
            &[3, 4, 5],
            &[0, 1, 4, 3],
            &[1, 2, 5, 4],
            &[2, 0, 3, 5],
        ],
    )
}

#[test]
fn copies_that_touch_become_one_body() {
    let cube = cube(1.0).unwrap();
    for beside in Beside::SIDES.concat() {
        let new = made(row(4, beside, [0.0; 3]), &cube);
        assert_eq!(counts(&new), [20, 18, 0], "{beside:?}");
        assert!(is_closed(&new));
        assert!((volume(&new) - 4.0).abs() < 1e-5);
        let [old, new_bounds] = [&cube, &new].map(|it| it.bounds().unwrap());
        let last = Bounds::of(moved(&cube, (beside.direction() * 3.0).as_vec3().into()).points());
        assert_eq!(new_bounds, old.joined(last.unwrap()), "{beside:?}");
        // The object itself comes first and stays as it is.
        assert_eq!(new.points()[..8], cube.points()[..]);
    }
    let new = made(apart(row(4, Beside::Right, [0.0; 3])), &cube);
    assert_eq!(counts(&new), [32, 24, 0]);
}

#[test]
fn the_gap_counts_from_the_side_or_from_the_same_point() {
    let cube = cube(1.0).unwrap();
    for (beside, gap, size) in [
        (Beside::Right, [0.5, 0.0, 0.0], [4.0, 1.0, 1.0]),
        // Stairs.
        (Beside::Right, [0.0, 0.0, 0.25], [3.0, 1.0, 1.5]),
        (Beside::Nothing, [2.0, 0.0, 0.0], [5.0, 1.0, 1.0]),
        (Beside::Left, [-0.5, 0.0, 0.0], [4.0, 1.0, 1.0]),
    ] {
        let new = made(row(3, beside, gap), &cube);
        assert_eq!(new.bounds().unwrap().size(), size, "{beside:?} {gap:?}");
        assert!((volume(&new) - 3.0).abs() < 1e-5);
    }
}

#[test]
fn what_would_change_nothing_is_none() {
    let cube = cube(1.0).unwrap();
    for modifier in [
        row(1, Beside::Right, [0.0; 3]),
        row(5, Beside::Nothing, [0.0; 3]),
        round(1, TURN, [0.0; 3]),
        round(5, 0.0, [3.0, 0.0, 0.0]),
    ] {
        assert_eq!(modifier.run(&cube, [1.0; 3]).unwrap(), None, "{modifier:?}");
    }
    // Flat: there is no room to take beside it.
    let flat = plane_grid(1.0, 1).unwrap();
    assert_eq!(
        row(3, Beside::Top, [0.0; 3]).run(&flat, [1.0; 3]).unwrap(),
        None
    );
    let empty = mesh(&[], &[]);
    assert_eq!(
        row(3, Beside::Top, [1.0; 3]).run(&empty, [1.0; 3]).unwrap(),
        None
    );
}

#[test]
fn slices_become_a_cake_without_walls() {
    let cake = made(round(6, TURN, [0.0; 3]), &slice());
    // Six at the rim and one in the middle, below and above.
    assert_eq!(counts(&cake), [14, 18, 0]);
    assert!(is_closed(&cake));
    assert!((volume(&cake) - 6.0 * volume(&slice())).abs() < 1e-6);
    for angle in [TURN, -TURN] {
        assert_eq!(
            places(&made(round(6, angle, [0.0; 3]), &slice())),
            places(&cake)
        );
    }
    // Half of it stays open where the seventh would follow: a closed body all the same.
    let half = made(round(3, TURN / 3.0, [0.0; 3]), &slice());
    assert_eq!(counts(&half), [10, 11, 0]);
    assert!(is_closed(&half));
}

#[test]
fn a_turn_ends_before_the_first_copy_and_a_part_of_it_with_the_last_one() {
    let point = mesh(&[[2.0, 0.0, 0.0]], &[]);
    let at = |modifier: Modifier| places(&made(modifier, &point));
    let all = [[2000, 0, 0], [0, 2000, 0], [-2000, 0, 0], [0, -2000, 0]];
    assert_eq!(at(round(4, TURN, [0.0; 3])), BTreeSet::from(all));
    assert_eq!(
        at(round(3, TURN / 2.0, [0.0; 3])),
        all[..3].iter().copied().collect()
    );
    let other_way = [all[0], all[3], all[2]];
    assert_eq!(
        at(round(3, -TURN / 2.0, [0.0; 3])),
        BTreeSet::from(other_way)
    );
    // Around another place.
    let around = at(round(2, TURN, [5.0, 1.0, 9.0]));
    assert_eq!(around, BTreeSet::from([[2000, 0, 0], [8000, 2000, 0]]));
    let mut spiral = round(4, TURN, [0.0; 3]);
    if let Modifier::RepeatAround { rise, .. } = &mut spiral {
        *rise = 0.5;
    }
    let steps = [
        [2000, 0, 0],
        [0, 2000, 500],
        [-2000, 0, 1000],
        [0, -2000, 1500],
    ];
    assert_eq!(at(spiral), BTreeSet::from(steps));
}

#[test]
fn a_shape_that_is_the_same_all_around_does_not_pile_up() {
    // Each copy lies exactly where the object lies already.
    let cube = cube(1.0).unwrap();
    let new = made(round(4, TURN, [0.0; 3]), &cube);
    assert_eq!(counts(&new), counts(&cube));
    assert!(is_closed(&new));
    let sheet = plane_grid(2.0, 2).unwrap();
    let new = made(row(3, Beside::Nothing, [1.0, 0.0, 0.0]), &sheet);
    // Two rows of four squares, not three sheets on top of each other.
    assert_eq!(counts(&new), [15, 8, 0]);
}

#[test]
fn an_open_sheet_never_disappears() {
    // Its copy looks the other way, but there is no body between the two.
    let sheet = plane_grid(2.0, 2).unwrap();
    for axis in [Axis::X, Axis::Y] {
        let turned = Modifier::RepeatAround {
            count: 2,
            axis,
            angle: TURN,
            center: [0.0; 3],
            rise: 0.0,
            join: true,
        };
        assert_eq!(counts(&made(turned, &sheet)), [9, 8, 0]);
    }
}

#[test]
fn a_wall_disappears_with_all_that_only_belongs_to_it() {
    let plain = cube(1.0).unwrap();
    // The right wall and the left one get a point in their middle.
    let mut points = plain.points().to_vec();
    points.extend([[0.5, 0.0, 0.5], [-0.5, 0.0, 0.5]]);
    let mut faces: Vec<Vec<u32>> = vec![];
    for (index, face) in plain.faces().enumerate() {
        let is_at = |x: f32| face.iter().all(|&it| points[it as usize][0] == x);
        match [is_at(0.5), is_at(-0.5)].iter().position(|&it| it) {
            Some(wall) => faces.extend((0..face.len()).map(|side| {
                let next = face[(side + 1) % face.len()];
                vec![face[side], next, 8 + wall as u32]
            })),
            None => faces.push(plain.face(index).unwrap().to_vec()),
        }
    }
    let faces: Vec<&[u32]> = faces.iter().map(Vec::as_slice).collect();
    let cube = mesh(&points, &faces);
    let new = made(row(2, Beside::Right, [0.0; 3]), &cube);
    assert_eq!(counts(&new), [14, 16, 0]);
    assert!(is_closed(&cube));
    assert!(is_closed(&new));
}

#[test]
fn marks_and_wires_go_along() {
    let cube = cube(1.0).unwrap();
    let edge = {
        let [a, b] = sides(cube.face(0).unwrap()).next().unwrap();
        [a.min(b), a.max(b)]
    };
    let marked = cube
        .with_edge_looks(vec![(edge, crate::mesh::Look::Sharp)])
        .unwrap();
    for (modifier, count) in [
        (row(3, Beside::Nothing, [5.0, 0.0, 0.0]), 3),
        (round(4, TURN, [5.0, 0.0, 0.0]), 4),
    ] {
        assert_eq!(made(modifier, &marked).edge_looks().count(), count);
    }
    let wire = mesh(&[[0.0; 3], [1.0, 0.0, 0.0]], &[]);
    let wire = wire.with_loose_edges(vec![[0, 1]]).unwrap();
    // One line of three pieces.
    assert_eq!(
        counts(&made(row(3, Beside::Right, [0.0; 3]), &wire)),
        [4, 0, 3]
    );
    let square = made(round(4, TURN, [0.5, 0.5, 0.0]), &wire);
    assert_eq!(counts(&square), [4, 0, 4]);
}

#[test]
fn copies_cope_with_every_mesh() {
    // Very many points in one place.
    let crowd = mesh(&vec![[1.0, 0.0, 0.0]; 3000], &[]);
    let mut meshes = odd_meshes();
    meshes.extend([crowd, slice()]);
    for mesh in &meshes {
        for count in [2, 3, 7] {
            for beside in [Beside::Right, Beside::Front, Beside::Top, Beside::Nothing] {
                for gap in [[0.0; 3], [1e-7, 0.0, 0.0], [0.5, -0.5, 1.0], [1e5; 3]] {
                    made(row(count, beside, gap), mesh);
                    made(apart(row(count, beside, gap)), mesh);
                }
            }
            for angle in [TURN, 1.0, -1e-6] {
                for center in [[0.0; 3], [1.0, 0.0, 0.0], [1e5, 3.0, 0.0]] {
                    made(round(count, angle, center), mesh);
                    made(apart(round(count, angle, center)), mesh);
                }
            }
        }
    }
}

#[test]
fn too_many_copies_are_a_problem_and_not_a_full_memory() {
    let many = plane_grid(1.0, 100).unwrap();
    let modifier = row(10_000, Beside::Right, [0.0; 3]);
    assert_eq!(
        modifier.run_checked(&many, [1.0; 3]),
        Err(ModifierProblem::TooManyFaces)
    );
    let far = row(10_000, Beside::Nothing, [1000.0, 0.0, 0.0]);
    let cube = cube(1.0).unwrap();
    assert_eq!(
        far.run_checked(&cube, [1.0; 3]),
        Err(ModifierProblem::TooFar)
    );
    for wrong in [
        row(0, Beside::Right, [0.0; 3]),
        row(10_001, Beside::Right, [0.0; 3]),
        row(3, Beside::Right, [f32::NAN, 0.0, 0.0]),
        round(3, 7.0, [0.0; 3]),
        round(3, 1.0, [0.0, 0.0, 2e6]),
    ] {
        let refused = wrong.checked();
        assert!(
            matches!(refused, Err(CoreError::ValueOutOfRange { .. })),
            "{wrong:?}"
        );
    }
}

/// Whether nothing that can be seen moves when the origin is set and the transform is fixed.
fn stays_in_place(modifier: Modifier, transform: Transform) -> Result<(), CoreError> {
    let (mut session, ids) = scene(1);
    let id = ids[0];
    add(&mut session, &ids, modifier);
    session
        .execute(Command::SetTransform {
            object: id,
            transform,
        })
        .unwrap();
    let seen = corners_in_the_world(&session, id);
    let origin = Command::SetOrigin {
        objects: ids.clone(),
        at: crate::edit::OriginAt::Base,
    };
    let fix = Command::ApplyTransform {
        objects: ids,
        position: true,
        rotation: true,
        scale: true,
    };
    for command in [origin, fix] {
        session.execute(command)?;
        let now = corners_in_the_world(&session, id);
        let is_near = |a: &[i64; 3]| {
            seen.iter()
                .any(|b| (0..3).all(|it| (a[it] - b[it]).abs() <= 1))
        };
        assert!(
            now.len() == seen.len() && now.iter().all(is_near),
            "{modifier:?} {transform:?}"
        );
    }
    Ok(())
}

#[test]
fn copies_stay_where_they_are_when_the_transform_is_fixed() {
    let turned = |degrees: f64| {
        let turn = glam::DQuat::from_euler(glam::EulerRot::XYZ, 0.0, degrees.to_radians(), 0.0);
        turn.to_array().map(|it| it as f32)
    };
    let mut spiral = round(5, TURN * 0.7, [2.0, 1.0, 0.0]);
    if let Modifier::RepeatAround { axis, rise, .. } = &mut spiral {
        (*axis, *rise) = (Axis::X, 0.3);
    }
    for degrees in [0.0, 90.0, 180.0, 270.0, 30.0] {
        for scale in [[1.0; 3], [2.0; 3], [1.0, 2.0, 3.0]] {
            let transform = Transform {
                position: [3.0, -1.0, 2.0],
                rotation: turned(degrees),
                scale,
            };
            // A row is one in any direction.
            for beside in [
                Beside::Right,
                Beside::Front,
                Beside::Bottom,
                Beside::Nothing,
            ] {
                stays_in_place(row(3, beside, [0.5, 0.0, 0.25]), transform).unwrap();
            }
            let is_round = scale != [1.0, 2.0, 3.0];
            let is_straight = degrees != 30.0;
            for modifier in [round(5, TURN * 0.7, [2.0, 1.0, 0.0]), spiral] {
                let result = stays_in_place(modifier, transform);
                match is_round && is_straight {
                    true => result.unwrap(),
                    false => assert_eq!(result, Err(CoreError::ModifierLeans)),
                }
            }
        }
    }
}
