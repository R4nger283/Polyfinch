use glam::{DVec2, DVec3};
use proptest::prelude::*;

use super::*;
use crate::ahead::make_ahead;
use crate::command::Command;
use crate::edit::{ElementKind, Elements, SelectHow};
use crate::file::Parcel;
use crate::session::Session;
use crate::shapes::Shape;

const TURNED: Shape = Shape::Cylinder {
    radius: 0.5,
    height: 2.0,
    segments: 32,
};
const BALL: Shape = Shape::Sphere {
    radius: 0.5,
    segments: 32,
    rings: 16,
};

fn unwrapped(shape: Shape) -> (MeshData, Unwrapped) {
    let mesh = shape.mesh().unwrap();
    let flat = unwrap(&mesh);
    (mesh, flat)
}

/// The corners of each face, in space and in the picture; there in the unit of the mesh.
fn faces(mesh: &MeshData, flat: &Unwrapped) -> Vec<Vec<(DVec3, DVec2)>> {
    let place = |corner: usize| DVec2::from(flat.places[corner].map(f64::from)) * flat.side;
    let mut first = 0;
    let face = |points: &[u32]| {
        let start = first;
        first += points.len();
        let points = points.iter().enumerate();
        points
            .map(|(index, &point)| {
                let position = mesh.points()[point as usize].map(f64::from);
                (DVec3::from(position), place(start + index))
            })
            .collect()
    };
    mesh.faces().map(face).collect()
}

/// How many times as long every side is as it should be, the shortest first.
fn stretches(mesh: &MeshData, flat: &Unwrapped) -> Vec<f64> {
    let sides = faces(mesh, flat).into_iter().flat_map(|face| {
        let next = face.iter().copied().cycle().skip(1);
        let pairs: Vec<_> = face.iter().copied().zip(next).collect();
        let ratio = |((p, a), (q, b)): ((DVec3, DVec2), _)| a.distance(b) / p.distance(q);
        pairs.into_iter().map(ratio)
    });
    let mut sides: Vec<f64> = sides.collect();
    sides.sort_by(f64::total_cmp);
    sides
}

/// How many times as long the longest side is as it should be, or the other way round.
fn most_stretched(mesh: &MeshData, flat: &Unwrapped) -> f64 {
    let sides = stretches(mesh, flat).into_iter();
    sides.fold(1.0, |most, ratio| most.max(ratio).max(1.0 / ratio))
}

/// The middle of every face lies in no other one, and all are the right way round.
fn check_nothing_overlaps(mesh: &MeshData, flat: &Unwrapped) {
    let faces = faces(mesh, flat);
    let triangles: Vec<(usize, [DVec2; 3])> = (0..)
        .zip(&faces)
        .flat_map(|(number, face)| {
            let fan = 2..face.len();
            fan.map(move |last| (number, [face[0].1, face[last - 1].1, face[last].1]))
        })
        .collect();
    let turn = |a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(c - a);
    for &(number, [a, b, c]) in &triangles {
        assert!(turn(a, b, c) > 0.0, "face {number} is upside down");
        let middle = (a + b + c) / 3.0;
        for &(other, [a, b, c]) in &triangles {
            let is_inside = [(a, b), (b, c), (c, a)]
                .iter()
                .all(|&(from, to)| turn(from, to, middle) > 0.0);
            assert!(other == number || !is_inside, "{number} lies on {other}");
        }
    }
}

#[test]
fn every_side_of_a_box_is_a_piece() {
    let (mesh, flat) = unwrapped(Shape::Cube { size: 2.0 });
    assert_eq!(flat.island_count, 6);
    assert!(most_stretched(&mesh, &flat) < 1.001);
    check_nothing_overlaps(&mesh, &flat);
}

#[test]
fn the_wall_of_a_cylinder_becomes_one_strip() {
    let (mesh, flat) = unwrapped(TURNED);
    assert_eq!(flat.island_count, 3);
    assert!(most_stretched(&mesh, &flat) < 1.001);
    check_nothing_overlaps(&mesh, &flat);
    // Eight sides still look round.
    let (_, flat) = unwrapped(Shape::Cylinder {
        radius: 0.5,
        height: 2.0,
        segments: 8,
    });
    assert_eq!(flat.island_count, 3);
}

