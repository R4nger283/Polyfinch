//! Cutting with a plane, and making an object symmetric.

use super::*;

fn bisect(place: [f32; 3], direction: [f32; 3], keep: BisectKeep, close: bool) -> Command {
    Command::Bisect {
        place,
        direction,
        keep,
        close,
    }
}

fn symmetrize(axis: Axis, keep: AxisSide) -> Command {
    Command::Symmetrize { axis, keep }
}

/// The area of all faces, as large as it is in the world.
fn surface(mesh: &MeshData, transform: Transform) -> f64 {
    let space = Space::of(transform);
    let face = |face: &[u32]| {
        let places = face
            .iter()
            .map(|&it| space.to_world(mesh.points()[it as usize]));
        space::area_normal(&places.collect::<Vec<_>>()).length() / 2.0
    };
    mesh.faces().map(face).sum()
}

fn open_edges(mesh: &MeshData) -> usize {
    let topology = Topology::of(mesh);
    let edges = 0..topology.edge_count() as u32;
    edges
        .filter(|&edge| topology.sides(edge).len() == 1)
        .count()
}

/// A block whose footprint bends inwards twice: seen from above an E without its back.
fn comb() -> MeshData {
    let outline = [
        [0.0, 0.0],
        [5.0, 0.0],
        [5.0, 2.0],
        [4.0, 2.0],
        [4.0, 1.0],
        [3.0, 1.0],
        [3.0, 2.0],
        [2.0, 2.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 2.0],
    ];
    let count = outline.len() as u32;
    let points = [0.0, 1.0]
        .into_iter()
        .flat_map(|z| outline.map(|[x, y]| [x, y, z]));
    let mut starts = vec![0, count, 2 * count];
    let mut corners: Vec<u32> = (0..count).rev().chain(count..2 * count).collect();
    for a in 0..count {
        let b = (a + 1) % count;
        corners.extend([a, b, b + count, a + count]);
        starts.push(corners.len() as u32);
    }
    MeshData::new(points.collect(), starts, corners).unwrap()
}

#[test]
fn a_cube_is_cut_in_two() {
    for transform in [Transform::default(), crooked()] {
        let session = || edit(cube(1.0).unwrap(), transform);
        let place = transform.apply([0.1, 0.05, 0.4]);
        let direction = [0.3, -0.2, 0.9];
        let mut both = session();
        let before = surface(mesh(&both), transform);
        run(&mut both, bisect(place, direction, BisectKeep::Both, true));
        assert_eq!(counts(mesh(&both)), (12, 20, 10));
        assert!(is_closed(mesh(&both)));
        assert_near(volume(mesh(&both)), 1.0);
        assert_near(surface(mesh(&both), transform), before);
        assert_eq!(selected(&both).kind(), EDGES);
        assert_eq!(selected(&both).len(), 4);

        let mut parts = 0.0;
        for keep in [BisectKeep::Front, BisectKeep::Back] {
            let mut open = session();
            run(&mut open, bisect(place, direction, keep, false));
            assert_eq!((open_edges(mesh(&open)), mesh(&open).face_count()), (4, 5));
            let mut closed = session();
            run(&mut closed, bisect(place, direction, keep, true));
            assert!(is_closed(mesh(&closed)));
            assert_eq!(selected(&closed).len(), 4);
            parts += volume(mesh(&closed));
            closed.undo().unwrap().unwrap();
            assert_eq!(*mesh(&closed), cube(1.0).unwrap());
        }
        assert_near(parts, 1.0);
        // The same cut again changes nothing any more.
        let again = bisect(place, direction, BisectKeep::Both, false);
        assert_eq!(fails(&mut both, again), CoreError::NothingChanges);
    }
}

#[test]
fn points_in_the_plane_are_used_as_they_are() {
    let mut session = edit_cube();
    // From edge to edge, a hair beside them.
    let diagonal = |keep| bisect([1e-6, 0.0, 0.5], [1.0, 1.0, 0.0], keep, true);
    run(&mut session, diagonal(BisectKeep::Both));
    assert_eq!(counts(mesh(&session)), (8, 14, 8));
    assert_eq!(selected(&session).len(), 4);
    run(&mut session, diagonal(BisectKeep::Front));
    assert_eq!(counts(mesh(&session)), (6, 9, 5));
    assert!(is_closed(mesh(&session)));
    assert_near(volume(mesh(&session)), 0.5);

    // Along a side: nothing to cut, and one side is empty.
    let top = |keep| bisect([0.0, 0.0, 1.0], [0.0, 0.0, 1.0], keep, true);
    let mut session = edit_cube();
    for keep in [BisectKeep::Both, BisectKeep::Back] {
        assert_eq!(fails(&mut session, top(keep)), CoreError::NothingChanges);
    }
    let front = top(BisectKeep::Front);
    assert_eq!(fails(&mut session, front), CoreError::NothingLeft);
}

