//! Cutting along a path over the surface.

use super::*;
use crate::picking::Ray;

const DOWN: [f64; 3] = [0.0, 0.0, -1.0];

fn point(point: u32) -> KnifePlace {
    KnifePlace::Point { point }
}

fn on_edge(edge: [u32; 2], share: f64) -> KnifePlace {
    KnifePlace::Edge { edge, share }
}

fn inside(face: u32, place: [f32; 3]) -> KnifePlace {
    KnifePlace::Face {
        face,
        place: place.map(f64::from),
    }
}

fn knife(path: &[KnifePlace], direction: [f64; 3]) -> Command {
    Command::Knife {
        path: path.to_vec(),
        eye: None,
        direction,
    }
}

fn at(mesh: &MeshData, place: [f32; 3]) -> u32 {
    let near = |point: &[f32; 3]| (0..3).all(|axis| (point[axis] - place[axis]).abs() < 1e-4);
    mesh.points().iter().position(near).unwrap() as u32
}

/// A direction in the object's own space as it is in the world.
fn turned(direction: [f32; 3], transform: Transform) -> [f64; 3] {
    Space::of(transform)
        .shift_out(space::exact(direction))
        .into()
}

fn surface(mesh: &MeshData) -> f64 {
    let place = |point: &u32| space::exact(mesh.points()[*point as usize]);
    let area = |face: &[u32]| {
        let corners: Vec<_> = face.iter().map(place).collect();
        space::area_normal(&corners).length() / 2.0
    };
    mesh.faces().map(area).sum()
}

#[test]
fn a_face_is_cut_from_corner_to_edge() {
    for transform in [Transform::default(), crooked()] {
        let mut session = edit(cube(1.0).unwrap(), transform);
        let down = turned([0.0, 0.0, -1.0], transform);
        run(&mut session, knife(&[point(4), on_edge([6, 7], 0.5)], down));
        assert_eq!(counts(mesh(&session)), (9, 14, 7));
        assert!(is_closed(mesh(&session)));
        assert_near(volume(mesh(&session)), 1.0);
        assert_near(surface(mesh(&session)), 6.0);
        assert_eq!(
            (selected(&session).kind(), selected(&session).len()),
            (EDGES, 1)
        );
        session.undo().unwrap().unwrap();
        assert_eq!(*mesh(&session), cube(1.0).unwrap());
    }
}

#[test]
fn a_path_bends_inside_a_face() {
    let mut session = edit_cube();
    let path = [point(4), inside(1, [0.2, -0.1, 1.0]), on_edge([6, 7], 0.25)];
    run(&mut session, knife(&path, DOWN));
    assert_eq!(counts(mesh(&session)), (10, 15, 7));
    assert!(is_closed(mesh(&session)));
    assert_near(surface(mesh(&session)), 6.0);
    assert_eq!(selected(&session).len(), 2);
    // Again and again, also back towards where it came from.
    session.undo().unwrap().unwrap();
    let bends = [[0.2, -0.1], [0.3, 0.3], [-0.1, 0.2], [-0.2, 0.0]];
    let bends = bends.map(|[x, y]| inside(1, [x, y, 1.0]));
    let path = [&[point(4)], &bends[..], &[on_edge([6, 7], 0.9)]].concat();
    run(&mut session, knife(&path, DOWN));
    assert_eq!(counts(mesh(&session)), (8 + 5, 12 + 6, 7));
    assert!(is_closed(mesh(&session)));
    assert_near(surface(mesh(&session)), 6.0);
    assert_eq!(selected(&session).len(), 5);
    session.undo().unwrap().unwrap();
    // Through a place where it has been already, through a place on the line, and across the line:
    // to this end the same bends lead over the piece from b to c.
    let [a, b, c, d] = bends;
    let on_line = inside(1, [0.25, 0.1, 1.0]);
    for again in [[a, b, c, a], [a, b, c, on_line], [a, c, b, d], bends] {
        let path = [&[point(4)], &again[..], &[on_edge([6, 7], 0.25)]].concat();
        let error = fails(&mut session, knife(&path, DOWN));
        assert_eq!(error, CoreError::KnifeCrosses, "{again:?}");
    }
}

