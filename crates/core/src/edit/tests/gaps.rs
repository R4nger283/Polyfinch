//! Bridges, grids inside an outline and the tools that clean up.

use super::*;

fn bridge(cuts: u32, twist: i32) -> Command {
    Command::BridgeEdges { cuts, twist }
}

fn start(mesh: MeshData, kind: ElementKind) -> Session {
    let mut session = edit(mesh, Transform::default());
    run(&mut session, Command::SelectKind { kind });
    session
}

fn moved(mesh: &MeshData, by: [f32; 3]) -> MeshData {
    let points = mesh.points().iter();
    let points = points.map(|&[x, y, z]| [x + by[0], y + by[1], z + by[2]]);
    mesh.with_points(points.collect()).unwrap()
}

/// Only edges: a regular outline at this height.
fn hoop(sides: u32, radius: f32, z: f32, turn: f32) -> MeshData {
    let points = (0..sides).map(|step| {
        let angle = turn + step as f32 * std::f32::consts::TAU / sides as f32;
        [radius * angle.cos(), radius * angle.sin(), z]
    });
    let mesh = MeshData::new(points.collect(), vec![0], vec![]).unwrap();
    let edges = (0..sides).map(|step| [step, (step + 1) % sides]);
    mesh.with_loose_edges(edges.collect()).unwrap()
}

fn all(session: &mut Session) {
    run(session, Command::SelectBy { by: SelectBy::All });
}

#[test]
fn a_bridge_makes_a_tunnel_through_a_body() {
    for (cuts, transform) in [(0, Transform::default()), (3, crooked())] {
        let mut session = edit(cube(1.0).unwrap(), transform);
        select(&mut session, Elements::Faces(vec![0, 1]));
        run(&mut session, inset(0.1));
        let whole = volume(mesh(&session));
        run(&mut session, bridge(cuts, 0));
        assert!(is_closed(mesh(&session)));
        assert_eq!(selected(&session).len(), 4 * (cuts as usize + 1));
        assert!(volume(mesh(&session)) < 0.9 * whole);
        // One way round through the hole: as many edges as points and faces.
        let (points, edges, faces) = counts(mesh(&session));
        assert_eq!(points + faces, edges);
    }
}

#[test]
fn a_bridge_past_a_single_face_opens_a_slot() {
    // Between the two sides lies a third one, which the bridge would only cover from behind.
    let tube = Shape::Cylinder {
        radius: 0.5,
        height: 1.0,
        segments: 8,
    };
    let tube = tube.mesh().unwrap();
    let topology = Topology::of(&tube);
    let touch = |a: u32, b: u32| {
        let mut points = topology.points(a).iter();
        points.any(|point| topology.points(b).contains(point))
    };
    assert!(touch(1, 2) && touch(2, 3) && !touch(1, 3));
    for cuts in [0, 2] {
        let mut session = edit(tube.clone(), Transform::default());
        select(&mut session, Elements::Faces(vec![1, 3]));
        run(&mut session, bridge(cuts, 0));
        assert!(is_closed(mesh(&session)));
        assert_eq!(selected(&session).len(), 3 * (cuts as usize + 1));
        assert_eq!(mesh(&session).face_count(), 7 + 3 * (cuts as usize + 1));
        assert!(volume(mesh(&session)) < 0.95 * volume(&tube));
    }
}

#[test]
fn a_bridge_leaves_no_hole_beside_a_face_with_the_same_corners() {
    // Two cubes that share an edge. Where the bridge crosses the bottom from corner to corner, one
    // of its faces has the corners of the bottom, but goes around them in another order.
    let both = touching_cubes();
    assert!(is_whole(&both));
    let back = 4;
    for (face, twist) in [6, 8]
        .into_iter()
        .flat_map(|face| (0..4).map(move |it| (face, it)))
    {
        let mut session = edit(both.clone(), Transform::default());
        select(&mut session, Elements::Faces(vec![back, face]));
        run(&mut session, bridge(0, twist));
        assert!(is_whole(mesh(&session)), "{face} {twist}");
    }
}