#[test]
fn a_face_that_bends_inwards_comes_apart_in_many_pieces() {
    // Across the three teeth.
    let teeth = |keep, close| bisect([0.0, 1.5, 0.0], [0.0, 1.0, 0.0], keep, close);
    let mut session = edit(comb(), Transform::default());
    assert_near(volume(mesh(&session)), 8.0);
    run(&mut session, teeth(BisectKeep::Both, false));
    assert!(is_closed(mesh(&session)));
    assert_near(volume(mesh(&session)), 8.0);
    assert_eq!(selected(&session).len(), 12);
    for (keep, size) in [(BisectKeep::Front, 1.5), (BisectKeep::Back, 6.5)] {
        let mut session = edit(comb(), crooked());
        let place = crooked().apply([0.0, 1.5, 0.0]);
        let ahead = crooked().apply([0.0, 2.5, 0.0]);
        // At right angles to the teeth only in the object's own space.
        let along = std::array::from_fn(|axis| ahead[axis] - place[axis]);
        run(&mut session, bisect(place, along, keep, true));
        assert!(is_closed(mesh(&session)));
        assert_near(volume(mesh(&session)), size);
    }
    // At the bottom of the gaps the plane holds edges and faces.
    let floor = |keep| bisect([0.0, 1.0, 0.0], [0.0, 1.0, 0.0], keep, true);
    for (keep, size, faces) in [(BisectKeep::Front, 3.0, 18), (BisectKeep::Back, 5.0, 10)] {
        let mut session = edit(comb(), Transform::default());
        run(&mut session, floor(keep));
        let mesh = mesh(&session);
        assert!(is_closed(mesh), "{keep:?}");
        assert_near(volume(mesh), size);
        assert_eq!(mesh.face_count(), faces);
    }
}

#[test]
fn an_opening_with_a_hole_is_closed_around_it() {
    // A pipe: the inner wall is a smaller block, inside out.
    let tube = Shape::Torus {
        radius: 1.0,
        tube_radius: 0.25,
        segments: 24,
        tube_segments: 12,
    };
    let mut session = edit(tube.mesh().unwrap(), Transform::default());
    let whole = volume(mesh(&session));
    let middle = mesh(&session).bounds().unwrap();
    let height = (middle.min[2] + middle.max[2]) / 2.0 + 0.03;
    let mut parts = 0.0;
    for keep in [BisectKeep::Front, BisectKeep::Back] {
        run(
            &mut session,
            bisect([0.0, 0.0, height], [0.0, 0.0, 1.0], keep, true),
        );
        assert!(is_closed(mesh(&session)));
        parts += volume(mesh(&session));
        session.undo().unwrap().unwrap();
    }
    assert_near(parts, whole);
    // Two openings side by side.
    run(
        &mut session,
        bisect([0.01, 0.0, 0.0], [1.0, 0.0, 0.0], BisectKeep::Front, true),
    );
    assert!(is_closed(mesh(&session)));
    assert_eq!(selected(&session).len(), 24);
}

#[test]
fn only_selected_faces_are_cut() {
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(
        &mut session,
        bisect([0.2, 0.0, 0.0], [1.0, 0.0, 0.0], BisectKeep::Both, false),
    );
    // The neighbours only get one more corner.
    assert_eq!(counts(mesh(&session)), (10, 15, 7));
    assert!(is_closed(mesh(&session)));
    // The new line is selected now: that means the whole object again.
    run(
        &mut session,
        bisect([0.0, 0.2, 0.0], [0.0, 1.0, 0.0], BisectKeep::Front, false),
    );
    assert_near(mesh(&session).bounds().unwrap().min[1].into(), 0.2);

    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(
        &mut session,
        bisect([0.2, 0.0, 0.0], [1.0, 0.0, 0.0], BisectKeep::Front, false),
    );
    assert_eq!(
        (mesh(&session).face_count(), open_edges(mesh(&session))),
        (6, 4)
    );
}

