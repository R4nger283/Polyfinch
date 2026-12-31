//! The effect that gives faces a thickness.

use super::*;
use crate::mesh::Look;

const SIDES: [WallSide; 3] = [WallSide::Inside, WallSide::Outside, WallSide::Both];

fn thick(thickness: f32, side: WallSide) -> Modifier {
    Modifier::Thicken { thickness, side }
}

fn made_of(modifier: Modifier, mesh: &MeshData, scale: [f32; 3]) -> MeshData {
    let new = modifier.run(mesh, scale).unwrap().unwrap();
    new.validate().unwrap();
    new
}

/// As it is seen.
fn stretched(mesh: &MeshData, scale: [f32; 3]) -> MeshData {
    let place = |point: &[f32; 3]| std::array::from_fn(|axis| point[axis] * scale[axis]);
    mesh.with_points(mesh.points().iter().map(place).collect())
        .unwrap()
}

/// Whether along every edge as many faces come as go, so that there is an inside.
fn has_inside(mesh: &MeshData) -> bool {
    let topology = Topology::of(mesh);
    (0..topology.edge_count() as u32).all(|edge| {
        let sides = topology.sides(edge);
        let along = |side: &&u32| topology.point(**side) == topology.ends(edge)[0];
        sides.iter().filter(along).count() * 2 == sides.len()
    })
}

fn is_about(value: f64, wanted: f64) -> bool {
    (value - wanted).abs() <= 1e-5 * wanted.abs().max(1.0)
}

#[test]
fn a_cube_becomes_hollow() {
    let cube = cube(1.0).unwrap();
    let whole = [(1.0, 0.8), (1.2, 1.0), (1.1, 0.9)];
    for (side, (outer, inner)) in SIDES.into_iter().zip(whole) {
        let new = made(thick(0.1, side), &cube);
        assert_eq!((new.face_count(), new.point_count()), (12, 16));
        assert!(is_closed(&new));
        let volume = volume(&new);
        assert!(
            is_about(volume, f64::powi(outer, 3) - f64::powi(inner, 3)),
            "{side:?}: {volume}"
        );
        let size = new.bounds().unwrap().size();
        assert!(size.iter().all(|&it| is_about(f64::from(it), outer)));
    }
    // Nothing of the outside has moved, not even by rounding.
    let new = made(thick(0.1, WallSide::Inside), &cube);
    assert_eq!(new.points()[..8], *cube.points());
    assert_eq!(new.face(5), cube.face(5));
}

#[test]
fn a_sheet_becomes_a_plate() {
    let sheet = plane_grid(2.0, 3).unwrap();
    for side in SIDES {
        let new = made(thick(0.1, side), &sheet);
        assert_eq!(new.face_count(), 9 * 2 + 12);
        assert!(is_closed(&new));
        assert!(is_about(volume(&new), 0.4), "{side:?}");
        let bounds = new.bounds().unwrap();
        let front = match side {
            WallSide::Inside => 0.0,
            WallSide::Outside => 0.1,
            WallSide::Both => 0.05,
        };
        assert!(is_about(f64::from(bounds.max[2]), front));
        assert!(is_about(f64::from(bounds.min[2]), front - 0.1));
    }
}

#[test]
fn a_box_without_a_lid_gets_a_rim() {
    let cube = cube(1.0).unwrap();
    let faces: Vec<_> = cube.faces().collect();
    let is_top = |face: &&&[u32]| face.iter().all(|&it| cube.points()[it as usize][2] == 1.0);
    let open: Vec<_> = faces.iter().filter(|it| !is_top(it)).copied().collect();
    let open = mesh(cube.points(), &open);
    let new = made(thick(0.1, WallSide::Inside), &open);
    assert_eq!(new.face_count(), 5 * 2 + 4);
    assert!(is_closed(&new));
    // The rim lies flat: the walls end where the box does.
    assert_eq!(new.bounds(), cube.bounds());
    assert!(is_about(volume(&new), 1.0 - 0.8 * 0.8 * 0.9));
}

#[test]
fn stretching_the_object_does_not_change_the_walls() {
    let scale = [4.0, 0.5, 1.0];
    let cube = cube(1.0).unwrap();
    let new = made_of(thick(0.1, WallSide::Inside), &cube, scale);
    let seen = volume(&stretched(&new, scale));
    assert!(is_about(seen, 4.0 * 0.5 - 3.8 * 0.3 * 0.8), "{seen}");
}

#[test]
fn walls_that_lean_are_as_thick_as_the_others() {
    // A roof: corners that look the same from no side.
    let points = [
        [0.0, 0.0, 0.0],
        [4.0, 0.0, 0.0],
        [4.0, 3.0, 0.0],
        [0.0, 3.0, 0.0],
        [0.5, 1.0, 2.0],
        [3.0, 1.0, 2.0],
    ];
    let faces: [&[u32]; 5] = [
        &[0, 3, 2, 1],
        &[0, 1, 5, 4],
        &[2, 3, 4, 5],
        &[1, 2, 5],
        &[3, 0, 4],
    ];
    let roof = mesh(&points, &faces);
    assert!(is_closed(&roof));
    let new = made(thick(0.1, WallSide::Inside), &roof);
    for face in 0..5 {
        let place = |mesh: &MeshData, point: u32| exact(mesh.points()[point as usize]);
        let outer: Vec<_> = new.face(face).unwrap().to_vec();
        let corners: Vec<_> = outer.iter().map(|&it| place(&new, it)).collect();
        let normal = edit::clear_normal(&corners, DVec3::ZERO).normalize();
        for &corner in new.face(face + 5).unwrap() {
            let deep = (corners[0] - place(&new, corner)).dot(normal);
            assert!((deep - 0.1).abs() < 1e-3, "face {face}: {deep}");
        }
    }
}