#[test]
fn a_bridge_joins_two_bodies() {
    let two = together(&[
        cube(1.0).unwrap(),
        moved(&cube(1.0).unwrap(), [0.0, 0.0, 3.0]),
    ]);
    let up = |z: f32| {
        let is_flat = |face: &[u32]| {
            face.iter()
                .all(|&point| two.points()[point as usize][2] == z)
        };
        two.faces().position(is_flat).unwrap() as u32
    };
    let (top, bottom) = (up(1.0), up(3.0));
    let mut session = edit(two, Transform::default());
    select(&mut session, Elements::Faces(vec![top, bottom]));
    run(&mut session, bridge(0, 0));
    assert!(is_closed(mesh(&session)));
    assert_eq!(counts(mesh(&session)), (16, 28, 14));
    assert_near(volume(mesh(&session)), 4.0);

    // Turned by a quarter it is still closed, but narrower in the middle.
    let turned = Command::BridgeEdges { cuts: 0, twist: 1 };
    session.adjust_last(turned).unwrap();
    check(session.document());
    assert!(is_closed(mesh(&session)));
    assert!(volume(mesh(&session)) < 3.9);
}

#[test]
fn a_gap_in_a_sheet_is_closed_without_a_seam() {
    // Three by three with the middle column taken out.
    let mut session = edit(plane_grid(3.0, 3).unwrap(), Transform::default());
    let is_middle = |face: &[u32]| {
        let points = mesh(&session).points();
        let sum: f32 = face.iter().map(|&point| points[point as usize][0]).sum();
        sum.abs() < 0.1
    };
    let middle: Vec<_> = mesh(&session).faces().map(is_middle).collect();
    let middle = (0..9).filter(|&face| middle[face as usize]);
    let middle = Elements::Faces(middle.collect());
    select(&mut session, middle);
    run(&mut session, Command::DeleteElements {});
    run(&mut session, Command::SelectKind { kind: EDGES });
    let rims: Vec<_> = {
        let mesh = mesh(&session);
        let topology = Topology::of(mesh);
        let is_rim = |edge: &[u32; 2]| {
            let [a, b] = edge.map(|point| mesh.points()[point as usize]);
            let number = topology.edge_between(edge[0], edge[1]).unwrap();
            a[0] == b[0] && a[0].abs() < 1.0 && topology.sides(number).len() == 1
        };
        topology.edges().iter().copied().filter(is_rim).collect()
    };
    assert_eq!(rims.len(), 6);
    select(&mut session, Elements::Edges(rims));
    run(&mut session, bridge(0, 0));
    let sheet = plane_grid(3.0, 3).unwrap();
    assert_eq!(counts(mesh(&session)), counts(&sheet));
    // All of it faces up.
    let topology = Topology::of(mesh(&session));
    let open = (0..topology.edge_count() as u32).filter(|&edge| topology.sides(edge).len() == 1);
    assert_eq!(open.count(), 12);
    run(&mut session, Command::SelectKind { kind: FACES });
    assert_eq!(
        fails(&mut session, Command::FixFacing {}),
        CoreError::NothingChanges
    );
}

#[test]
fn a_bridge_along_edges_that_exist_stays_joined_to_them() {
    // A box without two walls that meet nowhere: the bridge closes them again.
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, Command::DeleteElements {});
    run(&mut session, Command::SelectKind { kind: EDGES });
    select(&mut session, Elements::Edges(vec![[4, 5], [6, 7]]));
    run(&mut session, bridge(2, 0));
    assert!(is_closed(mesh(&session)));
    assert_near(volume(mesh(&session)), 1.0);
    // The walls beside the bridge have its new points in their upper edges.
    let mut corners: Vec<_> = mesh(&session).faces().map(<[u32]>::len).collect();
    corners.sort_unstable();
    assert_eq!(corners, [4, 4, 4, 4, 4, 4, 6, 6]);
}

#[test]
fn hoops_of_wire_become_a_tube_that_faces_outwards() {
    for (sides, others, turn) in [(4, 4, 0.0), (32, 32, 0.05), (32, 12, 0.3), (3, 50, 1.0)] {
        let wire = together(&[hoop(sides, 1.0, 0.0, 0.0), hoop(others, 0.8, 2.0, turn)]);
        let mut session = start(wire, EDGES);
        all(&mut session);
        run(&mut session, bridge(1, 0));
        let count = (sides.max(others)) as usize;
        assert!(selected(&session).len() >= 2 * count);
        run(&mut session, Command::CloseHoles { most_edges: 0 });
        assert!(is_closed(mesh(&session)));
        assert!(volume(mesh(&session)) > 2.0, "{sides} {others}");
    }
    // One around the other makes a flat ring that faces up.
    let wire = together(&[hoop(8, 1.0, 0.0, 0.0), hoop(8, 0.5, 0.0, 0.0)]);
    let mut session = start(wire, EDGES);
    all(&mut session);
    run(&mut session, bridge(0, 0));
    let normals = mesh(&session).faces().map(|face| {
        let place = |&point: &u32| space::exact(mesh(&session).points()[point as usize]);
        space::area_normal(&face.iter().map(place).collect::<Vec<_>>()).z
    });
    assert!(normals.into_iter().all(|z| z > 0.0));
}