#[test]
fn openings_that_were_not_meant_stay_open() {
    // An open box beside the cube, with its rim in the same plane.
    let faces = cube(1.0).unwrap();
    let open = faces.faces().enumerate().filter(|(face, _)| *face != 1);
    let corners: Vec<u32> = open.flat_map(|(_, corners)| corners.to_vec()).collect();
    let points = faces
        .points()
        .iter()
        .map(|&[x, y, z]| [x + 3.0, y, z - 0.5]);
    let starts = (0..=5).map(|face| face * 4).collect();
    let open = MeshData::new(points.collect(), starts, corners).unwrap();
    let both = together(&[cube(1.0).unwrap(), open]);
    let mut session = edit(both, Transform::default());
    select(&mut session, Elements::Faces((0..6).collect()));
    let cut = bisect([0.0, 0.0, 0.5], [0.0, 0.0, 1.0], BisectKeep::Back, true);
    run(&mut session, cut);
    let mesh = mesh(&session);
    assert_eq!((mesh.face_count(), open_edges(mesh)), (6 + 5, 4));
}

#[test]
fn sheets_wires_and_odd_edges_are_cut_as_well() {
    for (number, start) in all_meshes().into_iter().enumerate() {
        for transform in [Transform::default(), crooked()] {
            for (place, direction) in [
                ([0.4, 0.1, 0.3], [1.0, 0.1, 0.2]),
                ([0.5, 0.0, 0.5], [0.0, 1.0, 0.0]),
                ([0.0, 0.0, 0.25], [0.3, -1.0, 0.4]),
            ] {
                let place = transform.apply(place);
                let before = surface(&start, transform);
                let mut areas = 0.0;
                for keep in [BisectKeep::Front, BisectKeep::Back] {
                    let mut session = edit(start.clone(), transform);
                    match session.execute(bisect(place, direction, keep, false)) {
                        Ok(_) => areas += surface(mesh(&session), transform),
                        Err(CoreError::NothingLeft) => {}
                        Err(CoreError::NothingChanges) => areas += before,
                        Err(other) => panic!("{other:?}"),
                    }
                    check(session.document());
                }
                assert!((areas - before).abs() < 1e-4, "{number}: {areas} {before}");
            }
        }
    }
    let mut session = edit(with_loose_parts(), Transform::default());
    run(
        &mut session,
        bisect([2.5, 0.0, 0.0], [1.0, 0.0, 0.0], BisectKeep::Front, false),
    );
    // Half an edge and the lone point.
    assert_eq!(counts(mesh(&session)), (3, 1, 0));
    // With every face selected the edges that have none are cut as well.
    let mut session = edit(with_loose_parts(), Transform::default());
    select(&mut session, Elements::Faces(vec![0]));
    run(
        &mut session,
        bisect([2.5, 0.0, 0.0], [1.0, 0.0, 0.0], BisectKeep::Front, false),
    );
    assert_eq!(counts(mesh(&session)), (3, 1, 0));
    let mut session = edit(cylinder(), Transform::default());
    run(
        &mut session,
        bisect([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], BisectKeep::Back, true),
    );
    assert!(is_closed(mesh(&session)));
    assert_near(volume(mesh(&session)), volume(&cylinder()) / 2.0);
}

#[test]
fn a_plane_needs_a_direction() {
    let mut session = edit_cube();
    for direction in [[0.0; 3], [f32::NAN, 0.0, 0.0], [f32::INFINITY, 0.0, 0.0]] {
        let command = bisect([0.0; 3], direction, BisectKeep::Both, false);
        assert_eq!(fails(&mut session, command), CoreError::NoDirection);
    }
    let nowhere = bisect([f32::NAN; 3], [1.0, 0.0, 0.0], BisectKeep::Both, false);
    assert_eq!(fails(&mut session, nowhere), CoreError::ObjectOutOfRange);
    let beside = bisect([3.0; 3], [1.0, 0.0, 0.0], BisectKeep::Front, false);
    assert_eq!(fails(&mut session, beside), CoreError::NothingLeft);
}

#[test]
fn with_mirror_editing_both_sides_are_cut_alike() {
    for keep in [BisectKeep::Both, BisectKeep::Back] {
        let mut session = edit_cube();
        run(&mut session, Command::SetMirror { on: true });
        run(
            &mut session,
            bisect([0.3, 0.0, 0.5], [1.0, 0.0, 0.4], keep, true),
        );
        assert!(is_closed(mesh(&session)));
        assert_symmetric(mesh(&session));
        assert_eq!(selected(&session).len(), 4);
    }
}