#[test]
fn a_cone_is_cut_up_to_its_tip() {
    let (mesh, flat) = unwrapped(Shape::Cone {
        radius: 0.5,
        height: 1.5,
        segments: 32,
    });
    assert_eq!(flat.island_count, 2);
    assert!(most_stretched(&mesh, &flat) < 1.001);
    check_nothing_overlaps(&mesh, &flat);
}

#[test]
fn what_is_round_in_all_directions_comes_in_a_few_pieces() {
    let ring = Shape::Torus {
        radius: 1.0,
        tube_radius: 0.35,
        segments: 48,
        tube_segments: 16,
    };
    for (shape, most) in [(BALL, 8), (ring, 12)] {
        let (mesh, flat) = unwrapped(shape);
        assert!(
            flat.island_count <= most,
            "{shape:?}: {}",
            flat.island_count
        );
        let stretched = most_stretched(&mesh, &flat);
        assert!(stretched < 1.5, "{shape:?}: {stretched}");
        check_nothing_overlaps(&mesh, &flat);
    }
}

#[test]
fn up_stays_up() {
    let (mesh, flat) = unwrapped(TURNED);
    for face in faces(&mesh, &flat).iter().filter(|face| face.len() == 4) {
        for (a, b) in face.iter().zip(face.iter().cycle().skip(1)) {
            let [rise, risen] = [(b.0 - a.0).z, (b.1 - a.1).y];
            assert!((rise - risen).abs() < 1e-3, "{rise} became {risen}");
        }
    }
}

/// The edges that go up, and all others.
fn uprights(mesh: &MeshData) -> (Vec<[u32; 2]>, Vec<[u32; 2]>) {
    let topology = Topology::of(mesh);
    let edges = topology.edges().iter().copied();
    let height = |point: u32| mesh.points()[point as usize][2];
    edges.partition(|&[a, b]| (height(a) - height(b)).abs() > 1e-3)
}

#[test]
fn a_shape_with_seams_is_cut_there_and_nowhere_else() {
    let mesh = TURNED.mesh().unwrap();
    let (up, rims) = uprights(&mesh);
    let sewn = |ups: usize, rims: &[[u32; 2]]| {
        let mesh = mesh.clone().with_seams([&up[..ups], rims].concat());
        let mesh = mesh.unwrap();
        let flat = unwrap(&mesh);
        (mesh, flat)
    };
    // Two discs, and the wall in so many strips.
    for ups in [1, 2, 5] {
        let (mesh, flat) = sewn(ups, &rims);
        assert_eq!(flat.island_count, ups + 2);
        assert!(most_stretched(&mesh, &flat) < 1.001, "{ups}");
        check_nothing_overlaps(&mesh, &flat);
    }
    // Nobody has cut the wall open, and it is a strip all the same.
    let (mesh, flat) = sewn(0, &rims);
    assert_eq!(flat.island_count, 3);
    assert!(most_stretched(&mesh, &flat) < 1.001);
    check_nothing_overlaps(&mesh, &flat);
}

/// The edges between the points of which this is true.
fn edges_along(mesh: &MeshData, is_there: impl Fn(DVec3) -> bool) -> Vec<[u32; 2]> {
    let is_there = |&point: &u32| is_there(mesh.points()[point as usize].map(f64::from).into());
    let topology = Topology::of(mesh);
    let edges = topology.edges().iter().copied();
    edges.filter(|edge| edge.iter().all(is_there)).collect()
}