#[test]
fn the_cut_runs_over_all_faces_in_between() {
    let front = [0.0, 0.7, -0.7];
    let mut session = edit_cube();
    // From the bottom of the front over the upper front edge to the back of the top.
    let mesh_of = |session: &Session| mesh(session).clone();
    let start = mesh_of(&session);
    let corner = |place| at(&start, place);
    let low = [corner([-0.5, -0.5, 0.0]), corner([0.5, -0.5, 0.0])];
    let far = [corner([-0.5, 0.5, 1.0]), corner([0.5, 0.5, 1.0])];
    let path = [on_edge(low, 0.3), on_edge(far, 0.6)];
    let eye = Command::Knife {
        path: path.to_vec(),
        eye: Some([0.2, -4.0, 5.0]),
        direction: front,
    };
    for command in [knife(&path, front), eye] {
        run(&mut session, command);
        assert_eq!(counts(mesh(&session)), (11, 17, 8));
        assert!(is_closed(mesh(&session)));
        assert_near(volume(mesh(&session)), 1.0);
        assert_eq!(selected(&session).len(), 2);
        session.undo().unwrap().unwrap();
    }

    // Across many quads, and through their corners.
    let mut session = edit(plane_grid(2.0, 8).unwrap(), Transform::default());
    let sheet = mesh_of(&session);
    let corner = |place| at(&sheet, place);
    let ends = [corner([-1.0, -1.0, 0.0]), corner([1.0, 1.0, 0.0])];
    run(&mut session, knife(&ends.map(point), DOWN));
    assert_eq!(mesh(&session).face_count(), 64 + 8);
    assert_eq!(mesh(&session).point_count(), 81);
    assert_eq!(selected(&session).len(), 8);
    session.undo().unwrap().unwrap();
    // From below it is the same sheet.
    run(&mut session, knife(&ends.map(point), [0.0, 0.0, 1.0]));
    assert_eq!(mesh(&session).face_count(), 72);
    session.undo().unwrap().unwrap();
    let ends = [corner([-1.0, -1.0, 0.0]), corner([1.0, 0.75, 0.0])];
    run(&mut session, knife(&ends.map(point), DOWN));
    check(session.document());
    assert_near(surface(mesh(&session)), 4.0);
    // Along edges that are there already there is nothing to cut.
    session.undo().unwrap().unwrap();
    let ends = [corner([-1.0, 0.0, 0.0]), corner([1.0, 0.0, 0.0])];
    let along = knife(&ends.map(point), DOWN);
    assert_eq!(fails(&mut session, along), CoreError::KnifeCutsNothing);
}

#[test]
fn a_closed_path_and_loose_ends() {
    let mut session = edit(plane_grid(2.0, 2).unwrap(), Transform::default());
    let sheet = mesh(&session).clone();
    let face = |x: f32, y: f32| {
        let is_there = |face: &[u32]| {
            let middle = face.iter().map(|&it| sheet.points()[it as usize]);
            let [a, b] = middle.fold([0.0, 0.0], |sum, it| [sum[0] + it[0], sum[1] + it[1]]);
            a * x > 0.0 && b * y > 0.0
        };
        let found = sheet.faces().position(is_there).unwrap() as u32;
        inside(found, [x, y, 0.0])
    };
    // A diamond around the middle: every quad loses the corner there.
    let ring = [
        face(0.5, 0.5),
        face(-0.5, 0.5),
        face(-0.5, -0.5),
        face(0.5, -0.5),
    ];
    let closed = [&ring[..], &ring[..1]].concat();
    run(&mut session, knife(&closed, DOWN));
    assert_eq!(counts(mesh(&session)), (9 + 8, 12 + 4 + 8, 8));
    assert_near(surface(mesh(&session)), 4.0);
    assert_eq!(selected(&session).len(), 8);
    session.undo().unwrap().unwrap();
    // Without its last side the first and last quad stay whole.
    run(&mut session, knife(&ring, DOWN));
    assert_eq!(mesh(&session).face_count(), 6);
    session.undo().unwrap().unwrap();
    let alone = knife(&[face(0.5, 0.5), face(0.2, 0.7)], DOWN);
    assert_eq!(fails(&mut session, alone), CoreError::KnifeCutsNothing);
}

