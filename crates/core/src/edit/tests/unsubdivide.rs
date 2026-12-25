//! Taking cuts out again.

use super::*;
use crate::edit::mirror::Mirror;

fn divide(cuts: u32) -> Command {
    Command::SubdivideElements { cuts }
}

fn undivide(cuts: u32) -> Command {
    Command::UnsubdivideFaces { cuts }
}

fn all() -> Command {
    Command::SelectBy { by: SelectBy::All }
}

fn shape(shape: Shape) -> MeshData {
    shape.mesh().unwrap()
}

fn ball(segments: u32, rings: u32) -> MeshData {
    shape(Shape::Sphere {
        radius: 1.0,
        segments,
        rings,
    })
}

fn cone() -> MeshData {
    shape(Shape::Cone {
        radius: 0.5,
        height: 1.0,
        segments: 12,
    })
}

fn torus(segments: u32, tube_segments: u32) -> MeshData {
    shape(Shape::Torus {
        radius: 1.0,
        tube_radius: 0.25,
        segments,
        tube_segments,
    })
}

fn icosphere() -> MeshData {
    shape(Shape::Icosphere {
        radius: 1.0,
        subdivisions: 1,
    })
}

/// A body on an L: two faces with six corners, one of which bends inwards.
fn ell() -> MeshData {
    let base = [[0, 0], [5, 0], [5, 2], [2, 2], [2, 5], [0, 5]];
    let at = |z: f32| base.map(|[x, y]| [x as f32 * 0.2, y as f32 * 0.2, z]);
    let sides = (0..6_u32).flat_map(|a| {
        let b = (a + 1) % 6;
        [a, b, b + 6, a + 6]
    });
    let corners = (0..6).rev().chain(6..12).chain(sides).collect();
    let starts = [0, 6, 12, 16, 20, 24, 28, 32, 36].to_vec();
    MeshData::new([at(0.0), at(0.5)].concat(), starts, corners).unwrap()
}

#[test]
fn what_was_divided_comes_back() {
    let flat = [cube(1.0).unwrap(), plane_grid(1.0, 3).unwrap(), icosphere()];
    let many = [
        cylinder(),
        cone(),
        ball(8, 6),
        torus(8, 6),
        three_at_one_edge(),
        hourglass(),
    ];
    let cases = flat
        .iter()
        .flat_map(|mesh| [1, 2, 3, 4, 7].map(|cuts| (mesh, cuts)));
    // Faces with many corners get a middle point only with an odd number of cuts.
    let more = many
        .iter()
        .flat_map(|mesh| [1, 3, 5].map(|cuts| (mesh, cuts)));
    for (before, cuts) in cases.chain(more) {
        let mut session = edit(before.clone(), crooked());
        run(&mut session, all());
        run(&mut session, divide(cuts));
        run(&mut session, undivide(cuts));
        assert_eq!(counts(mesh(&session)), counts(before), "{cuts}");
        assert_eq!(looks(mesh(&session)), looks(before), "{cuts}");
        assert_eq!(selected(&session).len(), before.face_count());
        session.undo().unwrap().unwrap();
        session.undo().unwrap().unwrap();
        assert_eq!(mesh(&session), before);
    }
}

#[test]
fn corners_stay_and_cuts_go_whatever_their_numbers_are() {
    for (before, cuts) in [ell(), torus(8, 6), plane_grid(1.0, 3).unwrap()]
        .iter()
        .flat_map(|mesh| [1, 2, 3].map(|cuts| (mesh, cuts)))
    {
        let mut session = edit(before.clone(), crooked());
        run(&mut session, all());
        run(&mut session, divide(cuts));
        let divided = mesh(&session).clone();
        for seed in 0..12 {
            let mut session = edit(renumbered(&divided, seed), crooked());
            run(&mut session, all());
            run(&mut session, undivide(cuts));
            assert_eq!(looks(mesh(&session)), looks(before), "{cuts} {seed}");
        }
    }
}

#[test]
fn a_body_that_would_fold_around_a_corner_is_not_undivided() {
    for seed in 0..6 {
        let mut session = edit(renumbered(&ell(), seed), Transform::default());
        run(&mut session, all());
        // Of six lines at the side two would stay, and the lids need three corners.
        assert_eq!(fails(&mut session, undivide(2)), CoreError::NotDivided);
    }
}