/// Everything has a mirror image, and it lies exactly there.
fn assert_symmetric(mesh: &MeshData) {
    let topology = Topology::of(mesh);
    let mirror = super::super::mirror::Mirror::of(&topology);
    let point = |point: u32| mesh.points()[point as usize];
    for own in 0..mesh.point_count() as u32 {
        let image = mirror.image(own).unwrap();
        let [x, y, z] = point(own);
        let there = point(image);
        let away = (there[0] + x).abs() + (there[1] - y).abs() + (there[2] - z).abs();
        assert!(away < 1e-6, "{:?} {there:?}", point(own));
    }
    for &edge in topology.edges() {
        assert!(mirror.image_of_edge(edge).is_some());
    }
    for face in 0..mesh.face_count() as u32 {
        let elements = Elements::Faces(vec![face]);
        let points = topology.points(face).iter();
        let mut images: Vec<_> = points.map(|&it| mirror.image(it).unwrap()).collect();
        images.sort_unstable();
        let both = mirror.both(&elements);
        let is_there = |other: &u32| {
            let mut points = topology.points(*other).to_vec();
            points.sort_unstable();
            points == images
        };
        let Elements::Faces(both) = both else {
            panic!("faces expected")
        };
        assert!(both.iter().any(is_there), "{face}");
    }
}

#[test]
fn a_crooked_cube_becomes_symmetric() {
    for keep in [AxisSide::Positive, AxisSide::Negative] {
        let mut session = edit(cube(1.0).unwrap(), crooked());
        select(&mut session, Elements::Faces(vec![1]));
        run(
            &mut session,
            Command::MoveElements {
                offset: [0.3, 0.1, 0.4],
                soft: None,
            },
        );
        run(&mut session, symmetrize(Axis::X, keep));
        let mesh = mesh(&session);
        assert!(is_closed(mesh) && volume(mesh) > 0.0);
        assert_symmetric(mesh);
        assert_eq!(selected(&session).kind(), FACES);
        assert_eq!(selected(&session).len(), mesh.face_count() / 2);
        let again = symmetrize(Axis::X, keep);
        assert_eq!(fails(&mut session, again), CoreError::NothingChanges);
        select(&mut session, Elements::Faces(vec![0]));
        run(&mut session, Command::SetMirror { on: true });
        run(&mut session, inset(0.02));
    }
}

#[test]
fn a_half_becomes_whole() {
    let cut = bisect([0.0; 3], [1.0, 0.0, 0.0], BisectKeep::Front, true);
    let mut session = edit(cylinder(), Transform::default());
    run(&mut session, cut);
    // The wall in the middle must not stay inside.
    run(&mut session, symmetrize(Axis::X, AxisSide::Positive));
    assert!(is_closed(mesh(&session)));
    assert_near(volume(mesh(&session)), volume(&cylinder()));
    assert_symmetric(mesh(&session));
    let other = symmetrize(Axis::X, AxisSide::Negative);
    assert_eq!(fails(&mut session, other), CoreError::NothingChanges);
    // Other axes: the cube stands on its origin.
    let mut session = edit_cube();
    run(&mut session, symmetrize(Axis::Z, AxisSide::Positive));
    let bounds = mesh(&session).bounds().unwrap();
    assert_eq!((bounds.min[2], bounds.max[2]), (-1.0, 1.0));
    assert!(is_closed(mesh(&session)));
    assert_eq!(counts(mesh(&session)), (12, 20, 10));
}

/// A block between two corners, in the object's own space.
fn block(low: [f32; 3], high: [f32; 3]) -> MeshData {
    let cube = cube(1.0).unwrap();
    let old = cube.bounds().unwrap();
    let place = |point: &[f32; 3]| {
        let is_low = |axis: usize| point[axis] == old.min[axis];
        std::array::from_fn(|axis| [high, low][usize::from(is_low(axis))][axis])
    };
    let points = cube.points().iter().map(place).collect();
    cube.with_points(points).unwrap()
}