#[test]
fn a_bridge_needs_two_lines_that_go_together() {
    let mut session = edit_cube();
    let error = fails(&mut session, bridge(0, 0));
    assert_eq!(error, CoreError::CannotBridge);
    // Straight through a cube there is no room: the walls are there already.
    select(&mut session, Elements::Faces(vec![0, 1]));
    for cuts in [0, 2] {
        let error = fails(&mut session, bridge(cuts, 0));
        assert_eq!(error, CoreError::CannotBridge);
    }
    let too_many = CoreError::CutsOutOfRange { max: 100 };
    assert_eq!(fails(&mut session, bridge(101, 0)), too_many);
    // Neighbours have one rim around both.
    select(&mut session, Elements::Faces(vec![1, 2]));
    assert_eq!(fails(&mut session, bridge(0, 0)), CoreError::CannotBridge);
    // One closed, one open.
    let wire = together(&[hoop(4, 1.0, 0.0, 0.0), hoop(4, 1.0, 1.0, 0.0)]);
    let mut session = start(wire, EDGES);
    select(
        &mut session,
        Elements::Edges(vec![[0, 1], [1, 2], [2, 3], [0, 3], [4, 5]]),
    );
    assert_eq!(fails(&mut session, bridge(0, 0)), CoreError::CannotBridge);
}

#[test]
fn an_outline_is_filled_with_a_grid() {
    let grid = Command::FillGap { grid: true };
    for (sides, faces) in [(4, 1), (6, 2), (8, 4), (32, 64)] {
        let mut session = start(hoop(sides, 1.0, 0.0, 0.0), EDGES);
        all(&mut session);
        run(&mut session, grid.clone());
        assert_eq!(mesh(&session).face_count(), faces, "{sides}");
        assert!(mesh(&session).faces().all(|face| face.len() == 4));
        // Nothing sticks out, and all of it lies in the plane.
        for point in mesh(&session).points() {
            assert!(point[2].abs() < 1e-6 && point[0].hypot(point[1]) < 1.0 + 1e-6);
        }
        let rims = Topology::of(mesh(&session));
        let open = (0..rims.edge_count() as u32).filter(|&edge| rims.sides(edge).len() == 1);
        assert_eq!(open.count(), sides as usize);
    }
    let mut session = start(hoop(7, 1.0, 0.0, 0.0), EDGES);
    all(&mut session);
    assert_eq!(fails(&mut session, grid), CoreError::NeedsEvenLine);
}

#[test]
fn the_corners_of_a_grid_are_those_of_its_outline() {
    // The rim of a box that is cut five by two: the grid runs from side to side.
    let mut session = edit(plane_grid(1.0, 1).unwrap(), Transform::default());
    run(&mut session, Command::SelectKind { kind: EDGES });
    let mesh_edges = |session: &Session| Topology::of(mesh(session)).edges().to_vec();
    let along = |session: &Session, axis: usize| -> Vec<[u32; 2]> {
        let points = mesh(session).points();
        let is_along =
            |edge: &[u32; 2]| points[edge[0] as usize][axis] != points[edge[1] as usize][axis];
        mesh_edges(session).into_iter().filter(is_along).collect()
    };
    let wide = Elements::Edges(along(&session, 0));
    select(&mut session, wide);
    run(&mut session, Command::SubdivideElements { cuts: 4 });
    let has_corners = |mesh: &MeshData| {
        let points = mesh.points().iter();
        points
            .filter(|p| p[0].abs() == 0.5 && p[1].abs() == 0.5)
            .count()
    };
    assert_eq!(has_corners(mesh(&session)), 4);
    let outline = mesh_edges(&session);
    run(&mut session, Command::SelectKind { kind: FACES });
    let faces = Elements::Faces((0..mesh(&session).face_count() as u32).collect());
    select(&mut session, faces);
    let is_rim = {
        let topology = Topology::of(mesh(&session));
        let is_rim = |edge: &[u32; 2]| {
            let edge = topology.edge_between(edge[0], edge[1]).unwrap();
            topology.sides(edge).len() == 1
        };
        outline.into_iter().filter(is_rim).collect::<Vec<_>>()
    };
    let points = mesh(&session).points().to_vec();
    let wire = MeshData::new(points, vec![0], vec![]).unwrap();
    let wire = wire.with_loose_edges(is_rim).unwrap();
    let mut session = start(wire, EDGES);
    all(&mut session);
    run(&mut session, Command::FillGap { grid: true });
    assert_eq!(mesh(&session).face_count(), 5);
    let place = |&point: &u32| space::exact(mesh(&session).points()[point as usize]);
    for face in mesh(&session).faces() {
        let corners: Vec<_> = face.iter().map(place).collect();
        assert_near(space::area_normal(&corners).z, 0.4);
    }
}