#[test]
fn a_ring_inside_a_face_becomes_a_face_of_its_own() {
    let window = [[-0.2, -0.3], [0.3, -0.3], [0.3, 0.1], [-0.2, 0.1]];
    let ring = |places: &[[f32; 2]]| {
        let path = places.iter().chain(&places[..1]);
        path.map(|&[x, y]| inside(1, [x, y, 1.0]))
            .collect::<Vec<_>>()
    };
    let turned: Vec<_> = window.into_iter().rev().collect();
    for places in [window.to_vec(), turned] {
        let mut session = edit_cube();
        run(&mut session, knife(&ring(&places), DOWN));
        // The ring and two faces around it, joined by two lines.
        assert_eq!(counts(mesh(&session)), (8 + 4, 12 + 4 + 2, 6 + 2));
        assert!(is_closed(mesh(&session)));
        assert_near(volume(mesh(&session)), 1.0);
        assert_near(surface(mesh(&session)), 6.0);
        assert_eq!(
            (selected(&session).kind(), selected(&session).len()),
            (EDGES, 4)
        );
        // Every new face looks up like the old one.
        let mesh = mesh(&session);
        let up = mesh.faces().filter(|face| {
            let corners = face
                .iter()
                .map(|&it| space::exact(mesh.points()[it as usize]));
            space::area_normal(&corners.collect::<Vec<_>>()).z > 0.0
        });
        assert_eq!(up.count(), 3);
        session.undo().unwrap().unwrap();
        assert_eq!(*super::mesh(&session), cube(1.0).unwrap());
    }

    let mut session = edit_cube();
    for (places, error) in [
        // An eight, there and back, and one that touches itself.
        (
            &[[-0.2, -0.2], [0.2, 0.2], [0.2, -0.2], [-0.2, 0.2]][..],
            CoreError::KnifeCrosses,
        ),
        (
            &[[-0.2, 0.0], [0.0, 0.0], [0.2, 0.0]],
            CoreError::KnifeCrosses,
        ),
        (
            &[[-0.2, -0.2], [0.2, -0.2], [0.0, 0.2], [0.0, -0.2]],
            CoreError::KnifeCrosses,
        ),
        (&[[-0.2, 0.0], [0.2, 0.0]], CoreError::KnifeCutsNothing),
    ] {
        assert_eq!(fails(&mut session, knife(&ring(places), DOWN)), error);
    }
    // Without its last side it is open.
    let open = &ring(&window)[..4];
    let open = knife(open, DOWN);
    assert_eq!(fails(&mut session, open), CoreError::KnifeCutsNothing);
}

#[test]
fn with_mirror_editing_a_ring_appears_on_both_sides() {
    let mut session = edit_cube();
    run(&mut session, Command::SetMirror { on: true });
    let start = mesh(&session).clone();
    let face_at = |x: f32| {
        let is_there = |face: &[u32]| face.iter().all(|&it| start.points()[it as usize][0] == x);
        start.faces().position(is_there).unwrap() as u32
    };
    let ring = |face: u32, places: [[f32; 3]; 4]| {
        let path = places.iter().chain(&places[..1]);
        path.map(|&place| inside(face, place)).collect::<Vec<_>>()
    };
    let side = [
        [0.5, -0.2, 0.2],
        [0.5, 0.3, 0.2],
        [0.5, 0.2, 0.7],
        [0.5, -0.3, 0.6],
    ];
    let to_left = [-1.0, 0.0, 0.0];
    run(&mut session, knife(&ring(face_at(0.5), side), to_left));
    assert_eq!(counts(mesh(&session)), (8 + 8, 12 + 12, 6 + 4));
    assert!(is_closed(mesh(&session)));
    assert_near(surface(mesh(&session)), 6.0);
    // Both sides are still images of each other, the joining lines included.
    let after = mesh(&session).clone();
    let topology = Topology::of(&after);
    let mirror = crate::edit::mirror::Mirror::of(&topology);
    for edge in topology.edges() {
        assert!(mirror.image_of_edge(*edge).is_some(), "{edge:?}");
    }
    session.undo().unwrap().unwrap();

    // Two rings in one face would need lines between them.
    let beside = [[0.1, -0.2], [0.3, -0.2], [0.3, 0.2], [0.1, 0.2]];
    let beside = beside.map(|[x, y]| [x, y, 1.0]);
    let command = knife(&ring(1, beside), DOWN);
    assert_eq!(fails(&mut session, command), CoreError::KnifeRingOnMirror);
    // What the message says helps: each half gets its own.
    let middle = [on_edge([4, 5], 0.5), on_edge([6, 7], 0.5)];
    run(&mut session, knife(&middle, DOWN));
    let halved = mesh(&session).clone();
    let is_right = |face: &[u32]| {
        let mut places = face.iter().map(|&it| halved.points()[it as usize]);
        places.all(|[x, _, z]| x >= 0.0 && z == 1.0)
    };
    let right = halved.faces().position(is_right).unwrap() as u32;
    run(&mut session, knife(&ring(right, beside), DOWN));
    assert_eq!(counts(mesh(&session)), (10 + 8, 15 + 12, 7 + 4));
    assert!(is_closed(mesh(&session)));
    assert_near(surface(mesh(&session)), 6.0);
}

