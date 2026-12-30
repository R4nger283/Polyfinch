use glam::{DVec2, DVec3};
use proptest::prelude::*;

use super::*;
use crate::ahead::make_ahead;
use crate::command::Command;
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
    let flat = unwrap(&mesh, |_| false);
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

/// How many times as long the longest side is as it should be, or the other way round.
fn most_stretched(mesh: &MeshData, flat: &Unwrapped) -> f64 {
    let sides = faces(mesh, flat).into_iter().flat_map(|face| {
        let next = face.iter().copied().cycle().skip(1);
        let pairs: Vec<_> = face.iter().copied().zip(next).collect();
        pairs.into_iter().map(|((p, a), (q, b))| {
            let ratio = a.distance(b) / p.distance(q);
            ratio.max(1.0 / ratio)
        })
    });
    sides.fold(1.0, f64::max)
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

#[test]
fn seams_are_cut_whatever_the_shape() {
    let mesh = TURNED.mesh().unwrap();
    let topology = Topology::of(&mesh);
    // Every second line from the bottom to the top.
    let is_seam = |edge: u32| {
        let ends = topology
            .ends(edge)
            .map(|point| mesh.points()[point as usize]);
        ends[0][2] != ends[1][2] && edge.is_multiple_of(2)
    };
    let seams = (0..topology.edge_count() as u32)
        .filter(|&it| is_seam(it))
        .count();
    let flat = unwrap(&mesh, is_seam);
    assert!(seams > 1);
    assert_eq!(flat.island_count, seams + 2);
    check_nothing_overlaps(&mesh, &flat);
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
        let flat = unwrap(&mesh, |_| false);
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
        let mesh = laid_out(&cube, Way::new(Layout::Pieces, &transform)).unwrap();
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
    let way = Way::new(Layout::Pieces, &Transform::default());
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
        check_nothing_overlaps(&mesh, &unwrap(&mesh, |_| false));
    }
}
