//! Tearing the surface open.

use super::*;

fn rip(offset: [f32; 3]) -> Command {
    Command::RipElements { offset }
}

fn sheet() -> Session {
    edit(plane_grid(1.0, 4).unwrap(), Transform::default())
}

fn near(a: &[f32; 3], b: &[f32; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
}

fn point_at(mesh: &MeshData, place: [f32; 3]) -> u32 {
    let found = mesh.points().iter().position(|it| near(it, &place));
    found.unwrap() as u32
}

fn line(mesh: &MeshData, places: &[[f32; 3]]) -> Elements {
    let points: Vec<_> = places.iter().map(|&place| point_at(mesh, place)).collect();
    let edges = points.windows(2).map(|pair| [pair[0], pair[1]]);
    Elements::Edges(edges.collect())
}

fn open_edges(mesh: &MeshData) -> usize {
    let topology = Topology::of(mesh);
    let edges = 0..topology.edge_count() as u32;
    let open = edges.filter(|&edge| topology.sides(edge).len() == 1);
    open.count()
}

/// Where the selected points are.
fn places(session: &Session) -> Vec<[f32; 3]> {
    let topology = Topology::of(mesh(session));
    let Elements::Points(points) = selected(session).turned_into(POINTS, &topology) else {
        unreachable!()
    };
    let points = points.iter();
    points
        .map(|&point| mesh(session).points()[point as usize])
        .collect()
}

#[test]
fn a_line_opens_and_the_side_that_is_pulled_moves() {
    let middle = [[0.0, -0.25, 0.0], [0.0, 0.0, 0.0], [0.0, 0.25, 0.0]];
    for x in [0.05, -0.05] {
        let mut session = sheet();
        let edges = line(mesh(&session), &middle);
        select(&mut session, edges);
        run(&mut session, rip([x, 0.0, 0.0]));
        // Three points twice, and a hole with four edges on each side: the ends open as well.
        assert_eq!(mesh(&session).point_count(), 28);
        assert_eq!(open_edges(mesh(&session)), 16 + 8);
        let moved = middle.map(|[_, y, z]| [x, y, z]);
        let found = places(&session);
        assert_eq!(found.len(), 3);
        assert!(
            moved
                .iter()
                .all(|place| found.iter().any(|it| near(it, place)))
        );
        assert_eq!(selected(&session).kind(), EDGES);
        // The faces on the other side have not changed.
        for place in middle {
            point_at(mesh(&session), place);
        }
        session.undo().unwrap().unwrap();
        assert_eq!(*mesh(&session), plane_grid(1.0, 4).unwrap());
    }
}

#[test]
fn a_single_edge_opens_at_both_ends() {
    let mut session = sheet();
    let edges = line(mesh(&session), &[[0.0, 0.0, 0.0], [0.0, 0.25, 0.0]]);
    select(&mut session, edges);
    assert_eq!(
        fails(&mut session, Command::SplitElements {}),
        CoreError::CannotSplit
    );
    run(&mut session, rip([0.0; 3]));
    assert_eq!(mesh(&session).point_count(), 27);
    assert_eq!(open_edges(mesh(&session)), 16 + 6);
    assert_eq!(selected(&session).len(), 1);

    // From rim to rim it falls into two parts.
    let mut session = sheet();
    let across = [-0.5, -0.25, 0.0, 0.25, 0.5].map(|x| [x, 0.0, 0.0]);
    let edges = line(mesh(&session), &across);
    select(&mut session, edges);
    run(&mut session, rip([0.0, -0.1, 0.0]));
    assert_eq!(mesh(&session).point_count(), 30);
    assert!(
        places(&session)
            .iter()
            .all(|[_, y, _]| (y + 0.1).abs() < 1e-6)
    );
}

#[test]
fn a_point_opens_towards_the_pull() {
    for (offset, faces) in [
        ([0.1, 0.0, 0.0], 2),
        ([-0.1, 0.0, 0.0], 2),
        ([0.0, 0.1, 0.0], 2),
        ([0.05, 0.05, 0.0], 1),
        // Upwards no face lies in the way: one of them is lifted at its corner.
        ([0.0, 0.0, 0.1], 1),
    ] {
        let mut session = sheet();
        select(&mut session, Elements::Points(vec![12]));
        run(&mut session, rip(offset));
        let after = mesh(&session);
        assert_eq!(after.point_count(), 26, "{offset:?}");
        assert!(near(&places(&session)[0], &offset));
        let topology = Topology::of(after);
        let Elements::Points(points) = selected(&session) else {
            unreachable!()
        };
        assert_eq!(topology.corners_at(points[0]).len(), faces, "{offset:?}");
        assert_eq!(open_edges(after), 16 + 4, "{offset:?}");
    }
    // At the rim one edge is enough.
    let mut session = sheet();
    let rim = point_at(mesh(&session), [0.0, -0.5, 0.0]);
    select(&mut session, Elements::Points(vec![rim]));
    run(&mut session, rip([0.1, 0.0, 0.0]));
    assert_eq!(open_edges(mesh(&session)), 16 + 2);

    // Two parts that touch each other at a point: one of them comes off.
    let mut session = edit(hourglass(), Transform::default());
    let topology = Topology::of(mesh(&session));
    let points = 0..mesh(&session).point_count() as u32;
    let waist = points.max_by_key(|&point| topology.corners_at(point).len());
    select(&mut session, Elements::Points(vec![waist.unwrap()]));
    let before = open_edges(mesh(&session));
    run(&mut session, rip([0.0, 0.0, 0.2]));
    assert_eq!(open_edges(mesh(&session)), before);
}

#[test]
fn faces_come_off_as_they_are() {
    let mut session = edit(cube(1.0).unwrap(), crooked());
    let up = |place: [f32; 3]| [place[0], place[1], place[2] + 0.5];
    select(&mut session, Elements::Faces(vec![1]));
    let before = places(&session).map_all(|place| up(crooked().apply(place)));
    run(&mut session, rip([0.0, 0.0, 0.5]));
    assert_eq!(counts(mesh(&session)), (12, 16, 6));
    let after = places(&session).map_all(|place| crooked().apply(place));
    assert!(
        before
            .iter()
            .all(|place| after.iter().any(|it| near(it, place)))
    );

    // The points inside of the selection go along.
    let mut session = sheet();
    select(&mut session, Elements::Faces(vec![5, 6, 9, 10]));
    run(&mut session, rip([0.0, 0.0, 0.5]));
    assert_eq!(mesh(&session).point_count(), 25 + 8);
    assert_eq!(places(&session).iter().filter(|it| it[2] == 0.5).count(), 9);
}

#[test]
fn a_line_goes_on_within_its_own_part() {
    // Straight ahead of this edge is one of the other cube, which only touches its end.
    let mut session = edit(hourglass(), Transform::default());
    let edges = line(mesh(&session), &[[0.5, 0.5, 0.0], [0.5, 0.5, 1.0]]);
    select(&mut session, edges);
    run(&mut session, rip([0.0, 0.2, 0.0]));
    let after = Topology::of(mesh(&session));
    let waist = after.corners_at(point_at(mesh(&session), [0.5, 0.5, 1.0]));
    // The other cube stays in place with all its three faces there.
    assert!(
        waist
            .iter()
            .filter(|&&corner| after.face(corner) > 5)
            .count()
            == 3
    );
    assert_eq!(selected(&session).len(), 1);
}

#[test]
fn what_lies_between_two_openings_is_selected_too() {
    // Two upright edges side by side: both openings go on along the upper rim, and at one of the
    // points only the lid between them goes up.
    let mut session = edit(cylinder(), Transform::default());
    let upright = |point: u32| [point, point + 12];
    select(&mut session, Elements::Edges(vec![upright(4), upright(5)]));
    run(&mut session, rip([0.0, 0.0, 0.2]));
    let is_lifted = |place: &&[f32; 3]| place[2] > 1.1;
    let lifted = mesh(&session).points().iter().filter(is_lifted).count();
    assert_eq!(lifted, 2);
    assert_eq!(places(&session).iter().filter(is_lifted).count(), 2);
}

trait MapAll {
    fn map_all(self, change: impl Fn([f32; 3]) -> [f32; 3]) -> Self;
}

impl MapAll for Vec<[f32; 3]> {
    fn map_all(self, change: impl Fn([f32; 3]) -> [f32; 3]) -> Self {
        self.into_iter().map(change).collect()
    }
}

#[test]
fn what_cannot_open_is_refused() {
    let mut session = sheet();
    let pull = rip([0.1, 0.0, 0.0]);
    assert_eq!(fails(&mut session, pull.clone()), CoreError::NoElements);
    // A corner of the sheet belongs to one face only.
    select(&mut session, Elements::Points(vec![0]));
    assert_eq!(fails(&mut session, pull.clone()), CoreError::CannotRip);
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, Command::SelectKind { kind: FACES });
    assert_eq!(fails(&mut session, pull.clone()), CoreError::CannotRip);
    run(&mut session, Command::SetMirror { on: true });
    assert_eq!(fails(&mut session, pull.clone()), CoreError::NotWithMirror);
    let mut session = edit(three_at_one_edge(), Transform::default());
    select(&mut session, Elements::Points(vec![0]));
    let crowded = Topology::of(mesh(&session)).edges_at(0).len() > 3;
    if crowded {
        assert_eq!(fails(&mut session, pull), CoreError::CannotRip);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(200), failure_persistence: None, ..Default::default() })]

    /// No face is lost or bent out of its outline: without a pull nothing can be seen, and with
    /// one only what is selected afterwards is somewhere else.
    #[test]
    fn faces_keep_their_places(
        which in 0..5_usize,
        kind in prop_oneof![Just(POINTS), Just(EDGES), Just(FACES)],
        picks in prop::collection::vec(any::<prop::sample::Index>(), 1..6),
        offset in prop_oneof![Just([0.0; 3]), prop::array::uniform3(-0.3_f32..0.3)],
    ) {
        let shapes = [
            cube(1.0).unwrap(),
            plane_grid(1.0, 4).unwrap(),
            cylinder(),
            hourglass(),
            three_at_one_edge(),
        ];
        let before = shapes[which].clone();
        let mut session = edit(before.clone(), Transform::default());
        select(&mut session, choose(&before, kind, &picks).unwrap());
        if session.execute(rip(offset)).is_ok() {
            check(session.document());
            let after = mesh(&session);
            prop_assert_eq!(after.face_count(), before.face_count());
            prop_assert!(after.point_count() > before.point_count());
            let topology = Topology::of(after);
            let moved = selected(&session).turned_into(POINTS, &topology);
            let Elements::Points(moved) = moved else { unreachable!() };
            for (old, new) in before.faces().zip(after.faces()) {
                prop_assert_eq!(old.len(), new.len());
                for (&old, &new) in old.iter().zip(new) {
                    let (old, new) = (before.points()[old as usize], (new, after.points()[new as usize]));
                    let shifted = std::array::from_fn(|axis| old[axis] + offset[axis]);
                    let has_moved = near(&new.1, &shifted) && moved.binary_search(&new.0).is_ok();
                    prop_assert!(near(&old, &new.1) || has_moved, "{:?} {:?} {:?} {:?}", old, new, moved, selected(&session));
                }
            }
        }
    }
}

