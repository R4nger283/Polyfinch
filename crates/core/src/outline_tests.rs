//! See `outline.rs`.

use std::f64::consts::{PI, TAU};

use glam::DVec3;

use super::*;
use crate::command::Command;
use crate::document::Document;
use crate::session::Session;
use crate::text::tests::is_closed;

fn outline(corners: &[[f32; 2]], body: OutlineBody) -> Outline {
    Outline {
        corners: corners.to_vec(),
        body,
    }
}

const THICK: OutlineBody = OutlineBody::Thick { height: 0.5 };

fn turned_by(segments: u32, wall: Option<f32>) -> OutlineBody {
    OutlineBody::Turned { segments, wall }
}

/// Stands where the sheet lies if that is not turned, and has no hole anywhere.
fn built(corners: &[[f32; 2]], body: OutlineBody) -> (MeshData, [f32; 3]) {
    let built = outline(corners, body).build([0.0; 3], [0.0; 3]);
    let (mesh, transform) = built.unwrap();
    assert!(is_closed(&mesh));
    (mesh, transform.position)
}

fn refused(corners: &[[f32; 2]], body: OutlineBody) -> &'static str {
    let built = outline(corners, body).build([0.0; 3], [0.0; 3]);
    built.unwrap_err().report().code
}

/// Positive if the faces look to the outside.
fn volume(mesh: &MeshData) -> f64 {
    let place = |point: u32| DVec3::from(mesh.points()[point as usize].map(f64::from));
    let faces = mesh.faces().map(|face| {
        let first = place(face[0]);
        let pairs = face[1..].windows(2);
        let parts = pairs.map(|pair| first.dot(place(pair[0]).cross(place(pair[1]))));
        parts.sum::<f64>()
    });
    faces.sum::<f64>() / 6.0
}

/// How much of a circle an equal polygon with so many corners fills.
fn roundness(segments: u32) -> f64 {
    let turn = TAU / f64::from(segments);
    turn.sin() / turn
}

#[track_caller]
fn assert_near(a: f64, b: f64) {
    assert!(
        (a - b).abs() <= 1e-5 * b.abs().max(1e-3),
        "{a} instead of {b}"
    );
}

const STAR: [[f32; 2]; 6] = [
    [0.0, 0.0],
    [3.0, 2.0],
    [6.0, 0.0],
    [4.0, 3.0],
    [6.0, 6.0],
    [3.0, 4.0],
];

#[test]
fn straight_walls_stand_exactly_on_the_line() {
    let square = [[1.0, 1.0], [3.0, 1.0], [3.0, 2.0], [1.0, 2.0]];
    let (mesh, position) = built(&square, THICK);
    assert_eq!((mesh.face_count(), mesh.point_count()), (6, 8));
    assert_eq!(position, [2.0, 1.5, 0.0]);
    let bounds = mesh.bounds().unwrap();
    assert_eq!(bounds.min, [-1.0, -0.5, 0.0]);
    assert_eq!(bounds.max, [1.0, 0.5, 0.5]);
    assert_near(volume(&mesh), 1.0);

    let (mesh, position) = built(&STAR, THICK);
    assert_eq!(mesh.face_count(), 8);
    let shown = |point: &[f32; 3]| [point[0] + position[0], point[1] + position[1]];
    let places: Vec<_> = mesh.points().iter().map(shown).collect();
    assert!(STAR.iter().all(|corner| places.contains(corner)));
}

#[test]
fn the_direction_of_the_line_does_not_matter() {
    let back: Vec<_> = STAR.iter().rev().copied().collect();
    let [one, two] = [&STAR[..], &back].map(|corners| volume(&built(corners, THICK).0));
    assert!(one > 0.0);
    assert_near(one, two);
    let half = [[0.0, 0.0], [1.0, 0.0], [1.0, 2.0], [0.0, 2.0]];
    let back: Vec<_> = half.iter().rev().copied().collect();
    let [one, two] = [&half[..], &back].map(|it| volume(&built(it, turned_by(8, None)).0));
    assert!(one > 0.0);
    assert_near(one, two);
}

#[test]
fn a_line_that_crosses_itself_fills_all_that_it_goes_around() {
    // Drawn in one go; its middle is surrounded twice.
    let tip = |number: u32| {
        let turn = PI * (0.5 + 0.8 * f64::from(number));
        [turn.cos() as f32, turn.sin() as f32]
    };
    let pentagram: Vec<_> = (0..5).map(tip).collect();
    let (mesh, _) = built(&pentagram, THICK);
    assert_eq!(mesh.face_count(), 2 + 10);
    let (long, short) = (1.0, (0.1 * PI).sin() / (0.3 * PI).sin());
    let area = 5.0 * long * short * (0.2 * PI).sin();
    assert_near(volume(&mesh), 0.5 * area);
    // One half of it runs the other way around.
    let bow = [[0.0, 0.0], [2.0, 2.0], [2.0, 0.0], [0.0, 2.0]];
    assert_near(volume(&built(&bow, THICK).0), 1.0);
}