/// What Simetrik Yap makes of it; `None` if it was symmetric already.
fn made_even(start: &MeshData, keep: AxisSide) -> Option<MeshData> {
    let mut session = edit(start.clone(), Transform::default());
    match session.execute(symmetrize(Axis::X, keep)) {
        Ok(_) => {}
        Err(CoreError::NothingChanges) => return None,
        Err(other) => panic!("{other:?}"),
    }
    check(session.document());
    let mesh = mesh(&session).clone();
    // Exactly, whatever mirror editing makes of points beside the middle.
    let bits = |[x, y, z]: [f32; 3]| [x + 0.0, y, z].map(f32::to_bits);
    let places: HashSet<_> = mesh.points().iter().copied().map(bits).collect();
    let has_image = |&[x, y, z]: &[f32; 3]| places.contains(&bits([-x, y, z]));
    assert!(mesh.points().iter().all(has_image));
    Some(mesh)
}

/// How near to the middle its points come, those in there left out.
fn gap(mesh: &MeshData) -> f32 {
    let beside = mesh.points().iter().map(|point| point[0].abs());
    beside.filter(|&x| x != 0.0).fold(f32::INFINITY, f32::min)
}

const SIDES: [AxisSide; 2] = [AxisSide::Positive, AxisSide::Negative];

#[test]
fn parts_beside_the_middle_stay_apart() {
    // A wall of 10 metres in two parts, with a gap of 1.8 millimetres.
    let wall = |left: f32, right: f32, height: f32| {
        let left = block([-5.0, -0.1, 0.0], [left, 0.1, 2.5]);
        together(&[left, block([right, -0.1, 0.0], [5.0, 0.1, height])])
    };
    for keep in SIDES {
        assert_eq!(made_even(&wall(-0.0009, 0.0009, 2.5), keep), None);
        let even = made_even(&wall(-0.0009, 0.0009, 2.0), keep).unwrap();
        assert!(is_closed(&even));
        assert_eq!((counts(&even), gap(&even)), ((16, 24, 12), 0.0009));
        let height = if keep == AxisSide::Positive { 2.0 } else { 2.5 };
        assert!((volume(&even) - 2.0 * 4.9991 * 0.2 * height).abs() < 1e-4);
    }
    // One part goes a hair beyond the middle: that is where it ends, and the other one still
    // does not touch it.
    let even = made_even(&wall(0.0005, 0.0009, 2.5), AxisSide::Positive).unwrap();
    assert_eq!((counts(&even), gap(&even)), ((16, 24, 12), 0.0009));
    assert!(is_closed(&even));
    let even = made_even(&wall(0.0005, 0.0009, 2.5), AxisSide::Negative).unwrap();
    assert_eq!((counts(&even), gap(&even)), ((12, 20, 10), 5.0));
    assert!(is_closed(&even));

    // Within one body, too: a slot, a tooth and a whole plate, all thinner than the gap.
    let stretched = |to: [f32; 6]| {
        let comb = comb();
        let points = comb.points().iter();
        let points = points.map(|&[x, y, z]| [to[x as usize], y, z]).collect();
        comb.with_points(points).unwrap()
    };
    let slot = stretched([-5.0, -0.0009, 0.0009, 1.0, 2.0, 5.0]);
    let tooth = stretched([-5.0, -2.0, -0.0009, 0.0009, 2.0, 5.0]);
    let plate = block([-0.0009, -5.0, 0.0], [0.0009, 5.0, 10.0]);
    for (start, sizes) in [
        (slot, [17.9982, 19.9982]),
        (tooth, [16.0018; 2]),
        (plate, [0.18; 2]),
    ] {
        for (keep, size) in SIDES.into_iter().zip(sizes) {
            let even = made_even(&start, keep).unwrap();
            assert!(is_closed(&even));
            assert_eq!(gap(&even), 0.0009);
            assert!((volume(&even) - size).abs() < 1e-4, "{}", volume(&even));
        }
    }
}