#[test]
fn a_part_of_a_body_keeps_its_neighbours() {
    for kind in [FACES, EDGES, POINTS] {
        for cuts in [1, 2] {
            let mut session = edit_cube();
            select(&mut session, Elements::Faces(vec![1]));
            run(&mut session, Command::SelectKind { kind });
            run(&mut session, divide(cuts));
            run(&mut session, undivide(cuts));
            assert_eq!(looks(mesh(&session)), looks(&cube(1.0).unwrap()));
            assert_eq!(selected(&session).kind(), kind);
            assert!(!selected(&session).is_empty());
        }
    }
    // Lines that go on in faces that are not selected end there.
    let mut session = edit(plane_grid(1.0, 6).unwrap(), Transform::default());
    let at = |x: u32, y: u32| y * 6 + x;
    let block = [at(2, 2), at(3, 2), at(2, 3), at(3, 3)];
    select(&mut session, Elements::Faces(block.to_vec()));
    run(&mut session, undivide(1));
    assert_eq!(counts(mesh(&session)), (48, 80, 33));
    assert_eq!(selected(&session).len(), 1);
}

#[test]
fn shapes_get_half_as_many_segments() {
    for (before, cuts, after) in [
        (ball(16, 8), 1, ball(8, 4)),
        (ball(12, 6), 2, ball(4, 2)),
        (torus(16, 8), 1, torus(8, 4)),
        (plane_grid(1.0, 12).unwrap(), 3, plane_grid(1.0, 3).unwrap()),
    ] {
        let mut session = edit(before, Transform::default());
        run(&mut session, all());
        run(&mut session, undivide(cuts));
        assert_eq!(counts(mesh(&session)), counts(&after));
        assert_eq!(
            Topology::of(mesh(&session)).edge_count(),
            Topology::of(&after).edge_count()
        );
    }
    for (before, faces) in [(cylinder(), 8), (cone(), 7)] {
        let mut session = edit(before, Transform::default());
        run(&mut session, all());
        run(&mut session, undivide(1));
        // Six at the side, and what closes it.
        assert_eq!(mesh(&session).face_count(), faces);
        assert!(is_closed(mesh(&session)));
    }
}

#[test]
fn rows_that_are_left_over_stay() {
    let mut session = edit(plane_grid(1.0, 5).unwrap(), Transform::default());
    run(&mut session, all());
    run(&mut session, undivide(1));
    assert_eq!(counts(mesh(&session)), (16, 24, 9));
    // As many times as there is something to take out.
    run(&mut session, undivide(1));
    run(&mut session, undivide(1));
    assert_eq!(counts(mesh(&session)), (4, 4, 1));
    assert_eq!(fails(&mut session, undivide(1)), CoreError::NotDivided);
}

#[test]
fn two_faces_are_a_grid_too_wherever_their_line_runs() {
    let mut session = edit_cube();
    let topology = Topology::of(mesh(&session));
    let [a, b] = topology.joined_sides(0).unwrap();
    let faces = vec![topology.face(a), topology.face(b)];
    select(&mut session, Elements::Faces(faces));
    run(&mut session, undivide(1));
    // What was the edge of the cube is gone, and the faces beside it have become triangles.
    assert_eq!(counts(mesh(&session)), (6, 9, 5));
    assert!(is_closed(mesh(&session)));
}

#[test]
fn what_is_not_divided_evenly_stays_as_it_is() {
    let mut session = edit_cube();
    assert_eq!(fails(&mut session, undivide(1)), CoreError::NeedsFaces);
    run(&mut session, all());
    assert_eq!(fails(&mut session, undivide(1)), CoreError::NotDivided);
    let max = CoreError::CutsOutOfRange { max: 100 };
    assert_eq!(fails(&mut session, undivide(0)), max);
    assert_eq!(fails(&mut session, undivide(101)), max);
    // Three parts on every edge do not go in pairs around a corner.
    run(&mut session, all());
    run(&mut session, divide(2));
    assert_eq!(fails(&mut session, undivide(1)), CoreError::NotDivided);
    run(&mut session, undivide(2));
    for uneven in [torus(9, 6), ball(4, 2), ball(9, 6), icosphere()] {
        let mut session = edit(uneven, Transform::default());
        run(&mut session, all());
        let result = session.execute(undivide(1));
        if result.is_ok() {
            // Only an icosphere is one that has been divided before.
            assert_eq!(mesh(&session).face_count(), 20);
        }
    }
    let mut session = edit(with_loose_parts(), Transform::default());
    run(&mut session, all());
    assert_eq!(fails(&mut session, undivide(1)), CoreError::NotDivided);
}