#[test]
fn a_path_does_not_hang_on_one_place_of_an_edge() {
    let mut session = edit_cube();
    let (a, b) = (inside(1, [0.2, -0.1, 1.0]), inside(1, [-0.1, 0.2, 1.0]));
    for start in [point(4), on_edge([4, 5], 0.4)] {
        for path in [vec![start, a, b, start], vec![start, a, start]] {
            let error = fails(&mut session, knife(&path, DOWN));
            assert_eq!(error, CoreError::KnifeReturns, "{path:?}");
        }
        // Beside it is fine.
        run(
            &mut session,
            knife(&[start, b, a, on_edge([4, 5], 0.6)], DOWN),
        );
        assert_eq!(counts(mesh(&session)).2, 7);
        assert!(is_closed(mesh(&session)));
        session.undo().unwrap().unwrap();
    }
}

#[test]
fn a_face_that_bends_inwards_is_cut_in_several_places() {
    // A flat E: the path crosses its three teeth and the gaps between them.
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
    let points = outline.map(|[x, y]| [x, y, 0.0]).to_vec();
    let flat = MeshData::new(points, vec![0, 12], (0..12).collect()).unwrap();
    let mut session = edit(flat.clone(), Transform::default());
    let tooth = knife(&[on_edge([2, 1], 0.25), on_edge([3, 4], 0.75)], DOWN);
    run(&mut session, tooth);
    assert_eq!(mesh(&session).face_count(), 2);
    assert_near(surface(mesh(&session)), 8.0);
    session.undo().unwrap().unwrap();
    // There is no surface in the gap.
    let gap = knife(&[on_edge([2, 1], 0.25), on_edge([11, 0], 0.25)], DOWN);
    assert_eq!(fails(&mut session, gap), CoreError::KnifeUnclear);
    // Below the gaps it is one piece.
    let below = knife(&[on_edge([2, 1], 0.75), on_edge([11, 0], 0.7)], DOWN);
    run(&mut session, below);
    assert_eq!(mesh(&session).face_count(), 2);
}

#[test]
fn unclear_paths_change_nothing() {
    let mut session = edit_cube();
    let cases = [
        // To the other side of the body.
        (
            vec![inside(1, [0.0, 0.0, 1.0]), inside(0, [0.2, 0.0, 0.0])],
            CoreError::KnifeUnclear,
        ),
        (vec![point(4), point(99)], CoreError::NoSuchElement),
        (
            vec![point(4), on_edge([4, 6], 0.5)],
            CoreError::NoSuchElement,
        ),
        (
            vec![point(4), on_edge([6, 7], 1.5)],
            CoreError::NoSuchElement,
        ),
        (
            vec![point(4), on_edge([6, 7], f64::NAN)],
            CoreError::NoSuchElement,
        ),
        (
            vec![point(4), inside(1, [0.0, 0.0, 0.5])],
            CoreError::NoSuchElement,
        ),
        (
            vec![point(4), inside(1, [3.0, 0.0, 1.0])],
            CoreError::NoSuchElement,
        ),
        (
            vec![point(4), inside(17, [0.0, 0.0, 1.0])],
            CoreError::NoSuchElement,
        ),
        (vec![], CoreError::KnifeCutsNothing),
        (vec![point(4)], CoreError::KnifeCutsNothing),
        (vec![point(4), point(5)], CoreError::KnifeCutsNothing),
        // An X inside one face.
        (
            vec![point(4), point(6), point(5), point(7)],
            CoreError::KnifeCrosses,
        ),
    ];
    for (path, expected) in cases {
        assert_eq!(
            fails(&mut session, knife(&path, DOWN)),
            expected,
            "{path:?}"
        );
    }
    let nowhere = knife(&[point(4), point(6)], [0.0; 3]);
    assert_eq!(fails(&mut session, nowhere), CoreError::NoDirection);
}