#[test]
fn the_sheet_can_stand() {
    let gable = outline(&[[1.0, 0.0], [3.0, 0.0], [2.0, 2.0]], THICK);
    let (mesh, transform) = gable.build([10.0, 5.0, 1.0], [90.0, 0.0, 0.0]).unwrap();
    let bounds = transform.apply_to_bounds(mesh.bounds().unwrap());
    // Up is up, and what is thick comes towards the front.
    for (side, expected) in bounds.min.iter().zip([11.0, 4.5, 1.0]) {
        assert_near(f64::from(*side), expected);
    }
    for (side, expected) in bounds.max.iter().zip([13.0, 5.0, 3.0]) {
        assert_near(f64::from(*side), expected);
    }
}

#[test]
fn a_half_is_turned_around_the_axis() {
    let cylinder = [[0.0, 1.0], [2.0, 1.0], [2.0, 4.0], [0.0, 4.0]];
    let (mesh, position) = built(&cylinder, turned_by(12, None));
    // Its ends are one face each, like those of the ready-made one.
    assert_eq!((mesh.face_count(), mesh.point_count()), (14, 24));
    assert_eq!(position, [0.0, 0.0, 1.0]);
    assert_near(volume(&mesh), 12.0 * PI * roundness(12));

    let cone = [[0.0, 0.0], [1.0, 0.0], [0.0, 3.0]];
    let (mesh, _) = built(&cone, turned_by(12, None));
    assert_eq!((mesh.face_count(), mesh.point_count()), (13, 13));
    assert_near(volume(&mesh), PI * roundness(12));

    let ring = [[2.0, 0.0], [3.0, 0.0], [3.0, 1.0], [2.0, 1.0]];
    let (mesh, _) = built(&ring, turned_by(12, None));
    assert_eq!((mesh.face_count(), mesh.point_count()), (48, 48));
    assert_near(volume(&mesh), 5.0 * PI * roundness(12));
}

#[test]
fn what_lies_beyond_the_axis_is_drawn_to_it() {
    let across = [[-1.0, 0.0], [2.0, 0.0], [2.0, 3.0], [-0.5, 3.0]];
    let (mesh, _) = built(&across, turned_by(12, None));
    assert_eq!((mesh.face_count(), mesh.point_count()), (14, 24));
    assert_eq!(
        refused(
            &[[-1.0, 0.0], [-2.0, 0.0], [-2.0, 3.0]],
            turned_by(12, None)
        ),
        "outline.empty"
    );
}

#[test]
fn a_body_that_only_touches_the_axis_has_two_tips_there() {
    let diamond = [[0.0, 0.0], [1.0, -1.0], [2.0, 0.0], [1.0, 1.0]];
    let (mesh, _) = built(&diamond, turned_by(8, None));
    assert_eq!((mesh.face_count(), mesh.point_count()), (32, 3 * 8 + 2));
    assert_near(volume(&mesh), 4.0 * PI * roundness(8));
}

#[test]
fn a_cup_is_open_at_the_top() {
    let cup = [[0.0, 0.0], [3.0, 0.0], [3.0, 8.0], [0.0, 8.0]];
    let (mesh, _) = built(&cup, turned_by(24, Some(1.0)));
    // Outside, bottom, rim, inside and the bottom within.
    assert_eq!(mesh.face_count(), 3 * 24 + 2);
    assert_near(volume(&mesh), (9.0 * 8.0 - 4.0 * 7.0) * PI * roundness(24));
    // The last piece of the line may be divided.
    let divided = [
        [0.0, 0.0],
        [3.0, 0.0],
        [3.0, 8.0],
        [2.0, 8.0],
        [1.0, 8.0],
        [0.0, 8.0],
    ];
    let (mesh, _) = built(&divided, turned_by(24, Some(1.0)));
    assert_near(volume(&mesh), (9.0 * 8.0 - 4.0 * 7.0) * PI * roundness(24));
}

#[test]
fn a_hollow_body_without_an_edge_at_the_top_is_closed() {
    let cone = [[0.0, 0.0], [4.0, 0.0], [0.0, 3.0]];
    let (mesh, _) = built(&cone, turned_by(24, Some(0.5)));
    assert_eq!(mesh.bounds().unwrap().size()[2], 3.0);
    // The inside is a smaller cone of the same form: 1 of 2.5 from the bottom to the tip is wall.
    let scale: f64 = 1.0 - (0.5 + 0.5 * 5.0 / 4.0) / 3.0;
    assert_near(
        volume(&mesh),
        16.0 * PI * roundness(24) * (1.0 - scale.powi(3)),
    );
}

#[test]
fn a_wall_without_room_inside_leaves_a_solid_body() {
    let cup = [[0.0, 0.0], [3.0, 0.0], [3.0, 8.0], [0.0, 8.0]];
    let [solid, thick] = [None, Some(3.0)].map(|wall| built(&cup, turned_by(24, wall)).0);
    assert_eq!(solid, thick);
}

