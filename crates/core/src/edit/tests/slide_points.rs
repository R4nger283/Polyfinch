//! Single points that slide along their edges.

use super::*;
use crate::edit::mirror::Mirror;

fn slide(direction: [f32; 3], amount: f32) -> Command {
    Command::SlidePoints { direction, amount }
}

fn point_at(mesh: &MeshData, place: [f32; 3]) -> u32 {
    let near = |it: &[f32; 3]| (0..3).all(|axis| (it[axis] - place[axis]).abs() < 1e-5);
    mesh.points().iter().position(near).unwrap() as u32
}

fn pick(session: &mut Session, places: &[[f32; 3]]) {
    let points = places.iter().map(|&place| point_at(mesh(session), place));
    let points = points.collect();
    select(session, Elements::Points(points));
}

fn has(session: &Session, place: [f32; 3]) -> bool {
    let near = |it: &[f32; 3]| (0..3).all(|axis| (it[axis] - place[axis]).abs() < 1e-5);
    mesh(session).points().iter().any(near)
}

#[test]
fn a_point_goes_along_the_edge_that_is_meant() {
    let mut session = edit_cube();
    pick(&mut session, &[[0.5, -0.5, 1.0]]);
    // Only roughly down: the way is that of the edge.
    run(&mut session, slide([-0.3, 0.4, -5.0], 0.25));
    assert!(has(&session, [0.5, -0.5, 0.75]));
    run(&mut session, slide([-1.0, 0.2, 0.0], 1.0));
    assert!(has(&session, [-0.5, -0.5, 1.0]));
    assert_eq!(selected(&session).len(), 1);
    session.undo().unwrap().unwrap();
    session.undo().unwrap().unwrap();
    assert_eq!(*mesh(&session), cube(1.0).unwrap());

    // Directions are those of the world, also in an object that is stretched and turned.
    let mut session = edit(cube(1.0).unwrap(), crooked());
    pick(&mut session, &[[0.5, -0.5, 1.0]]);
    let ends = [[0.5, -0.5, 1.0], [0.5, -0.5, 0.0]].map(|it| crooked().apply(it));
    let down = std::array::from_fn(|axis| ends[1][axis] - ends[0][axis]);
    run(&mut session, slide(down, 0.5));
    assert!(has(&session, [0.5, -0.5, 0.5]));
}

#[test]
fn several_points_go_side_by_side() {
    let mut session = edit(plane_grid(1.0, 4).unwrap(), Transform::default());
    pick(
        &mut session,
        &[[0.0, 0.0, 0.0], [0.25, 0.25, 0.0], [0.5, -0.25, 0.0]],
    );
    run(&mut session, slide([1.0, 0.0, 0.0], 0.5));
    assert!(has(&session, [0.125, 0.0, 0.0]) && has(&session, [0.375, 0.25, 0.0]));
    // Nothing leads out over the rim.
    assert!(has(&session, [0.5, -0.25, 0.0]));
    // The same way once more with another point.
    pick(&mut session, &[[-0.25, 0.0, 0.0]]);
    session.repeat_last().unwrap();
    assert!(has(&session, [-0.0625, 0.0, 0.0]));

    let mut session = edit(with_loose_parts(), Transform::default());
    pick(&mut session, &[[2.0, 1.0, 0.0], [5.0; 3]]);
    run(&mut session, slide([1.0, 0.0, 0.0], 0.5));
    assert!(has(&session, [2.5, 1.0, 0.0]) && has(&session, [5.0; 3]));
}

#[test]
fn what_cannot_slide_stays() {
    let mut session = edit_cube();
    let along = [1.0, 0.0, 0.0];
    assert_eq!(
        fails(&mut session, slide(along, 0.5)),
        CoreError::NoElements
    );
    pick(&mut session, &[[0.5, -0.5, 1.0]]);
    let range = CoreError::ValueOutOfRange { min: 0.0, max: 1.0 };
    for amount in [-0.1, 1.1, f32::NAN] {
        assert_eq!(fails(&mut session, slide(along, amount)), range);
    }
    assert_eq!(
        fails(&mut session, slide([0.0; 3], 0.5)),
        CoreError::NoDirection
    );
    // Away from the cube there is no edge.
    for command in [
        slide(along, 0.5),
        slide([-1.0, 0.0, 0.0], 0.0),
        slide([f32::NAN, 0.0, 0.0], 0.5),
    ] {
        session.execute(command).unwrap_err();
    }
    let mut session = edit(with_loose_parts(), Transform::default());
    pick(&mut session, &[[5.0; 3]]);
    assert_eq!(
        fails(&mut session, slide(along, 0.5)),
        CoreError::CannotSlide
    );
    assert_eq!(session.document().point_rails([5.0; 3]), Ok(None));
}