#[test]
fn a_ring_cut_through_once_becomes_a_strip() {
    let mesh = Shape::Torus {
        radius: 2.0,
        tube_radius: 0.2,
        segments: 24,
        tube_segments: 12,
    }
    .mesh()
    .unwrap();
    let through = edges_along(&mesh, |at| at.x > 0.0 && at.y.abs() < 1e-3);
    assert_eq!(through.len(), 12);
    let sewn = mesh.clone().with_seams(through).unwrap();
    let flat = unwrap(&sewn);
    assert_eq!(flat.island_count, 1);
    check_nothing_overlaps(&sewn, &flat);
    // A lid cut out of it leaves the hole in the middle: that does not lie flat, whatever one does.
    let lid = mesh.faces().next().unwrap();
    let lid = (0..4)
        .map(|side| [lid[side], lid[(side + 1) % 4]])
        .collect();
    let sewn = mesh.with_seams(lid).unwrap();
    let flat = unwrap(&sewn);
    assert!(flat.island_count > 2, "{}", flat.island_count);
    check_nothing_overlaps(&sewn, &flat);
}

/// The surface of some cubes with sides of 1, where nothing lies between two of them.
fn of_cubes(cubes: &[[i32; 3]]) -> MeshData {
    let mut points: Vec<[i32; 3]> = vec![];
    let mut corners = vec![];
    for &cube in cubes {
        for axis in 0..3 {
            for is_far in [0, 1] {
                let mut next = cube;
                next[axis] += 2 * is_far - 1;
                if cubes.contains(&next) {
                    continue;
                }
                let mut around = [[0, 0], [1, 0], [1, 1], [0, 1]];
                if is_far == 0 {
                    around.reverse();
                }
                for [right, up] in around {
                    let mut point = cube;
                    point[axis] += is_far;
                    point[(axis + 1) % 3] += right;
                    point[(axis + 2) % 3] += up;
                    let known = points.iter().position(|&it| it == point);
                    corners.push(known.unwrap_or(points.len()) as u32);
                    if known.is_none() {
                        points.push(point);
                    }
                }
            }
        }
    }
    let points = points.iter().map(|point| point.map(|it| it as f32));
    let starts = (0..=corners.len() as u32 / 4).map(|face| 4 * face);
    MeshData::new(points.collect(), starts.collect(), corners).unwrap()
}

#[test]
fn trousers_are_opened_along_both_legs() {
    let legs = (0..5).flat_map(|height| [[0, 0, height], [2, 0, height]]);
    let waist = (5..8).flat_map(|height| (0..3).map(move |x| [x, 0, height]));
    let cubes: Vec<_> = legs.chain(waist).collect();
    let mesh = of_cubes(&cubes);
    let is_open = |at: DVec3| at.z == 0.0 || at.z == 8.0;
    let mut hems = edges_along(&mesh, is_open);
    // Not those that lie across the waist.
    hems.retain(|edge| {
        let [a, b] = edge.map(|it| mesh.points()[it as usize]);
        a[2] == 0.0 || a[1] == b[1] || a[0] == 0.0 || a[0] == 3.0
    });
    let sewn = mesh.with_seams(hems).unwrap();
    let flat = unwrap(&sewn);
    assert_eq!(flat.island_count, 4);
    // Between the legs it bends both ways and has to shrink. The rest is nearly as large as it is.
    let sides = stretches(&sewn, &flat);
    let [short, long] = [1, 9].map(|tenth| sides[sides.len() * tenth / 10]);
    assert!(short > 0.5 && long < 1.4, "{short} {long}");
}

#[test]
fn a_hole_in_something_flat_stays_a_hole() {
    // The top of a flat box with a grid on it, without the face in the middle.
    let point = |index: u32| [(index % 4) as f32, (index / 4) as f32, 0.0];
    let faces = (0..9).filter(|&face| face != 4);
    let corners: Vec<u32> = faces
        .flat_map(|face| {
            let first = face / 3 * 4 + face % 3;
            [first, first + 1, first + 5, first + 4]
        })
        .collect();
    let starts = (0..=8).map(|face| 4 * face).collect();
    let mesh = MeshData::new((0..16).map(point).collect(), starts, corners).unwrap();
    let outside = mesh.clone().with_seams(vec![[0, 1]]).unwrap();
    let flat = unwrap(&outside);
    assert!(most_stretched(&outside, &flat) < 1.001);
    let laid = mesh.with_uvs(flat.places).unwrap();
    let topology = Topology::of(&laid);
    let mut inside = (0..topology.edge_count() as u32).filter(|&it| !topology.is_open(it));
    assert!(inside.all(|edge| meets_in_picture(&topology, edge).is_some()));
}