#[test]
fn no_wall_stays_inside() {
    // Two boxes that touch in the middle.
    let left = block([-1.0, 0.0, 0.0], [0.0, 1.0, 1.0]);
    let boxes = together(&[left, block([0.0, 0.0, 0.0], [1.0, 1.0, 1.0])]);
    for keep in SIDES {
        let even = made_even(&boxes, keep).unwrap();
        assert_eq!(counts(&even), (12, 20, 10));
        assert!(is_closed(&even));
        assert_near(volume(&even), 2.0);
    }
    // A step in the middle of one body: its wall belongs to one side only.
    for shift in 1..5 {
        let comb = comb();
        let points = comb.points().iter();
        let points = points.map(|&[x, y, z]| [x - shift as f32, y, z]);
        let start = comb.with_points(points.collect()).unwrap();
        for (keep, part) in SIDES.into_iter().zip([BisectKeep::Front, BisectKeep::Back]) {
            let mut half = edit(start.clone(), Transform::default());
            run(&mut half, bisect([0.0; 3], [1.0, 0.0, 0.0], part, true));
            let even = made_even(&start, keep).unwrap();
            assert!(is_closed(&even), "{shift} {keep:?}");
            assert_near(volume(&even), 2.0 * volume(mesh(&half)));
        }
    }
    // A sheet that ends in the middle and goes up there: the upright part goes with its side.
    let points = vec![
        [-1.0, 0.0, 0.0],
        [-1.0, 1.0, 0.0],
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
    ];
    let bent = MeshData::new(points, vec![0, 4, 8], vec![0, 2, 3, 1, 2, 4, 5, 3]).unwrap();
    let both = together(&[bent, block([0.5, 0.0, 0.0], [1.0, 1.0, 1.0])]);
    let even = made_even(&both, AxisSide::Positive).unwrap();
    assert_eq!(counts(&even), (16, 24, 12));
    let even = made_even(&both, AxisSide::Negative).unwrap();
    assert_eq!(counts(&even), (8, 10, 3));
}

#[test]
fn where_bodies_touch_in_the_middle_only_one_goes_on() {
    // Four faces meet in the edge between them. The bottom of the one that goes away goes as well,
    // and the top of the other one would be a wall inside.
    for keep in [AxisSide::Positive, AxisSide::Negative] {
        let mut session = edit(touching_cubes(), crooked());
        run(&mut session, symmetrize(Axis::Z, keep));
        let mesh = mesh(&session);
        assert!(is_closed(mesh), "{keep:?}");
        assert_eq!(mesh.face_count(), 10);
        assert_near(volume(mesh), 2.0);
    }
    // The upper one gets a part behind it that reaches below the middle.
    for (keep, expected) in [(AxisSide::Positive, 4.0), (AxisSide::Negative, 2.5)] {
        let mut session = edit(touching_cubes(), Transform::default());
        select(&mut session, Elements::Faces(vec![4]));
        run(&mut session, extrude(1.0));
        let points = (0_u32..).zip(mesh(&session).points());
        let low = points.filter(|(_, place)| place[1] > 1.0 && place[2] == 0.0);
        let low = Elements::Points(low.map(|(point, _)| point).collect());
        select(&mut session, low);
        let offset = [0.0, 0.0, -0.5];
        run(&mut session, Command::MoveElements { offset, soft: None });
        assert_near(volume(mesh(&session)), 3.25);
        run(&mut session, symmetrize(Axis::Z, keep));
        assert!(is_whole(mesh(&session)), "{keep:?}");
        assert_near(volume(mesh(&session)), expected);
    }
}

#[test]
fn a_seam_beside_the_middle_is_put_there() {
    let shortest = |mesh: &MeshData| {
        let place = |point: u32| space::exact(mesh.points()[point as usize]);
        let topology = Topology::of(mesh);
        let edges = topology.edges().iter();
        let lengths = edges.map(|&[a, b]| place(a).distance(place(b)));
        lengths.fold(f64::INFINITY, f64::min)
    };
    // A cube with a line around its middle, then the places of that line a hair beside it.
    let mut session = edit_cube();
    let middle = bisect([0.0; 3], [1.0, 0.0, 0.0], BisectKeep::Both, false);
    run(&mut session, middle);
    let cut = mesh(&session).clone();
    let sheet = plane_grid(1.0, 2).unwrap();
    for start in [&cut, &sheet] {
        for away in [
            [2e-5; 4],
            [-9e-5; 4],
            [9e-5, -7e-5, 3e-5, -2e-5],
            [0.0, 9e-5, 0.0, 5e-5],
        ] {
            let mut away = away.into_iter().cycle();
            let points = start.points().iter().map(|&[x, y, z]| match x {
                0.0 => [away.next().unwrap(), y, z],
                _ => [x, y, z],
            });
            let crooked = start.with_points(points.collect()).unwrap();
            for keep in SIDES {
                let even = made_even(&crooked, keep).unwrap();
                assert_eq!((counts(&even), gap(&even)), (counts(start), 0.5));
                assert!(shortest(&even) > 0.4);
            }
        }
    }
    // The line may end at a face that goes on without it.
    let points = [-0.5, 5e-5, 0.5].map(|x| [0.0, 0.5, 1.0].map(|y| [x, y, 0.0]));
    let faces = [vec![3, 6, 7, 4], vec![4, 7, 8, 5], vec![0, 3, 4, 5, 2]];
    let starts = vec![0, 4, 8, 13];
    let line = MeshData::new(points.concat(), starts, faces.concat()).unwrap();
    // Point 1 belongs to nothing.
    let even = made_even(&line, AxisSide::Positive).unwrap();
    assert_eq!((even.face_count(), gap(&even)), (4, 0.5));
    let even = made_even(&line, AxisSide::Negative).unwrap();
    assert_eq!((even.face_count(), gap(&even)), (2, 0.5));
    // Wires as well.
    let wire = |x: f32| {
        let points = vec![[-1.0, 0.0, 0.0], [x, 0.0, 0.0], [1.0, 0.0, 0.0]];
        let points = MeshData::new(points, vec![0], vec![]).unwrap();
        points.with_loose_edges(vec![[0, 1], [1, 2]]).unwrap()
    };
    for keep in SIDES {
        let even = made_even(&wire(9e-5), keep).unwrap();
        assert_eq!((counts(&even), gap(&even)), ((3, 2, 0), 1.0));
        assert_eq!(made_even(&wire(0.0), keep), None);
    }
}

