//! Faces that are moved in the picture on them.

use std::f32::consts::FRAC_PI_2;

use super::*;
use crate::unwrap::{Layout, pieces};

fn moved(offset: [f32; 2]) -> Command {
    Command::TransformPlaces {
        offset,
        angle: 0.0,
        factor: [1.0; 2],
    }
}

fn laid_cube(layout: Layout) -> Session {
    let mut session = edit_cube();
    let objects = vec![session.document().edit().unwrap().object];
    run(&mut session, Command::UnwrapObjects { objects, layout });
    session
}

fn assert_places(mesh: &MeshData, face: usize, expected: &[[f32; 2]]) {
    let places = mesh.uvs_of(face);
    assert_eq!(places.len(), expected.len());
    for (place, expected) in places.iter().zip(expected) {
        let is_near = place
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 1e-5);
        assert!(is_near, "{places:?}");
    }
}

#[test]
fn only_the_selected_faces_move_in_the_picture() {
    let mut session = laid_cube(Layout::Pieces);
    let before = mesh(&session).clone();
    assert_eq!(
        fails(&mut session, moved([1.0, 0.0])),
        CoreError::NeedsFaces
    );
    select(&mut session, Elements::Faces(vec![2]));
    assert_eq!(
        fails(&mut session, moved([0.0; 2])),
        CoreError::NothingChanges
    );
    run(&mut session, moved([0.25, -3.0]));
    let after = mesh(&session).clone();
    assert_eq!(after.points(), before.points());
    assert_eq!(selected(&session), &Elements::Faces(vec![2]));
    for face in 0..6 {
        let way = if face == 2 { [0.25, -3.0] } else { [0.0; 2] };
        let places = before.uvs_of(face).iter();
        let expected: Vec<_> = places.map(|&[x, y]| [x + way[0], y + way[1]]).collect();
        assert_places(&after, face, &expected);
    }
    session.undo().unwrap();
    assert_eq!(*mesh(&session), before);
}

#[test]
fn size_comes_before_the_turn_and_both_go_around_the_middle() {
    let mut session = laid_cube(Layout::Pieces);
    select(&mut session, Elements::Faces(vec![0]));
    run(&mut session, moved([5.0, 7.0]));
    let before = mesh(&session).uvs_of(0).to_vec();
    run(
        &mut session,
        Command::TransformPlaces {
            offset: [1.0, 0.0],
            angle: FRAC_PI_2,
            factor: [3.0, 0.5],
        },
    );
    let expected = before.iter().map(|[x, y]| {
        // To the left: what was to the right is above now.
        let [x, y] = [(x - 5.0) * 3.0, (y - 7.0) * 0.5];
        [5.0 - y + 1.0, 7.0 + x]
    });
    assert_places(mesh(&session), 0, &expected.collect::<Vec<_>>());
}

#[test]
fn several_faces_have_one_middle() {
    let mut session = laid_cube(Layout::Square);
    let all: Vec<u32> = (0..6).collect();
    let low = |mesh: &MeshData| {
        let places = mesh.uvs().iter().copied();
        places.fold([f32::INFINITY; 2], |low, place| {
            [low[0].min(place[0]), low[1].min(place[1])]
        })
    };
    let high = |mesh: &MeshData| {
        let places = mesh.uvs().iter().copied();
        places.fold([f32::NEG_INFINITY; 2], |high, place| {
            [high[0].max(place[0]), high[1].max(place[1])]
        })
    };
    let (from, to) = (low(mesh(&session)), high(mesh(&session)));
    select(&mut session, Elements::Faces(all));
    let factor = [0.5; 2];
    run(
        &mut session,
        Command::TransformPlaces {
            offset: [0.0; 2],
            angle: 0.0,
            factor,
        },
    );
    for way in 0..2 {
        let half = (to[way] - from[way]) / 4.0;
        assert_near(
            f64::from(low(mesh(&session))[way]),
            f64::from(from[way] + half),
        );
        assert_near(
            f64::from(high(mesh(&session))[way]),
            f64::from(to[way] - half),
        );
    }
}

#[test]
fn a_surface_that_was_never_laid_out_is_laid_out_first() {
    let mut session = edit_cube();
    assert!(mesh(&session).uvs().is_empty());
    select(&mut session, Elements::Faces(vec![0]));
    run(&mut session, moved([1.0, 0.0]));
    let mut expected = laid_cube(Layout::Pieces);
    select(&mut expected, Elements::Faces(vec![0]));
    run(&mut expected, moved([1.0, 0.0]));
    assert_eq!(mesh(&session), mesh(&expected));
}

#[test]
fn impossible_numbers_are_refused() {
    let mut session = laid_cube(Layout::Pieces);
    select(&mut session, Elements::Faces(vec![0]));
    for (offset, angle, factor) in [
        ([f32::NAN, 0.0], 0.0, [1.0; 2]),
        ([0.0, 2e6], 0.0, [1.0; 2]),
        ([0.0; 2], f32::INFINITY, [1.0; 2]),
        ([0.0; 2], 0.0, [0.0, 1.0]),
        ([0.0; 2], 0.0, [1.0, -1.0]),
    ] {
        let command = Command::TransformPlaces {
            offset,
            angle,
            factor,
        };
        let error = fails(&mut session, command);
        assert!(
            matches!(error, CoreError::ValueOutOfRange { .. }),
            "{error:?}"
        );
    }
    // Twice almost as far as it goes.
    run(&mut session, moved([9e5, 0.0]));
    let error = fails(&mut session, moved([9e5, 0.0]));
    assert!(matches!(error, CoreError::ValueOutOfRange { .. }));
}

#[test]
fn a_piece_that_was_moved_is_still_one_piece() {
    let mut session = edit(cylinder(), Transform::default());
    let objects = vec![session.document().edit().unwrap().object];
    let layout = Layout::Pieces;
    run(&mut session, Command::UnwrapObjects { objects, layout });
    let before = pieces(&Topology::of(mesh(&session)));
    let first = (0..before.len() as u32).filter(|&face| before[face as usize] == before[0]);
    select(&mut session, Elements::Faces(first.collect()));
    run(
        &mut session,
        Command::TransformPlaces {
            offset: [30.0, -4.0],
            angle: 1.0,
            factor: [2.0; 2],
        },
    );
    assert_eq!(pieces(&Topology::of(mesh(&session))), before);
}