#[test]
fn the_window_learns_where_a_point_can_go() {
    let mut session = edit(cube(1.0).unwrap(), crooked());
    assert_eq!(session.document().point_rails([0.0; 3]), Ok(None));
    pick(&mut session, &[[0.5, -0.5, 1.0], [-0.5, 0.5, 0.0]]);
    let near = crooked().apply([0.4, -0.5, 1.0]).map(f64::from);
    let rails = session.document().point_rails(near).unwrap().unwrap();
    let is_at = |place: [f64; 3], own: [f32; 3]| {
        let own = crooked().apply(own);
        (0..3).all(|axis| (place[axis] - f64::from(own[axis])).abs() < 1e-5)
    };
    assert!(is_at(rails.from, [0.5, -0.5, 1.0]));
    assert_eq!(rails.ends.len(), 3);
    for end in [[-0.5, -0.5, 1.0], [0.5, 0.5, 1.0], [0.5, -0.5, 0.0]] {
        assert!(rails.ends.iter().any(|&it| is_at(it, end)));
    }
    // Two ends of an edge are a line, and slide as one.
    pick(&mut session, &[[0.5, -0.5, 1.0], [-0.5, -0.5, 1.0]]);
    assert_eq!(session.document().point_rails(near), Ok(None));
    assert!(session.document().slide_rail(near).unwrap().is_some());
}

#[test]
fn points_slide_on_both_sides_of_a_mirror() {
    let sheet = || edit(plane_grid(1.0, 4).unwrap(), Transform::default());
    let mut session = sheet();
    run(&mut session, Command::SetMirror { on: true });
    pick(&mut session, &[[0.25, 0.25, 0.0]]);
    run(&mut session, slide([1.0, 0.0, 0.0], 0.5));
    assert!(has(&session, [0.375, 0.25, 0.0]) && has(&session, [-0.375, 0.25, 0.0]));

    // A point in the mirror only goes along it.
    let mut session = sheet();
    run(&mut session, Command::SetMirror { on: true });
    pick(&mut session, &[[0.0; 3]]);
    let rails = session.document().point_rails([0.0; 3]).unwrap().unwrap();
    assert_eq!(rails.ends.len(), 2);
    assert!(rails.ends.iter().all(|end| end[0] == 0.0));
    run(&mut session, slide([1.0, 0.3, 0.0], 0.5));
    assert!(has(&session, [0.0, 0.125, 0.0]));

    // An edge that runs through the mirror ends there for both.
    let mut session = edit_cube();
    run(&mut session, Command::SetMirror { on: true });
    pick(&mut session, &[[0.5, -0.5, 1.0]]);
    run(&mut session, slide([-1.0, 0.0, 0.0], 0.25));
    assert!(has(&session, [0.25, -0.5, 1.0]) && has(&session, [-0.25, -0.5, 1.0]));
    run(&mut session, slide([-1.0, 0.0, 0.0], 1.0));
    let middle = mesh(&session).points().iter().filter(|it| it[0] == 0.0);
    assert_eq!(middle.count(), 2);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(200), failure_persistence: None, ..Default::default() })]

    /// Only what is selected moves, never farther than the longest edge, and with a mirror both
    /// sides do the same.
    #[test]
    fn points_stay_on_their_edges(
        which in 0..4_usize,
        picks in prop::collection::vec(any::<prop::sample::Index>(), 1..6),
        direction in prop::array::uniform3(-1.0_f32..1.0),
        amount in 0.01_f32..1.0,
        mirror in any::<bool>(),
    ) {
        let shapes = [
            cube(1.0).unwrap(),
            plane_grid(1.0, 4).unwrap(),
            Shape::Cylinder { radius: 0.5, height: 1.0, segments: 8 }.mesh().unwrap(),
            Shape::Sphere { radius: 0.5, segments: 8, rings: 4 }.mesh().unwrap(),
        ];
        let before = shapes[which].clone();
        let mut session = edit(before.clone(), Transform::default());
        if mirror {
            run(&mut session, Command::SetMirror { on: true });
        }
        select(&mut session, choose(&before, POINTS, &picks).unwrap());
        let topology = Topology::of(&before);
        let marked = match mirror {
            true => Mirror::of(&topology).both(selected(&session)),
            false => selected(&session).clone(),
        };
        if session.execute(slide(direction, amount)).is_ok() {
            check(session.document());
            let after = mesh(&session);
            prop_assert_eq!(after.corners(), before.corners());
            let Elements::Points(marked) = marked else { unreachable!() };
            let place = |mesh: &MeshData, point: u32| space::exact(mesh.points()[point as usize]);
            for point in 0..before.point_count() as u32 {
                let moved = place(after, point) - place(&before, point);
                let longest = topology.edges_at(point).iter().map(|&edge| {
                    let [a, b] = topology.ends(edge);
                    place(&before, a).distance(place(&before, b))
                });
                let longest = longest.fold(0.0, f64::max);
                prop_assert!(moved.length() <= longest + 1e-6);
                prop_assert!(moved.length() == 0.0 || marked.binary_search(&point).is_ok());
            }
            if mirror {
                for &[x, y, z] in after.points() {
                    let is_image = |it: &[f32; 3]| {
                        [it[0] + x, it[1] - y, it[2] - z].iter().all(|away| away.abs() < 1e-4)
                    };
                    prop_assert!(after.points().iter().any(is_image));
                }
            }
        }
    }
}
