//! The effect that makes do with fewer faces, and the two small ones that belong to it.

use super::*;
use crate::edit::TriangleWay;
use crate::mesh::Look;

fn fewer(share: f32) -> Modifier {
    Modifier::Simplify { share }
}

fn ball(subdivisions: u32) -> MeshData {
    let shape = Shape::Icosphere {
        radius: 1.0,
        subdivisions,
    };
    shape.mesh().unwrap()
}

fn is_about(value: f64, wanted: f64, within: f64) -> bool {
    (value - wanted).abs() <= within * wanted.abs()
}

/// How far the points of one lie from the surface of a ball around the middle of its box.
fn farthest_from_ball(mesh: &MeshData) -> f32 {
    let bounds = mesh.bounds().unwrap();
    let middle: [f32; 3] = std::array::from_fn(|it| (bounds.min[it] + bounds.max[it]) / 2.0);
    let away = |point: &[f32; 3]| {
        let square: f32 = (0..3).map(|it| (point[it] - middle[it]).powi(2)).sum();
        (square.sqrt() - 1.0).abs()
    };
    mesh.points().iter().map(away).fold(0.0, f32::max)
}

#[test]
fn a_ball_stays_a_ball() {
    let ball = ball(4);
    for share in [0.5, 0.1, 0.02] {
        let new = made(fewer(share), &ball);
        let wanted = (ball.face_count() as f32 * share).ceil() as usize;
        assert!(new.face_count() <= wanted && new.face_count() + 2 >= wanted);
        assert!(is_closed(&new));
        // With so few faces it cannot be as round, wherever its points are.
        let within = f64::from(0.004 / share);
        let (now, before) = (volume(&new), volume(&ball));
        assert!(is_about(now, before, within), "{share}: {now} of {before}");
        assert!(farthest_from_ball(&new) < 0.05 + 0.005 / share, "{share}");
    }
}

#[test]
fn flat_faces_need_only_two_triangles() {
    let cube = cube(1.0).unwrap();
    let fine = edit::cut_into_strips(&cube, 0, 6).unwrap().unwrap();
    let fine = edit::cut_into_strips(&fine, 1, 5).unwrap().unwrap();
    let fine = edit::cut_into_strips(&fine, 2, 7).unwrap().unwrap();
    assert!(fine.face_count() > 200);
    let new = made(fewer(0.0), &fine);
    // The last ones would fold the body, so it stays a cube. No corner has moved.
    assert!(is_closed(&new));
    let share = 12.0 / fine.triangle_count() as f32;
    let new = made(fewer(share), &fine);
    assert_eq!((new.face_count(), new.point_count()), (12, 8));
    let old: BTreeSet<_> = cube
        .points()
        .iter()
        .map(|it| it.map(f32::to_bits))
        .collect();
    let near = |point: &[f32; 3]| point.map(|it| (it * 1e5).round() / 1e5 + 0.0);
    let new: BTreeSet<_> = new
        .points()
        .iter()
        .map(|it| near(it).map(f32::to_bits))
        .collect();
    assert_eq!(new, old);
}

#[test]
fn rims_and_sharp_lines_keep_their_shape() {
    let sheet = plane_grid(2.0, 12).unwrap();
    let new = made(fewer(2.0 / 288.0), &sheet);
    assert_eq!((new.face_count(), new.point_count()), (2, 4));
    let size = new.bounds().unwrap().size();
    assert!((size[0] - 2.0).abs() < 1e-5 && (size[1] - 2.0).abs() < 1e-5);

    // A line across the sheet is still one, from side to side.
    let topology = Topology::of(&sheet);
    let is_middle = |point: u32| sheet.points()[point as usize][0].abs() < 1e-6;
    let line = topology.edges().iter().copied();
    let line = line.filter(|edge| edge.iter().all(|&it| is_middle(it)));
    let looks: Vec<_> = line.map(|edge| (edge, Look::Sharp)).collect();
    assert_eq!(looks.len(), 12);
    let marked = sheet.clone().with_edge_looks(looks).unwrap();
    let new = made(fewer(0.05), &marked);
    let length: f32 = new
        .edge_looks()
        .iter()
        .map(|&([a, b], _)| {
            let [a, b] = [a, b].map(|it| new.points()[it as usize]);
            assert!(a[0].abs() < 1e-5 && b[0].abs() < 1e-5);
            (a[1] - b[1]).abs()
        })
        .sum();
    assert!((length - 2.0).abs() < 1e-5, "{length}");
}