#[test]
fn seams_that_do_not_open_a_body_are_not_its_only_cuts() {
    let mesh = TURNED.mesh().unwrap();
    let (up, _) = uprights(&mesh);
    // Both sides of a single edge have the same ends: there is nothing to unfold yet.
    for ups in [1, 2, 5] {
        let mesh = mesh.clone().with_seams(up[..ups].to_vec()).unwrap();
        let flat = unwrap(&mesh);
        assert_eq!(flat.island_count, ups + 2);
        assert!(most_stretched(&mesh, &flat) < 1.001, "{ups}");
        check_nothing_overlaps(&mesh, &flat);
        let laid = mesh.clone().with_uvs(flat.places).unwrap();
        let topology = Topology::of(&laid);
        for [a, b] in mesh.seams() {
            let edge = topology.edge_between(a, b).unwrap();
            assert_eq!(meets_in_picture(&topology, edge), None);
        }
    }
}

#[test]
fn a_box_unfolds_to_a_cross() {
    let mesh = Shape::Cube { size: 2.0 }.mesh().unwrap();
    let (up, rims) = uprights(&mesh);
    let is_top = |edge: &&[u32; 2]| edge.iter().all(|&it| mesh.points()[it as usize][2] > 1.0);
    // The cover stays on one side.
    let top: Vec<_> = rims.iter().filter(is_top).copied().skip(1).collect();
    assert_eq!((up.len(), top.len()), (4, 3));
    let sewn = mesh.clone().with_seams([up, top].concat()).unwrap();
    let flat = unwrap(&sewn);
    assert_eq!(flat.island_count, 1);
    assert!(most_stretched(&sewn, &flat) < 1.001);
    check_nothing_overlaps(&sewn, &flat);
}

#[test]
fn a_mesh_shows_how_it_was_laid_out() {
    let shapes = [Shape::Cube { size: 2.0 }, TURNED, BALL];
    for layout in [Layout::Pieces, Layout::Square] {
        for shape in shapes {
            let mesh = shape.mesh().unwrap();
            assert_eq!(mesh.laid(), None);
            let count = unwrap(&mesh).island_count;
            let laid =
                laid_out(&mesh, Way::new(Task::LayOut(layout), &Transform::default())).unwrap();
            let by_hand = false;
            assert_eq!(laid.laid(), Some(Laid { layout, by_hand }));
            // Only the square has to be written down: other programs lay it out too.
            assert_eq!(laid.laid_unseen().is_some(), layout == Layout::Square);
            let mut found = shown::pieces(&Topology::of(&laid));
            found.sort_unstable();
            found.dedup();
            assert_eq!(found.len(), count);
        }
    }
}

/// It has no way to lie flat, and nobody has said where to cut it.
#[test]
fn a_body_without_seams_beside_one_with_some_is_cut_by_its_shape() {
    let mut document = Document::default();
    let cube = Shape::Cube { size: 1.0 }.mesh().unwrap();
    let (up, rims) = uprights(&cube);
    let cube = cube.with_seams([up, rims].concat()).unwrap();
    let cube = document.add_mesh_object("a", cube, Transform::default());
    let place = Transform::at([3.0, 0.0, 0.0]);
    let ball = document.add_mesh_object("b", BALL.mesh().unwrap(), place);
    let mut session = Session::new(document);
    let (objects, into) = (vec![cube, ball], cube);
    session
        .execute(Command::JoinObjects { objects, into })
        .unwrap();
    let mesh = session.document().mesh_of(cube).unwrap();
    let flat = unwrap(mesh);
    assert!(flat.island_count > 7, "{}", flat.island_count);
    check_nothing_overlaps(mesh, &flat);
}

