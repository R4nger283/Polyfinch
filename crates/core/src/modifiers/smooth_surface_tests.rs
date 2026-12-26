//! The effect that turns a rough shape into a curved surface.

use super::*;
use crate::mesh::Look;

fn smooth(level: u32) -> Modifier {
    Modifier::SmoothSurface { level }
}

fn all_edges(mesh: &MeshData) -> BTreeSet<[u32; 2]> {
    mesh.faces().flat_map(sides).collect()
}

#[test]
fn a_cube_becomes_nearly_a_ball() {
    let cube = cube(1.0).unwrap();
    let mut size = 1.0;
    for level in 1..=4 {
        let new = made(smooth(level), &cube);
        assert_eq!(new.face_count(), 6 * 4_usize.pow(level));
        // Euler: no hole anywhere.
        assert_eq!(new.point_count(), new.face_count() + 2);
        assert!(is_closed(&new));
        assert!((0..new.face_count()).all(|face| new.is_smooth(face)));
        let now = volume(&new);
        assert!(now < size && now > 0.3, "{level}: {now}");
        size = now;
    }
    // The first eight points are still the corners: 5/9 of the way out.
    let new = made(smooth(1), &cube);
    for (old, new) in cube.points().iter().zip(new.points()) {
        let middle = DVec3::new(0.0, 0.0, 0.5);
        let away = (exact(*new) - middle) - (exact(*old) - middle) * 5.0 / 9.0;
        assert!(away.length() < 1e-6);
    }
}

#[test]
fn what_is_marked_as_sharp_stays_so() {
    let cube = cube(1.0).unwrap();
    let marks = |edges: BTreeSet<[u32; 2]>, look| edges.into_iter().map(|it| (it, look)).collect();
    let sharp = cube
        .clone()
        .with_edge_looks(marks(all_edges(&cube), Look::Sharp))
        .unwrap();
    let new = made(smooth(3), &sharp);
    assert_eq!(new.bounds(), cube.bounds());
    assert!((volume(&new) - 1.0).abs() < 1e-6);
    // Every edge of the cube in eight pieces.
    assert_eq!(new.edge_looks().len(), 12 * 8);

    // Only below: a round top on a flat bottom, whose rim is a circle.
    let bottom: BTreeSet<_> = sides(cube.face(0).unwrap()).collect();
    let new = made(
        smooth(3),
        &cube
            .clone()
            .with_edge_looks(marks(bottom, Look::Sharp))
            .unwrap(),
    );
    let rim: BTreeSet<_> = new
        .edge_looks()
        .iter()
        .flat_map(|(edge, _)| *edge)
        .collect();
    assert_eq!(rim.len(), 32);
    for point in rim {
        let place = exact(new.points()[point as usize]);
        assert_eq!(place.z, 0.0);
        assert!((0.3..0.5).contains(&place.length()), "{place}");
    }
    // Other marks only say how an edge looks.
    let soft = cube
        .clone()
        .with_edge_looks(marks(all_edges(&cube), Look::Soft))
        .unwrap();
    assert_eq!(
        made(smooth(2), &soft).points(),
        made(smooth(2), &cube).points()
    );
}

#[test]
fn an_open_sheet_stays_flat_and_two_with_the_same_rim_still_fit() {
    let sheet = plane_grid(2.0, 3).unwrap();
    let new = made(smooth(2), &sheet);
    assert_eq!(new.face_count(), 9 * 16);
    assert!(new.points().iter().all(|point| point[2] == 0.0));
    let rim = |mesh: &MeshData| {
        let topology = Topology::of(mesh);
        let edges = 0..topology.edge_count() as u32;
        let open = edges.filter(|&edge| topology.sides(edge).len() == 1);
        let ends: BTreeSet<_> = open.flat_map(|edge| topology.ends(edge)).collect();
        ends.into_iter()
            .map(|it| mesh.points()[it as usize].map(f32::to_bits))
            .collect()
    };
    let rims: BTreeSet<[u32; 3]> = rim(&new);
    // The same rim around a hill.
    let hill = |point: &[f32; 3]| {
        let is_inside = point[0].abs() < 0.9 && point[1].abs() < 0.9;
        [point[0], point[1], if is_inside { 1.0 } else { 0.0 }]
    };
    let hill = sheet
        .with_points(sheet.points().iter().map(hill).collect())
        .unwrap();
    let hill = made(smooth(2), &hill);
    assert!(hill.bounds().unwrap().max[2] > 0.5);
    assert_eq!(rim(&hill), rims);
}

#[test]
fn it_copes_with_every_mesh_and_moves_along_with_it() {
    let place = Transform {
        position: [3.0, -1.0, 2.0],
        rotation: glam::Quat::from_rotation_y(0.7).to_array(),
        scale: [1.0, 2.0, 0.5],
    };
    for mesh in &odd_meshes() {
        for level in 1..=3 {
            let new = made(smooth(level), mesh);
            assert_eq!(new.loose_edges(), mesh.loose_edges());
            let faces = mesh.corner_count() * 4_usize.pow(level - 1);
            assert_eq!(new.face_count(), faces);
            // It never reaches further than the shape from which it is made.
            if let (Some(old), Some(new)) = (mesh.bounds(), new.bounds()) {
                assert_eq!(old.joined(new), old);
            }
            let there = |mesh: &MeshData| {
                let points = mesh.points().iter().map(|&point| place.apply(point));
                mesh.with_points(points.collect()).unwrap()
            };
            let (a, b) = (there(&new), made(smooth(level), &there(mesh)));
            for (a, b) in a.points().iter().zip(b.points()) {
                assert!(exact(*a).distance(exact(*b)) < 1e-5);
            }
        }
    }
}

#[test]
fn too_fine_is_a_problem_and_not_a_full_memory() {
    let many = plane_grid(1.0, 300).unwrap();
    assert_eq!(
        smooth(4).run_checked(&many, [1.0; 3]),
        Err(ModifierProblem::TooManyFaces)
    );
    for level in [0, 5, u32::MAX] {
        assert!(matches!(
            smooth(level).checked(),
            Err(CoreError::ValueOutOfRange { .. })
        ));
    }
}