#[test]
fn points_at_the_same_place_become_one() {
    // Every face of a cube with corners of its own, as many files bring them.
    let whole = cube(1.0).unwrap();
    let corners = whole.corners().iter();
    let points: Vec<_> = corners
        .map(|&point| whole.points()[point as usize])
        .collect();
    let loose = MeshData::new(points, whole.face_starts().to_vec(), (0..24).collect()).unwrap();
    for transform in [Transform::default(), crooked()] {
        let mut session = edit(loose.clone(), transform);
        run(&mut session, Command::MergeNearPoints { distance: 1e-4 });
        assert_eq!(counts(mesh(&session)), (8, 12, 6));
        assert!(is_closed(mesh(&session)));
        let again = Command::MergeNearPoints { distance: 1e-4 };
        assert_eq!(fails(&mut session, again), CoreError::NothingChanges);
    }
    // The distance is real: 10 cm in an object ten times as large.
    let large = Transform {
        scale: [10.0; 3],
        ..Transform::default()
    };
    let strip = plane_grid(0.1, 4).unwrap();
    for (distance, is_far) in [(0.24, false), (0.26, true)] {
        let mut session = edit(strip.clone(), large);
        let result = session.execute(Command::MergeNearPoints { distance });
        assert_eq!(result.is_ok(), is_far, "{distance}");
        check(session.document());
        assert_eq!(mesh(&session).point_count() < 25, is_far);
    }
}

#[test]
fn merging_near_points_begins_with_the_selected_ones() {
    let two = together(&[
        cube(1.0).unwrap(),
        moved(&cube(1.0).unwrap(), [1.0005, 0.0, 0.0]),
    ]);
    let near = Command::MergeNearPoints { distance: 0.001 };
    let mut session = start(two, POINTS);
    run(&mut session, near.clone());
    assert_eq!(mesh(&session).point_count(), 12);
    assert_eq!(selected(&session).len(), 4);
    session.undo().unwrap().unwrap();
    let pair: Vec<_> = {
        let points = mesh(&session).points();
        let is_low = |point: &u32| {
            let [x, y, z] = points[*point as usize];
            (x - 0.5).abs() < 0.01 && y < 0.0 && z < 0.5
        };
        (0..16).filter(is_low).collect()
    };
    select(&mut session, Elements::Points(pair));
    run(&mut session, near);
    assert_eq!(mesh(&session).point_count(), 15);
    for distance in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let error = fails(&mut session, Command::MergeNearPoints { distance });
        assert_eq!(error.report().code, "shape.sizeOutOfRange");
    }
    let error = fails(&mut session, Command::MergeNearPoints { distance: 100.0 });
    assert_eq!(error, CoreError::NothingLeft);
}

#[test]
fn loose_parts_are_swept_away() {
    let mut session = edit(with_loose_parts(), Transform::default());
    run(&mut session, Command::DeleteLoose {});
    let left = mesh(&session);
    assert!(left.loose_edges().is_empty());
    let topology = Topology::of(left);
    assert!((0..left.point_count() as u32).all(|point| !topology.corners_at(point).is_empty()));
    let error = fails(&mut session, Command::DeleteLoose {});
    assert_eq!(error, CoreError::NothingChanges);
    let mut session = edit(hoop(4, 1.0, 0.0, 0.0), Transform::default());
    let error = fails(&mut session, Command::DeleteLoose {});
    assert_eq!(error, CoreError::NothingLeft);
}