#[test]
fn the_same_mesh_is_always_laid_out_in_the_same_way() {
    let [first, second] = [unwrapped(BALL), unwrapped(BALL)];
    assert_eq!(first.1, second.1);
}

#[test]
fn whatever_a_mesh_may_be_has_a_place() {
    let points = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, -1.0, 0.0],
        [2.0, 0.0, 0.0],
    ];
    // Three faces at one edge, and one without any area.
    let corners = vec![0, 1, 2, 0, 1, 3, 0, 1, 4, 0, 1, 5];
    let odd = MeshData::new(points.clone(), vec![0, 3, 6, 9, 12], corners).unwrap();
    // Nothing but a face without any area.
    let line = MeshData::new(points, vec![0, 3], vec![0, 1, 5]).unwrap();
    let empty = MeshData::new(vec![], vec![0], vec![]).unwrap();
    for mesh in [odd, line, empty] {
        let flat = unwrap(&mesh);
        assert_eq!(flat.places.len(), mesh.corner_count());
        assert_eq!(flat.islands.len(), mesh.face_count());
        let mut places = flat.places.iter().flatten();
        assert!(places.all(|place| (0.0..=1.0).contains(place)));
        assert!(flat.side > 0.0);
    }
}

/// A cube that is four times as long as wide, and a linked copy of it.
fn stretched_pair() -> (Session, [ObjectId; 2]) {
    let mut document = Document::default();
    let cube = Shape::Cube { size: 1.0 }.mesh().unwrap();
    let transform = crate::transform::Transform {
        scale: [4.0, 1.0, 1.0],
        ..Default::default()
    };
    let long = document.add_mesh_object("a", cube, transform);
    let mut session = Session::new(document);
    let copy = Command::DuplicateObjects {
        objects: vec![long],
        offset: [0.0, 5.0, 0.0],
        linked: true,
    };
    session.execute(copy).unwrap();
    let ids: Vec<_> = session.document().object_ids().collect();
    (session, [ids[0], ids[1]])
}

#[test]
fn a_stretched_object_shows_no_stretched_picture() {
    // In pieces a metre is a metre.
    assert!((ratio_on_stretched(Layout::Pieces) - 1.0).abs() < 1e-4);
    assert!(ratio_on_stretched(Layout::Square) < 1.0);
}

/// How long something is in the picture that is a metre long on the surface.
fn ratio_on_stretched(layout: Layout) -> f64 {
    let (mut session, [long, copy]) = stretched_pair();
    let before = session.document().clone();
    let unwrap = Command::UnwrapObjects {
        objects: vec![long, copy],
        layout,
    };
    session.execute(unwrap.clone()).unwrap();
    let document = session.document();
    assert_eq!(
        document.object(long).unwrap().mesh,
        document.object(copy).unwrap().mesh
    );
    let mesh = document.mesh_of(long).unwrap();
    assert_eq!(mesh.points(), before.mesh_of(long).unwrap().points());
    let scale = DVec3::new(4.0, 1.0, 1.0);
    let mut ratios = vec![];
    for (number, face) in mesh.faces().enumerate() {
        let shown: Vec<_> = mesh
            .uvs_of(number)
            .iter()
            .map(|uv| uv.map(f64::from))
            .collect();
        for side in 0..face.len() {
            let next = (side + 1) % face.len();
            let place = |at: usize| {
                let point = mesh.points()[face[at] as usize].map(f64::from);
                DVec3::from(point) * scale
            };
            let length = place(side).distance(place(next));
            ratios.push(DVec2::from(shown[side]).distance(shown[next].into()) / length);
        }
    }
    let first = ratios[0];
    let is_same = |ratio: &f64| (ratio / first - 1.0).abs() < 1e-4;
    assert!(ratios.iter().all(is_same), "{ratios:?}");

    // Once more changes nothing, and there is one step to take back.
    session.execute(unwrap).unwrap();
    session.undo().unwrap();
    assert_eq!(*session.document(), before);
    first
}