#[test]
fn odd_meshes_are_cut_as_well() {
    // Through the two triangles that lie flat; the third stands on their common edge.
    let mut session = edit(three_at_one_edge(), Transform::default());
    let path = [on_edge([1, 2], 0.5), on_edge([0, 3], 0.5)];
    let slanted = [0.1, 0.0, -1.0];
    run(&mut session, knife(&path, slanted));
    assert_eq!(mesh(&session).face_count(), 5);
    // The cap of a cylinder, from one side to the other.
    let mut session = edit(cylinder(), Transform::default());
    let top = mesh(&session)
        .faces()
        .position(|face| face.len() == 12 && mesh(&session).points()[face[0] as usize][2] > 0.5);
    let cap = mesh(&session).face(top.unwrap()).unwrap().to_vec();
    run(
        &mut session,
        knife(&[on_edge([cap[0], cap[1]], 0.5), point(cap[7])], DOWN),
    );
    assert!(is_closed(mesh(&session)));
    assert_eq!(mesh(&session).face_count(), 15);
    // Of two bodies that touch in a point only the one is cut.
    let mut session = edit(hourglass(), Transform::default());
    run(&mut session, knife(&[point(4), point(6)], DOWN));
    assert_eq!(mesh(&session).face_count(), 13);
    assert!(is_closed(mesh(&session)));
    let mut session = edit(with_loose_parts(), Transform::default());
    run(&mut session, knife(&[point(0), point(2)], DOWN));
    assert_eq!(counts(mesh(&session)), (7, 7, 2));
}

#[test]
fn with_mirror_editing_the_other_side_is_cut_too() {
    let mut session = edit_cube();
    run(&mut session, Command::SetMirror { on: true });
    let start = mesh(&session).clone();
    let corner = |place| at(&start, place);
    let front = [corner([0.5, -0.5, 1.0]), corner([-0.5, -0.5, 1.0])];
    let right = [corner([0.5, -0.5, 1.0]), corner([0.5, 0.5, 1.0])];
    let path = [on_edge(front, 0.3), on_edge(right, 0.4)];
    run(&mut session, knife(&path, DOWN));
    assert_eq!(counts(mesh(&session)), (12, 18, 8));
    assert!(is_closed(mesh(&session)));
    assert_eq!(selected(&session).len(), 1);
    // From the middle to both corners at the back.
    session.undo().unwrap().unwrap();
    let back = corner([0.5, 0.5, 1.0]);
    run(
        &mut session,
        knife(&[on_edge(front, 0.5), point(back)], DOWN),
    );
    assert_eq!(counts(mesh(&session)), (9, 15, 8));
    assert!(is_closed(mesh(&session)));
    // A path that is its own mirror image is cut once.
    let mut session = edit_cube();
    run(&mut session, Command::SetMirror { on: true });
    let left = [corner([-0.5, -0.5, 1.0]), corner([-0.5, 0.5, 1.0])];
    let across = [on_edge(left, 0.4), on_edge(right, 0.4)];
    run(&mut session, knife(&across, DOWN));
    assert_eq!(counts(mesh(&session)), (10, 15, 7));
}