#[test]
fn lines_around_a_body_open_the_same_way_whatever_their_numbers_are() {
    // The same surface lies on both sides of these lines.
    let whole = cube(1.0).unwrap();
    let points = (1_u32..).zip(whole.points());
    let uneven = points.map(|(number, place)| {
        let mut bits = number;
        place.map(|value| {
            bits = bits.wrapping_mul(0x9e37_79b9) ^ (bits >> 7);
            value + (bits >> 24) as f32 * 1e-4
        })
    });
    let uneven = whole.with_points(uneven.collect()).unwrap();
    let lines = [[0, 3], [2, 3], [2, 6], [4, 5], [4, 7]];
    let lines = lines.map(|line| line.map(|point: usize| uneven.points()[point]));
    let ways = [
        [0.3, 0.0, 0.0],
        [-0.1, 0.2, 0.1],
        [0.0, 0.1, -0.3],
        [0.0; 3],
    ];
    for way in ways {
        let torn = |seed: u32| {
            let mut session = edit(renumbered(&uneven, seed), Transform::default());
            let lines = lines.map(|line| line.map(|place| point_at(mesh(&session), place)));
            select(&mut session, Elements::Edges(lines.to_vec()).tidied());
            run(&mut session, rip(way));
            looks(mesh(&session))
        };
        for seed in 1..24 {
            assert_eq!(torn(seed), torn(0), "{way:?} {seed}");
        }
    }
}