#[test]
fn everything_can_become_symmetric() {
    let mut meshes = all_meshes();
    meshes.push(comb());
    for (number, start) in meshes.into_iter().enumerate() {
        for shift in [0.0, 0.3, -0.7] {
            let points = start
                .points()
                .iter()
                .map(|&[x, y, z]| [x + shift + 0.2 * z, y, z]);
            let start = start.with_points(points.collect()).unwrap();
            for keep in [AxisSide::Positive, AxisSide::Negative] {
                let was_closed = is_closed(&start);
                let mut session = edit(start.clone(), crooked());
                match session.execute(symmetrize(Axis::X, keep)) {
                    Ok(_) => {}
                    Err(CoreError::NothingLeft | CoreError::NothingChanges) => continue,
                    Err(other) => panic!("{other:?}"),
                }
                check(session.document());
                assert_symmetric(mesh(&session));
                // Two halves may touch in one edge, which then has four faces.
                assert!(
                    !was_closed || open_edges(mesh(&session)) == 0,
                    "{number} {shift}"
                );
            }
        }
    }
    // A sheet in the middle is its own mirror image, a fin on a body stays once.
    let upright = plane_grid(1.0, 1).unwrap();
    let points = upright.points().iter().map(|&[x, y, _]| [0.0, x, y + 1.5]);
    let upright = upright.with_points(points.collect()).unwrap();
    let mut session = edit(upright.clone(), Transform::default());
    let command = symmetrize(Axis::X, AxisSide::Positive);
    assert_eq!(
        fails(&mut session, command.clone()),
        CoreError::NothingChanges
    );
    let mut session = edit(
        together(&[cube(1.0).unwrap(), upright]),
        Transform::default(),
    );
    run(
        &mut session,
        bisect([0.1, 0.0, 0.0], [1.0, 0.0, 0.0], BisectKeep::Both, false),
    );
    run(&mut session, command);
    assert_symmetric(mesh(&session));
    assert_near(volume(mesh(&session)), 1.0);
}