#[test]
fn a_tube_with_too_few_lines_is_left_alone() {
    // Of the six lines around the tube two would stay. Where only a part of it is selected, two
    // edges between the same points would become one, with more than two faces.
    let mut session = edit(torus(8, 6), Transform::default());
    run(&mut session, Command::SetMirror { on: true });
    let faces = [
        2, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 17, 18, 19, 23, 24, 25, 29, 44, 45, 46,
    ];
    select(&mut session, Elements::Faces(faces.to_vec()));
    assert_eq!(fails(&mut session, undivide(2)), CoreError::NotDivided);
}

#[test]
fn both_sides_of_a_mirror_are_undivided_alike() {
    for (before, cuts) in [
        (plane_grid(1.0, 4).unwrap(), 1),
        (plane_grid(1.0, 6).unwrap(), 1),
        (plane_grid(1.0, 6).unwrap(), 2),
        (ball(8, 6), 1),
        (torus(12, 8), 1),
        (cylinder(), 1),
    ] {
        let mut session = edit(before, Transform::default());
        run(&mut session, Command::SetMirror { on: true });
        run(&mut session, all());
        run(&mut session, undivide(cuts));
        let after = mesh(&session);
        let topology = Topology::of(after);
        let mirror = Mirror::of(&topology);
        let faces = 0..after.face_count() as u32;
        let mut faces = faces.map(|face| mirror.image_of_face(face));
        assert!(faces.all(|image| image.is_some()), "{cuts}");
    }
    // The mirror stands in the middle of a row of six: there is no even way to take lines out.
    let mut session = edit(torus(6, 4), Transform::default());
    run(&mut session, Command::SetMirror { on: true });
    run(&mut session, all());
    let half = session.execute(undivide(1)).is_ok();
    if half {
        let topology = Topology::of(mesh(&session));
        let mirror = Mirror::of(&topology);
        let faces = 0..mesh(&session).face_count() as u32;
        assert!(
            faces
                .into_iter()
                .all(|it| mirror.image_of_face(it).is_some())
        );
    }
    // A face that crosses itself in the mirror looks to the same side as only one neighbour.
    let wing = |x: f32| [[x, 0.0, 0.0], [-x, 0.0, 1.0], [-x, 0.2, 1.0], [x, 0.2, 0.0]];
    let points = [wing(-0.5), wing(0.5)].concat();
    let corners = vec![0, 1, 2, 3, 5, 4, 7, 6, 6, 7, 2, 3];
    let crossed = MeshData::new(points, vec![0, 4, 8, 12], corners).unwrap();
    let mut session = edit(crossed, Transform::default());
    run(&mut session, Command::SetMirror { on: true });
    run(&mut session, all());
    assert_eq!(fails(&mut session, undivide(2)), CoreError::NotDivided);
    // A block on one side: its image comes along.
    let mut session = edit(plane_grid(1.0, 8).unwrap(), Transform::default());
    run(&mut session, Command::SetMirror { on: true });
    select(&mut session, Elements::Faces(vec![14, 15, 22, 23]));
    run(&mut session, undivide(1));
    assert_eq!(mesh(&session).face_count(), 64 - 6);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(200), failure_persistence: None, ..Default::default() })]

    /// Some faces of any shape, cut and then made whole again.
    #[test]
    fn dividing_and_undividing_leads_back(
        which in 0..6_usize,
        picks in prop::collection::vec(any::<prop::sample::Index>(), 1..8),
        cuts in 1..5_u32,
    ) {
        let shapes = [
            cube(1.0).unwrap(),
            plane_grid(2.0, 4).unwrap(),
            icosphere(),
            torus(8, 6),
            ball(8, 5),
            hourglass(),
        ];
        let before = shapes[which].clone();
        let mut session = edit(before.clone(), Transform::default());
        let elements = choose(&before, FACES, &picks).unwrap();
        select(&mut session, elements);
        run(&mut session, divide(cuts));
        run(&mut session, undivide(cuts));
        prop_assert_eq!(looks(mesh(&session)), looks(&before));
    }
}