#[test]
fn bodies_that_touch_in_an_edge_stay_apart() {
    let one = cube(1.0).unwrap();
    let mut points = one.points().to_vec();
    let mut faces: Vec<Vec<u32>> = one.faces().map(<[u32]>::to_vec).collect();
    // The second one stands across the edge at the right and at the back, with whose ends it
    // begins.
    let place = |point: u32| {
        let [x, y, z] = one.points()[point as usize];
        [x + 1.0, y + 1.0, z]
    };
    let numbers: Vec<_> = (0..8)
        .map(|point| {
            let place = place(point);
            let known = points.iter().position(|it| *it == place);
            known.unwrap_or_else(|| {
                points.push(place);
                points.len() - 1
            }) as u32
        })
        .collect();
    faces.extend(
        one.faces()
            .map(|face| face.iter().map(|&it| numbers[it as usize]).collect()),
    );
    assert_eq!(points.len(), 14);
    let faces: Vec<&[u32]> = faces.iter().map(Vec::as_slice).collect();
    let both = mesh(&points, &faces);
    let new = made(thick(0.1, WallSide::Inside), &both);
    assert_eq!(new.face_count(), 24);
    assert!(has_inside(&new));
    assert!(is_about(volume(&new), 2.0 * (1.0 - 0.8_f64.powi(3))));
}

#[test]
fn sharp_edges_stay_sharp_on_both_sides() {
    let cube = cube(1.0).unwrap();
    let edges: BTreeSet<_> = cube.faces().flat_map(sides).collect();
    let looks: Vec<_> = edges.into_iter().map(|it| (it, Look::Sharp)).collect();
    let sharp = cube.with_edge_looks(looks).unwrap();
    for side in SIDES {
        let new = made(thick(0.1, side), &sharp);
        assert_eq!(new.edge_looks().count(), 24);
    }
}

#[test]
fn every_mesh_gets_an_inside() {
    for mesh in &odd_meshes() {
        for side in SIDES {
            for thickness in [1e-6, 0.1, 100.0] {
                for scale in [[1.0; 3], [100.0, 0.01, 1.0]] {
                    let new = thick(thickness, side).run(mesh, scale).unwrap();
                    assert_eq!(new.is_none(), mesh.face_count() == 0);
                    let Some(new) = new else { continue };
                    new.validate().unwrap();
                    assert!(has_inside(&new));
                    assert!(new.face_count() >= 2 * mesh.face_count());
                    assert_eq!(new.loose_edges().len(), mesh.loose_edges().len());
                }
            }
        }
    }
}

#[test]
fn objects_of_another_size_do_not_share_the_result() {
    let (mut session, ids) = scene(1);
    let id = ids[0];
    let copy = Command::DuplicateObjects {
        objects: ids.clone(),
        linked: true,
        offset: [5.0, 0.0, 0.0],
    };
    session.execute(copy).unwrap();
    let all: Vec<_> = session.document().object_ids().collect();
    let shown = |session: &Session| {
        let of = |&id: &ObjectId| session.document().evaluated(id).unwrap().id;
        all.iter().map(of).collect::<BTreeSet<_>>().len()
    };
    add(&mut session, &all, thick(0.1, WallSide::Inside));
    assert_eq!(shown(&session), 1);
    let resize = Command::SetSize {
        object: id,
        size: [2.0, 1.0, 1.0],
    };
    session.execute(resize).unwrap();
    assert_eq!(shown(&session), 2);
    let inner = |session: &Session| {
        let mesh = session.document().mesh_of(id).unwrap();
        let transform = session.document().object(id).unwrap().transform;
        volume(&stretched(mesh, transform.scale))
    };
    assert!(is_about(inner(&session), 2.0 - 1.8 * 0.8 * 0.8));

    // Fixed in its geometry it is still the same.
    let seen = corners_in_the_world(&session, id);
    let fix = Command::ApplyTransform {
        objects: vec![id],
        position: false,
        rotation: false,
        scale: true,
    };
    session.execute(fix).unwrap();
    assert_eq!(corners_in_the_world(&session, id), seen);
    session.undo().unwrap();
    // And made permanent as well, for both at once.
    make_permanent(&mut session, &all, 0);
    assert_eq!(corners_in_the_world(&session, id), seen);
    assert_eq!(shown(&session), 2);
}

#[test]
fn a_size_is_that_of_the_whole_with_its_walls() {
    for side in SIDES {
        let (mut session, ids) = scene(1);
        add(&mut session, &ids, thick(0.1, side));
        let size = [0.5, 3.0, 1.0];
        let resize = Command::SetSize {
            object: ids[0],
            size,
        };
        session.execute(resize).unwrap();
        let info = info(&session, ids[0]);
        for (wanted, size) in size.into_iter().zip(info.size) {
            assert!((size - wanted).abs() < 1e-5, "{side:?}: {:?}", info.size);
        }
    }
}