#[test]
fn holes_are_closed_but_a_sheet_stays_a_sheet() {
    let close = |most_edges| Command::CloseHoles { most_edges };
    // A tube without its caps, and one of them only if larger holes stay open.
    let mut session = edit(cylinder(), Transform::default());
    let caps = mesh(&session).faces().enumerate();
    let caps = caps.filter(|(_, face)| face.len() > 4);
    let caps = Elements::Faces(caps.map(|(face, _)| face as u32).collect());
    let sides = mesh(&session).point_count() as u32 / 2;
    select(&mut session, caps);
    let before = volume(mesh(&session));
    run(&mut session, Command::DeleteElements {});
    let error = fails(&mut session, close(sides - 1));
    assert_eq!(error, CoreError::NoHoles);
    run(&mut session, close(sides));
    assert!(is_closed(mesh(&session)));
    assert_near(volume(mesh(&session)), before);
    assert_eq!(selected(&session).len(), 2);
    assert_eq!(fails(&mut session, close(0)), CoreError::NoHoles);

    let mut session = edit(plane_grid(3.0, 3).unwrap(), Transform::default());
    assert_eq!(fails(&mut session, close(0)), CoreError::NoHoles);
    // The face in the middle is a hole in the sheet, its rim still is none.
    select(&mut session, Elements::Faces(vec![4]));
    run(&mut session, Command::DeleteElements {});
    run(&mut session, close(0));
    assert_eq!(mesh(&session).face_count(), 9);
}

#[test]
fn only_the_selected_hole_is_closed() {
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![0, 1]));
    run(&mut session, Command::DeleteElements {});
    run(&mut session, Command::SelectKind { kind: EDGES });
    let edge = Topology::of(mesh(&session)).edges()[0];
    select(&mut session, Elements::Edges(vec![edge]));
    run(&mut session, Command::CloseHoles { most_edges: 0 });
    assert_eq!(mesh(&session).face_count(), 5);
    // Now something is selected that has no hole beside it: the other one is found anyway.
    run(&mut session, Command::CloseHoles { most_edges: 0 });
    assert!(is_closed(mesh(&session)));
}

#[test]
fn flat_places_become_one_face_again() {
    let flat = |angle| Command::DissolveFlat { angle };
    for transform in [Transform::default(), crooked()] {
        let mut session = edit(cube(1.0).unwrap(), transform);
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        run(&mut session, Command::SubdivideElements { cuts: 3 });
        assert_eq!(mesh(&session).face_count(), 96);
        run(&mut session, flat(0.0));
        assert_eq!(counts(mesh(&session)), (8, 12, 6));
        assert_near(volume(mesh(&session)), 1.0);
        assert_eq!(fails(&mut session, flat(0.0)), CoreError::NothingChanges);
    }
    // Only what is selected, if there is something to do.
    let mut session = edit_cube();
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, Command::SubdivideElements { cuts: 1 });
    select(&mut session, Elements::Faces(vec![0, 1, 2, 3]));
    run(&mut session, flat(0.0));
    assert_eq!(mesh(&session).face_count(), 21);
    for angle in [-0.1, 2.0, f32::NAN] {
        let error = fails(&mut session, flat(angle));
        assert_eq!(error, CoreError::AngleOutOfRange);
    }
}

#[test]
fn many_small_bends_are_not_taken_for_a_straight_line() {
    // 90 sides bend by 4 degrees each; 5 degrees would allow every single one of them.
    let mut session = start(hoop(90, 1.0, 0.0, 0.0), EDGES);
    run(&mut session, Command::DissolveFlat { angle: 0.0873 });
    let left = mesh(&session).point_count();
    assert!((40..90).contains(&left), "{left}");
}

#[test]
fn a_frame_around_a_hole_does_not_become_one_face() {
    let mut session = edit(plane_grid(5.0, 5).unwrap(), Transform::default());
    select(&mut session, Elements::Faces(vec![12]));
    run(&mut session, Command::DeleteElements {});
    run(&mut session, Command::DissolveFlat { angle: 0.0 });
    let left = mesh(&session);
    assert!(
        (2..=4).contains(&left.face_count()),
        "{}",
        left.face_count()
    );
    let place = |&point: &u32| space::exact(left.points()[point as usize]);
    let area = |face: &[u32]| space::area_normal(&face.iter().map(place).collect::<Vec<_>>()).z;
    assert_near(left.faces().map(area).sum::<f64>(), 48.0);
}