#[test]
fn the_window_learns_which_place_is_meant() {
    let session = edit(cube(1.0).unwrap(), crooked());
    let (mut found, mut memory) = (vec![], KnifeMemory::default());
    let eye = crooked().apply([0.3, -0.4, 5.0]).map(f64::from);
    let mut path = vec![];
    for place in [
        [-0.499, -0.5, 1.0],
        [0.1, 0.2, 1.0],
        [0.5, 0.01, 1.0],
        [0.5, 0.3, 1.0],
    ] {
        let target = space::exact(crooked().apply(place));
        let direction = (target - glam::DVec3::from(eye)).normalize();
        let ray = Ray {
            origin: eye,
            direction: direction.into(),
        };
        let sight = Sight {
            eye: Some(eye),
            direction: direction.into(),
            through: false,
        };
        let hit = session
            .document()
            .knife_query(ray, 0.01, sight)
            .unwrap()
            .unwrap();
        found.push(match hit.place {
            KnifePlace::Point { .. } => "point",
            KnifePlace::Edge { share: 0.5, .. } => "middle",
            KnifePlace::Edge { .. } => "edge",
            KnifePlace::Face { .. } => "face",
        });
        path.push(hit.place);
        if path.len() == 3 {
            let line = session.document();
            let line = line.knife_line(&path, sight, &mut memory).unwrap();
            assert_eq!(line.len(), 4);
            let mut session = edit(cube(1.0).unwrap(), crooked());
            let command = Command::Knife {
                path: path.clone(),
                eye: sight.eye,
                direction: sight.direction,
            };
            run(&mut session, command);
            assert_eq!(counts(mesh(&session)), (10, 15, 7));
            // The edge is in two parts now, whatever the memory knows about the mesh before.
            let line = session.document().knife_line(&path, sight, &mut memory);
            assert!(line.is_err());
        }
    }
    assert_eq!(found, ["point", "face", "middle", "edge"]);
}

/// What every movement of the pointer costs: one query, and one line from the last place.
/// Run with `cargo test --release -p polyfinch-core -- --ignored --nocapture measure_the_knife`.
#[test]
#[ignore = "only measures"]
fn measure_the_knife() {
    let shape = Shape::Sphere {
        radius: 0.5,
        segments: 256,
        rings: 200,
    };
    let eye = [2.0, -2.0, 1.5];
    let look = |[x, y]: [f64; 2]| {
        let target = glam::DVec3::new(x, y, 0.5);
        let direction = (target - glam::DVec3::from(eye)).normalize().into();
        let ray = Ray {
            origin: eye,
            direction,
        };
        let sight = Sight {
            eye: Some(eye),
            direction,
            through: false,
        };
        (ray, sight)
    };
    for on in [false, true] {
        let mut session = edit(shape.mesh().unwrap(), Transform::default());
        run(&mut session, Command::SetMirror { on });
        let document = session.document();
        let timed = |name: &str, work: &dyn Fn()| {
            let start = std::time::Instant::now();
            (0..50).for_each(|_| work());
            println!("mirror {on}, {name}: {:?}", start.elapsed() / 50);
        };
        let place = |at: [f64; 2]| {
            let (ray, sight) = look(at);
            let hit = document.knife_query(ray, 0.01, sight).unwrap();
            hit.unwrap().place
        };
        timed("query", &|| _ = place([0.21, -0.12]));
        // The eye of both is the same, and the direction does not matter then.
        let (path, sight) = ([place([-0.2, -0.3]), place([0.3, 0.2])], look([0.0; 2]).1);
        let memory = std::cell::RefCell::new(KnifeMemory::default());
        let line = || {
            document
                .knife_line(&path, sight, &mut memory.borrow_mut())
                .unwrap()
        };
        println!(
            "{} triangles, {} pieces",
            mesh(&session).triangle_count(),
            line().len() / 2
        );
        timed("line", &|| _ = line());
        timed("line, without the memory", &|| {
            memory.take();
            line();
        });
        let start = std::time::Instant::now();
        run(
            &mut session.clone(),
            Command::Knife {
                path: path.to_vec(),
                eye: Some(eye),
                direction: sight.direction,
            },
        );
        println!("mirror {on}, cut: {:?}", start.elapsed());
    }
}