#[test]
fn what_goes_around_nothing_is_refused() {
    let body = [THICK, turned_by(8, None), turned_by(8, Some(0.1))];
    for body in body {
        for corners in [
            &[][..],
            &[[0.0, 0.0], [1.0, 0.0]],
            &[[1.0, 1.0]; 5],
            &[[0.0, 0.0], [1.0, 1.0], [3.0, 3.0]],
            // There and back again.
            &[[0.0, 0.0], [1.0, 2.0], [3.0, 1.0], [1.0, 2.0]],
            &[[0.0, 0.0]; 10_001],
        ] {
            assert_eq!(refused(corners, body), "outline.empty", "{corners:?}");
        }
        let endless = [[0.0, 0.0], [1.0, 0.0], [f32::INFINITY, 1.0]];
        assert_eq!(refused(&endless, body), "object.outOfRange");
        let unknown = [[0.0, 0.0], [1.0, 0.0], [f32::NAN, 1.0]];
        assert_eq!(refused(&unknown, body), "object.outOfRange");
    }
    for height in [0.0, -1.0, f32::NAN] {
        assert_eq!(
            refused(&STAR, OutlineBody::Thick { height }),
            "shape.sizeOutOfRange"
        );
        assert_eq!(
            refused(&STAR, turned_by(8, Some(height))),
            "shape.sizeOutOfRange"
        );
    }
    assert_eq!(
        refused(&STAR, turned_by(2, None)),
        "shape.segmentsOutOfRange"
    );
    let long: Vec<_> = (0..9_000)
        .map(|it| [1.0 + (it % 2) as f32, it as f32])
        .collect();
    assert_eq!(refused(&long, turned_by(512, None)), "edit.tooManyFaces");
}

fn add(corners: &[[f32; 2]], body: OutlineBody) -> Command {
    Command::AddOutline {
        outline: outline(corners, body),
        position: [0.0; 3],
        degrees: [0.0; 3],
    }
}

#[test]
fn once_more_stands_beside_the_first_one() {
    let mut session = Session::new(Document::default());
    session.execute(add(&STAR, THICK)).unwrap();
    session.repeat_last().unwrap();
    let infos = session.document().object_infos().unwrap();
    let [one, two] = &infos[..] else {
        panic!("{} objects", infos.len())
    };
    assert_eq!(two.name.key, NAME);
    let away = (two.transform.position[0] - one.transform.position[0]).abs();
    assert!(away >= 6.0, "{away}");
    assert!(two.selected && !one.selected);
}

#[test]
fn a_command_without_degrees_can_be_read() {
    let text = r#"{ "name": "outline.add", "params": {
        "outline": { "corners": [[0, 0], [1, 0], [0, 1]], "body": { "kind": "turned", "segments": 8 } },
        "position": [0, 0, 0] } }"#;
    let command: Command = serde_json::from_str(text).unwrap();
    let corners = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
    assert_eq!(command, add(&corners, turned_by(8, None)));
}

/// SplitMix64, see `edit/form.rs`.
fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut bits = *state;
    bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    bits ^ (bits >> 31)
}

/// More with `POLYFINCH_RUNS`, other ones with `POLYFINCH_FIRST`.
#[test]
fn random_lines_become_sound_bodies() {
    let number = |name| std::env::var(name).ok()?.parse::<u64>().ok();
    let first = number("POLYFINCH_FIRST").unwrap_or(0);
    let count = number("POLYFINCH_RUNS").unwrap_or(400);
    let mut empty = 0;
    for run in first..first + count {
        let mut state = run;
        let mut below = |count: u64| next(&mut state) % count;
        let corners = 3 + below(9);
        // On a coarse grid lines often run along each other and touch the axis.
        let fine = [1.0, 0.25, 0.001_3][below(3) as usize];
        let far = [6, 30][below(2) as usize];
        let mut place = |low: i64| (below(far) as i64 + low) as f32 * fine;
        let corners: Vec<_> = (0..corners).map(|_| [place(-1), place(-3)]).collect();
        let wall = [0.1, 0.5, 1.3][below(3) as usize] * fine;
        let segments = 3 + below(9) as u32;
        let bodies = [
            OutlineBody::Thick { height: fine },
            turned_by(segments, None),
            turned_by(segments, Some(wall)),
        ];
        let made = bodies.map(|body| {
            let line = outline(&corners, body);
            match line.build([0.0; 3], [0.0; 3]) {
                Ok((mesh, _)) => {
                    assert!(is_closed(&mesh), "{run}: {body:?} {corners:?}");
                    let volume = volume(&mesh);
                    assert!(volume > 0.0, "{run}: {volume} {body:?} {corners:?}");
                    Some(volume)
                }
                Err(CoreError::OutlineEmpty) => None,
                Err(error) => panic!("{run}: {error} {body:?} {corners:?}"),
            }
        });
        empty += made.iter().filter(|it| it.is_none()).count();
        if let [_, Some(solid), hollow] = made {
            let hollow = hollow.unwrap_or_else(|| panic!("{run}: {corners:?}"));
            assert!(
                hollow <= solid * 1.000_01,
                "{run}: {hollow} of {solid} {corners:?}"
            );
        }
    }
    assert!(empty < count as usize, "{empty} of {count} were empty");
}