#[test]
fn up_is_up_however_the_object_was_turned() {
    let quarter = std::f32::consts::FRAC_PI_2;
    let turns = [
        Quat::IDENTITY,
        Quat::from_rotation_x(quarter),
        Quat::from_rotation_x(-quarter),
        Quat::from_rotation_x(2.0 * quarter),
        Quat::from_rotation_y(quarter),
        Quat::from_rotation_y(-quarter),
        Quat::from_rotation_z(0.7) * Quat::from_rotation_x(quarter),
    ];
    let cube = Shape::Cube { size: 1.0 }.mesh().unwrap();
    for turn in turns {
        let transform = Transform {
            rotation: turn.to_array(),
            scale: [3.0, 2.0, 1.0],
            ..Transform::default()
        };
        let mesh = laid_out(&cube, Way::new(Task::LayOut(Layout::Pieces), &transform)).unwrap();
        let mut walls = 0;
        for (number, face) in mesh.faces().enumerate() {
            let height = |&point: &u32| {
                let point = Vec3::from(mesh.points()[point as usize]);
                (turn * (point * Vec3::from(transform.scale))).z
            };
            let heights: Vec<_> = face.iter().map(height).collect();
            let middle = heights.iter().sum::<f32>() / 4.0;
            if heights.iter().all(|height| (height - middle).abs() < 1e-4) {
                continue;
            }
            walls += 1;
            for (height, [_, up]) in heights.iter().zip(mesh.uvs_of(number)) {
                assert!((height - middle - up).abs() < 1e-4, "{turn}: {heights:?}");
            }
        }
        assert_eq!(walls, 4, "{turn}");
    }
}

#[test]
fn what_only_leans_has_its_picture_along_its_edges() {
    for angle in [0.0, 0.3, -0.7, std::f32::consts::FRAC_PI_4] {
        for lean in [Quat::from_rotation_x(angle), Quat::from_rotation_y(angle)] {
            assert_eq!(upmost_axis(lean), Vec3::Z, "{angle}");
        }
    }
    assert_eq!(upmost_axis(Quat::from_rotation_x(1.2)), Vec3::Y);
}

#[test]
fn every_piece_lies_around_the_middle_of_the_picture() {
    let box_mesh = Shape::Cube { size: 2.0 }.mesh().unwrap();
    let way = Way::new(Task::LayOut(Layout::Pieces), &Transform::default());
    let mesh = laid_out(&box_mesh, way).unwrap();
    for face in 0..mesh.face_count() {
        let mut places: Vec<_> = mesh.uvs_of(face).to_vec();
        places.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let expected = [[-1.0, -1.0], [-1.0, 1.0], [1.0, -1.0], [1.0, 1.0]];
        for (place, expected) in places.iter().zip(expected) {
            assert!(DVec2::from(place.map(f64::from)).distance(expected.into()) < 1e-6);
        }
    }
}

#[test]
fn somebody_else_can_do_it_beforehand() {
    let (mut session, objects) = stretched_pair();
    let unwrap = Command::UnwrapObjects {
        objects: objects.to_vec(),
        layout: Layout::Pieces,
    };
    // Whoever has time does it at once.
    assert_eq!(session.prepare(&unwrap), Ok(None));
    session.let_effects_wait(1_000_000);
    assert_eq!(session.prepare(&unwrap), Ok(None));

    session.let_effects_wait(0);
    let mut alone = session.clone();
    let old = session.prepare(&unwrap).unwrap().unwrap();
    let question = session.prepare(&unwrap).unwrap().unwrap();
    let answer_to = |question: &Parcel| {
        let answer = make_ahead(&question.to_vec()[..], &|_| ()).unwrap();
        answer.to_vec()
    };
    session.take_prepared(&answer_to(&old)[..]).unwrap();
    let is_unknown = session.prepare(&unwrap).unwrap().is_some();
    assert!(is_unknown, "an answer to an earlier question");
    // That was one more.
    session.take_prepared(&answer_to(&question)[..]).unwrap();
    let question = session.prepare(&unwrap).unwrap().unwrap();
    session.take_prepared(&answer_to(&question)[..]).unwrap();
    assert_eq!(session.prepare(&unwrap), Ok(None));

    session.execute(unwrap.clone()).unwrap();
    alone.execute(unwrap).unwrap();
    assert_eq!(session.document(), alone.document());
    assert_eq!(session.take_journal(), alone.take_journal());
    let damaged = session.take_prepared(&[1, 2, 3][..]);
    assert!(damaged.is_err());
}