/// Paths between places anywhere, seen from anywhere.
fn any_place() -> impl Strategy<Value = (u8, prop::sample::Index, f64, bool)> {
    (
        0..3_u8,
        any::<prop::sample::Index>(),
        0.0..=1.0_f64,
        any::<bool>(),
    )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(400), failure_persistence: None, ..Default::default() })]

    /// The surface stays as large as it was, and a closed body stays closed.
    #[test]
    fn any_path_leaves_the_shape_alone(
        shape in 0..6_usize,
        paths in prop::collection::vec(prop::collection::vec(any_place(), 2..5), 1..4),
        eye in prop::array::uniform3(-4.0_f64..4.0),
        is_flat in any::<bool>(),
        mirror in any::<bool>(),
    ) {
        let transform = if shape % 2 == 0 { Transform::default() } else { crooked() };
        let mut session = edit(all_meshes().swap_remove(shape), transform);
        let _ = session.execute(Command::SetMirror { on: mirror });
        let (area, closed) = (surface(mesh(&session)), is_closed(mesh(&session)));
        for path in paths {
            let start = mesh(&session).clone();
            let topology = Topology::of(&start);
            let space = Space::of(transform);
            let places = path.into_iter().map(|(kind, pick, share, is_middle)| match kind {
                0 => point(pick.index(start.point_count()) as u32),
                1 => {
                    let edge = topology.ends(pick.index(topology.edge_count()) as u32);
                    on_edge(edge, if is_middle { 0.5 } else { share })
                }
                _ => {
                    // Somewhere in the triangle at a corner; outside if it bends inwards.
                    let corner = pick.index(start.corner_count()) as u32;
                    let ends = [topology.previous(corner), corner, topology.next(corner)];
                    let [a, b, c] = ends.map(|it| space.to_world(start.points()[topology.point(it) as usize]));
                    let place = b.lerp(a.lerp(c, share), 0.6);
                    KnifePlace::Face { face: topology.face(corner), place: place.into() }
                }
            });
            let direction = (-glam::DVec3::from(eye)).into();
            let command = Command::Knife {
                path: places.collect(),
                eye: (!is_flat).then_some(eye),
                direction,
            };
            let before = session.document().clone();
            match session.execute(command) {
                Ok(_) => {
                    check(session.document());
                    let mesh = mesh(&session);
                    prop_assert!((surface(mesh) - area).abs() < 1e-4, "{} {}", surface(mesh), area);
                    prop_assert!(!closed || is_closed(mesh));
                }
                Err(_) => prop_assert_eq!(session.document(), &before),
            }
        }
    }

    /// Rings of any form around the middle of a face, one inside the other.
    #[test]
    fn any_ring_leaves_the_shape_alone(
        rings in prop::collection::vec(prop::collection::vec(0.3_f64..1.0, 3..9), 1..4),
        turn in 0.0..std::f64::consts::TAU,
        is_crooked in any::<bool>(),
        is_turned in any::<bool>(),
    ) {
        let transform = if is_crooked { crooked() } else { Transform::default() };
        let mut session = edit(cube(1.0).unwrap(), transform);
        let space = Space::of(transform);
        let mut size = 0.49;
        for (index, ring) in rings.into_iter().enumerate() {
            let count = ring.len();
            let mut path: Vec<_> = ring.iter().zip(0..).map(|(&away, at)| {
                let angle = turn + std::f64::consts::TAU * f64::from(at) / count as f64;
                let away = away * size;
                let place = glam::DVec3::new(angle.cos() * away, angle.sin() * away, 1.0);
                // After the first cut the innermost ring is the face that has the middle.
                KnifePlace::Face { face: 0, place: space.to_world_exact(place).into() }
            }).collect();
            if is_turned { path.reverse(); }
            path.push(path[0]);
            let start = mesh(&session).clone();
            let down = turned([0.0, 0.0, -1.0], transform);
            let line = crate::picking::Line {
                origin: glam::DVec3::new(0.0, 0.0, 2.0),
                direction: glam::DVec3::NEG_Z,
            };
            let (_, inner) = crate::picking::first_face(&start, line, f64::INFINITY).unwrap();
            for place in &mut path {
                if let KnifePlace::Face { face, .. } = place { *face = inner; }
            }
            run(&mut session, knife(&path, down));
            let mesh = mesh(&session);
            prop_assert_eq!(mesh.face_count(), 6 + 2 * (index + 1));
            prop_assert!(is_closed(mesh));
            prop_assert!((surface(mesh) - 6.0).abs() < 1e-4);
            prop_assert_eq!(selected(&session).len(), count);
            // The next one fits into every star with such rays.
            size *= 0.3 * (std::f64::consts::PI / 3.0).cos() * 0.9;
        }
    }
}