#[test]
fn what_hangs_together_oddly_stays_whole() {
    // Three faces at one edge, a loose edge and a loose point.
    let points = [
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [-1.0, 1.0, 0.0],
        [-1.0, -1.0, 0.0],
        [0.0, 0.0, 3.0],
        [5.0, 5.0, 5.0],
    ];
    let odd = mesh(&points, &[&[0, 1, 2], &[0, 1, 3], &[0, 1, 4]]);
    let odd = odd.with_loose_edges(vec![[1, 5]]).unwrap();
    let new = made(fewer(0.1), &odd);
    assert_eq!(new.face_count(), 3);
    assert_eq!(new.points(), odd.points());
    assert_eq!(new.loose_edges(), odd.loose_edges());
    // Nothing is left of a box that is folded flat.
    let new = made(fewer(0.0), &cube(1.0).unwrap());
    assert!(is_closed(&new) && new.face_count() >= 4);
}

#[test]
fn an_object_does_not_disappear() {
    let modifier = Modifier::MergeNear { distance: 3.0 };
    let refused = Err(ModifierProblem::NothingLeft);
    assert_eq!(modifier.run_checked(&cube(1.0).unwrap(), [1.0; 3]), refused);
}

#[test]
fn all_faces_become_triangles() {
    let new = made(Modifier::Triangulate, &cube(1.0).unwrap());
    assert_eq!((new.face_count(), new.point_count()), (12, 8));
    assert_eq!(Modifier::Triangulate.run(&new, [1.0; 3]), Ok(None));
    // As the tool does it.
    let mut document = Document::default();
    let id = document.add_mesh_object("shape.cube", cube(1.0).unwrap(), Transform::default());
    let mut session = Session::new(document);
    let start = Command::StartEditing {
        object: id,
        kind: ElementKind::Faces,
    };
    let split = Command::Triangulate {
        way: TriangleWay::Corners,
        height: 0.0,
    };
    let all = Command::SelectElements {
        elements: Elements::Faces((0..6).collect()),
        how: SelectHow::Replace,
    };
    for command in [start, all, split] {
        session.execute(command).unwrap();
    }
    assert_eq!(
        session.document().mesh_of(id).unwrap().corners(),
        new.corners()
    );
}

#[test]
fn points_that_are_near_as_seen_become_one() {
    let sheet = plane_grid(1.0, 1).unwrap();
    let two = moved(&sheet, [1.0005, 0.0, 0.0]);
    let points = [sheet.points(), two.points()].concat();
    let faces: Vec<Vec<u32>> = [(&sheet, 0), (&two, 4)]
        .iter()
        .flat_map(|(mesh, by)| {
            mesh.faces()
                .map(move |it| it.iter().map(|it| it + by).collect())
        })
        .collect();
    let faces: Vec<&[u32]> = faces.iter().map(Vec::as_slice).collect();
    let both = mesh(&points, &faces);
    let near = |distance| Modifier::MergeNear { distance };
    assert_eq!(made(near(0.001), &both).point_count(), 6);
    assert_eq!(near(0.0001).run(&both, [1.0; 3]), Ok(None));
    // In an object that is ten times as large the gap is larger.
    assert_eq!(near(0.001).run(&both, [10.0; 3]), Ok(None));
    let new = near(0.006).run(&both, [10.0; 3]).unwrap().unwrap();
    assert_eq!(new.point_count(), 6);
}