#[test]
fn what_a_new_seam_changes_can_be_done_beforehand() {
    let mut document = Document::default();
    let mesh = TURNED.mesh().unwrap();
    let edge = uprights(&mesh).0[0];
    let object = document.add_mesh_object("a", mesh, Transform::default());
    let mut session = Session::new(document);
    let kind = ElementKind::Edges;
    let elements = Elements::Edges(vec![edge]);
    let how = SelectHow::default();
    for command in [
        Command::StartEditing { object, kind },
        Command::SelectElements { elements, how },
    ] {
        session.execute(command).unwrap();
    }
    session.let_effects_wait(0);
    let seam = Command::SetSeam { is_seam: true };
    // Nothing has been laid out yet.
    assert_eq!(session.prepare(&seam), Ok(None));
    let (objects, layout) = (vec![object], Layout::Square);
    let unwrap = Command::UnwrapObjects { objects, layout };
    session.execute(unwrap).unwrap();

    let mut alone = session.clone();
    let question = session.prepare(&seam).unwrap().unwrap();
    let answer = make_ahead(&question.to_vec()[..], &|_| ()).unwrap();
    session.take_prepared(&answer.to_vec()[..]).unwrap();
    assert_eq!(session.prepare(&seam), Ok(None));
    assert_eq!(session.document(), alone.document());
    session.execute(seam.clone()).unwrap();
    alone.execute(seam.clone()).unwrap();
    assert_eq!(session.document(), alone.document());
    // It is one already.
    assert!(session.prepare(&seam).is_err());
}

/// The box around each piece, by its number.
fn piece_boxes(mesh: &MeshData) -> BTreeMap<u32, [DVec2; 2]> {
    let mut boxes = BTreeMap::new();
    for (face, piece) in pieces(&Topology::of(mesh)).into_iter().enumerate() {
        let [low, high] = boxes
            .entry(piece)
            .or_insert([DVec2::INFINITY, DVec2::NEG_INFINITY]);
        for uv in mesh.uvs_of(face) {
            let place = DVec2::from(uv.map(f64::from));
            (*low, *high) = (low.min(place), high.max(place));
        }
    }
    boxes
}

#[test]
fn pieces_go_beside_each_other_as_they_are() {
    let mut document = Document::default();
    let mesh = TURNED.mesh().unwrap();
    let object = document.add_mesh_object("a", mesh, Transform::default());
    let mut session = Session::new(document);
    let (objects, layout) = (vec![object], Layout::Pieces);
    session
        .execute(Command::UnwrapObjects { objects, layout })
        .unwrap();
    let kind = ElementKind::Faces;
    session
        .execute(Command::StartEditing { object, kind })
        .unwrap();
    // One of the two round ends becomes three times as large as the other.
    let before = session.document().mesh_of(object).unwrap().clone();
    let large = before.faces().position(|face| face.len() == 32).unwrap();
    let elements = Elements::Faces(vec![large as u32]);
    let how = SelectHow::default();
    for command in [
        Command::SelectElements { elements, how },
        Command::TransformPlaces {
            offset: [0.0; 2],
            angle: 0.0,
            factor: [3.0; 2],
        },
    ] {
        session.execute(command).unwrap();
    }
    let changed = session.document().mesh_of(object).unwrap().clone();
    let objects = vec![object];
    session.execute(Command::PackPlaces { objects }).unwrap();
    let after = session.document().mesh_of(object).unwrap();
    let (layout, by_hand) = (Layout::Square, true);
    assert_eq!(after.laid(), Some(Laid { layout, by_hand }));
    assert_eq!(after.points(), before.points());

    let [old, new] = [&changed, after].map(|mesh| piece_boxes(mesh));
    assert_eq!(new.len(), 3);
    assert!(old.keys().eq(new.keys()));
    let sizes = |boxes: &BTreeMap<u32, [DVec2; 2]>| -> Vec<DVec2> {
        boxes.values().map(|[low, high]| *high - *low).collect()
    };
    let scale = sizes(&new)[0].x / sizes(&old)[0].x;
    for (old, new) in sizes(&old).into_iter().zip(sizes(&new)) {
        assert!((old * scale).distance(new) < 1e-5, "{old} {new}");
    }
    for [low, high] in new.values() {
        assert!(low.min_element() >= 0.0 && high.max_element() <= 1.0);
    }
    let flat = Unwrapped {
        places: after.uvs().to_vec(),
        islands: pieces(&Topology::of(after)),
        island_count: 3,
        side: 1.0,
    };
    check_nothing_overlaps(after, &flat);
}