/// A twisted face that is nearly parallel to the plane can be cut in two ways. Which one it is
/// must not depend on the corner with which it begins.
#[test]
fn twisted_faces_are_cut_alike_on_both_sides() {
    let right = [
        [0.25, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.1],
        [0.25, 1.0, -0.1],
    ];
    let left = right.map(|[x, y, z]| [-x, y, z]);
    for (one, other) in (0..16).map(|both| (both % 4, both / 4)) {
        let corners = (0..4).map(|at| (at + one) % 4);
        let corners = corners.chain((0..4).map(|at| 4 + (other + 4 - at) % 4));
        let points = [right, left].concat();
        let sheet = MeshData::new(points, vec![0, 4, 8], corners.collect()).unwrap();
        for keep in [AxisSide::Positive, AxisSide::Negative] {
            let mut session = edit(sheet.clone(), Transform::default());
            run(&mut session, symmetrize(Axis::Z, keep));
            check(session.document());
            assert_symmetric(mesh(&session));
        }
        for keep in [BisectKeep::Both, BisectKeep::Front, BisectKeep::Back] {
            let mut session = edit(sheet.clone(), Transform::default());
            run(&mut session, bisect([0.0; 3], [0.0, 0.0, 1.0], keep, false));
            assert_symmetric(mesh(&session));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(400), failure_persistence: None, ..Default::default() })]

    /// Both parts of a closed body are closed again, and together they are as large as it was.
    #[test]
    fn any_plane_leaves_two_closed_bodies(shape in 0..5_usize, cut in any_bisect(), size in 0.3_f32..1.0) {
        let torus = Shape::Torus { radius: 0.5, tube_radius: 0.2, segments: 9, tube_segments: 7 };
        let comb = comb();
        let small = comb.points().iter().map(|&[x, y, z]| [0.4 * x - 1.0, y - 1.0, size * z]);
        let small = comb.with_points(small.collect()).unwrap();
        let start = [cube(1.0).unwrap(), cylinder(), hourglass(), torus.mesh().unwrap(), small];
        let start = &start[shape];
        let Command::Bisect { place, direction, .. } = cut else {
            return Ok(());
        };
        let mut parts = 0.0;
        for keep in [BisectKeep::Front, BisectKeep::Back] {
            let mut session = edit(start.clone(), Transform::default());
            match session.execute(bisect(place, direction, keep, true)) {
                Ok(_) => {
                    check(session.document());
                    prop_assert_eq!(open_edges(mesh(&session)), 0);
                    parts += volume(mesh(&session));
                }
                Err(CoreError::NothingChanges) => parts += volume(start),
                Err(CoreError::NothingLeft) => {}
                Err(CoreError::NoDirection) => return Ok(()),
                Err(other) => panic!("{other:?}"),
            }
        }
        prop_assert!((parts - volume(start)).abs() < 1e-4, "{} {}", parts, volume(start));
    }

    /// With mirror editing every point keeps its image, wherever the planes are.
    #[test]
    fn any_cuts_leave_a_symmetric_object_symmetric(
        shape in 0..3_usize,
        cuts in prop::collection::vec(any_bisect(), 1..4),
    ) {
        let shapes = [cube(1.0).unwrap(), plane_grid(1.0, 4).unwrap(), cylinder()];
        let mut session = edit(shapes[shape].clone(), Transform::default());
        run(&mut session, Command::SetMirror { on: true });
        for cut in cuts {
            // Cutting off one half and keeping it is no mirror editing.
            if let Command::Bisect { direction: [_, 0.0, 0.0], .. } = cut {
                continue;
            }
            if session.execute(cut).is_err() {
                continue;
            }
            check(session.document());
            let mesh = mesh(&session);
            for &[x, y, z] in mesh.points() {
                let has_image = mesh.points().iter().any(|other| {
                    let away = [other[0] + x, other[1] - y, other[2] - z];
                    away.iter().all(|it| it.abs() < 1e-3)
                });
                prop_assert!(has_image, "{:?}", [x, y, z]);
            }
        }
    }

    /// Two blocks that nearly touch, touch or overlap in the middle: only the part on the side
    /// that stays counts, and there is never a wall left over or a gap closed.
    #[test]
    fn any_two_blocks_become_closed_and_even(
        ends in prop::array::uniform2(prop_oneof![
            Just(0.0_f32), -9e-5_f32..9e-5, -1e-3_f32..1e-3, -0.4_f32..0.4,
        ]),
        heights in prop::array::uniform2((
            prop::sample::select(vec![-1.0_f32, -0.5, 0.0]),
            prop::sample::select(vec![0.5_f32, 1.0]),
        )),
    ) {
        let [left, right] = ends;
        let [(low, one_size), (other_low, other_size)] = heights;
        let one = block([-1.0, 0.0, low], [left, 1.0, low + one_size]);
        let other = block([right, 0.0, other_low], [1.0, 1.0, other_low + other_size]);
        let start = together(&[one, other]);
        for keep in SIDES {
            let even = made_even(&start, keep).unwrap_or_else(|| start.clone());
            prop_assert_eq!(open_edges(&even), 0);
            let (near, far, own, beyond) = match keep {
                AxisSide::Positive => (right, left, other_size, one_size),
                AxisSide::Negative => (-left, -right, one_size, other_size),
            };
            let size = (1.0 - near.max(0.0)) * own + far.max(0.0) * beyond;
            prop_assert!((volume(&even) - f64::from(2.0 * size)).abs() < 2e-3);
            if far <= 0.0 && near > 3e-5 {
                prop_assert_eq!(gap(&even), near);
            }
        }
    }
}