#[test]
fn packing_can_be_done_beforehand_too() {
    let (mut session, objects) = stretched_pair();
    let pack = Command::PackPlaces {
        objects: objects.to_vec(),
    };
    // Without places it is the same as laying it out in a square.
    let mut other = session.clone();
    let (objects, layout) = (objects.to_vec(), Layout::Square);
    session.let_effects_wait(0);
    let mut alone = session.clone();
    let question = session.prepare(&pack).unwrap().unwrap();
    let answer = make_ahead(&question.to_vec()[..], &|_| ()).unwrap();
    session.take_prepared(&answer.to_vec()[..]).unwrap();
    assert_eq!(session.prepare(&pack), Ok(None));
    session.execute(pack.clone()).unwrap();
    alone.execute(pack).unwrap();
    assert_eq!(session.document(), alone.document());
    other
        .execute(Command::UnwrapObjects { objects, layout })
        .unwrap();
    assert_eq!(session.document(), other.document());
}

#[test]
fn nothing_selected_is_nothing_to_lay_out() {
    let mut document = Document::default();
    let refused = Command::UnwrapObjects {
        objects: vec![],
        layout: Layout::Pieces,
    }
    .apply(&mut document);
    assert_eq!(refused, Err(CoreError::NothingSelected));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn whatever_the_seams_are_the_surface_keeps_its_size(
        segments in 3_u32..12,
        rings in 2_u32..8,
        seams in proptest::collection::vec(any::<prop::sample::Index>(), 1..60),
    ) {
        let ball = Shape::Sphere { radius: 1.0, segments, rings }.mesh().unwrap();
        let edges = Topology::of(&ball).edges().to_vec();
        let seams = seams.iter().map(|it| *it.get(&edges)).collect();
        let ball = ball.with_seams(seams).unwrap();
        let farthest = in_pieces(&ball).into_iter().flatten().map(f32::abs).fold(0.0, f32::max);
        prop_assert!(farthest < 30.0, "{farthest}");
    }

    #[test]
    fn dented_shapes_are_laid_flat_too(
        segments in 3_u32..24,
        rings in 2_u32..14,
        dents in proptest::collection::vec(-0.2_f32..0.2, 64),
        stretch in 0.2_f32..5.0,
    ) {
        let ball = Shape::Sphere { radius: 1.0, segments, rings }.mesh().unwrap();
        let dented = ball.points().iter().zip(dents.iter().cycle());
        let dented = dented.map(|(&[x, y, z], dent)| {
            let size = 1.0 + dent;
            [x * size * stretch, y * size, z * size]
        });
        // In triangles, because nobody can lay a twisted face flat.
        let mut corners = vec![];
        for face in ball.faces() {
            corners.extend((2..face.len()).flat_map(|last| [face[0], face[last - 1], face[last]]));
        }
        let starts = (0..=corners.len() as u32 / 3).map(|face| 3 * face).collect();
        let mesh = MeshData::new(dented.collect(), starts, corners).unwrap();
        check_nothing_overlaps(&mesh, &unwrap(&mesh));
    }
}
