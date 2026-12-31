//! `object.refine`: whole objects that are divided evenly.

use glam::DVec3;

use super::*;
use crate::ahead::make_ahead;
use crate::edit::{Fineness, Topology, smooth_by_angle};
use crate::mesh::Look;
use crate::shapes::Shape;

fn object(mesh: MeshData, scale: [f32; 3]) -> (Session, ObjectId) {
    let mut document = Document::default();
    let transform = Transform {
        position: [1.0, -2.0, 0.5],
        scale,
        ..Transform::default()
    };
    let id = document.add_mesh_object("object.unnamed", mesh, transform);
    (Session::new(document), id)
}

fn mesh_of(session: &Session, id: ObjectId) -> &MeshData {
    let document = session.document();
    document.mesh(document.object(id).unwrap().mesh).unwrap()
}

fn refine(objects: &[ObjectId], spacing: f32) -> Command {
    let objects = objects.to_vec();
    Command::RefineObjects { objects, spacing }
}

fn refined(mesh: MeshData, scale: [f32; 3], spacing: f32) -> MeshData {
    let (mut session, id) = object(mesh, scale);
    run(&mut session, refine(&[id], spacing));
    let new = mesh_of(&session, id).clone();
    new.validate().unwrap();
    new
}

/// The longest side of a face, stretched by `scale`.
fn longest(mesh: &MeshData, scale: [f32; 3]) -> f64 {
    let place = |at: u32| exact(mesh.points()[at as usize]) * DVec3::from(scale.map(f64::from));
    let sides = mesh.faces().flat_map(crate::mesh::sides);
    let lengths = sides.map(|[a, b]| place(a).distance(place(b)));
    lengths.fold(0.0, f64::max)
}

fn area(mesh: &MeshData) -> f64 {
    let area = |face: &[u32]| {
        let places = face.iter().map(|&at| exact(mesh.points()[at as usize]));
        area_normal(&places.collect::<Vec<_>>()).length() / 2.0
    };
    mesh.faces().map(area).sum()
}

fn open_edges(mesh: &MeshData) -> usize {
    let topology = Topology::of(mesh);
    let edges = 0..topology.edge_count() as u32;
    edges
        .filter(|&edge| topology.sides(edge).len() != 2)
        .count()
}

/// Curved, and sharp only at the rims.
fn shape(shape: Shape) -> MeshData {
    smooth_by_angle(&shape.mesh().unwrap(), 0.7).unwrap()
}

#[test]
fn every_part_is_as_long_whatever_the_shape_is() {
    let new = refined(cube(1.0).unwrap(), [1.0; 3], 0.25);
    assert_eq!((new.face_count(), new.point_count()), (96, 98));
    // The same cube as a beam: more parts along it, not across it.
    let new = refined(cube(1.0).unwrap(), [4.0, 1.0, 1.0], 0.5);
    assert_eq!(new.face_count(), 4 * 8 * 2 + 2 * 2 * 2);
    assert!((longest(&new, [4.0, 1.0, 1.0]) - 0.5).abs() < 1e-5);
    assert_eq!(open_edges(&new), 0);
}

#[test]
fn a_ball_becomes_rounder() {
    let ball = shape(Shape::Sphere {
        radius: 1.0,
        segments: 16,
        rings: 8,
    });
    let new = refined(ball.clone(), [1.0; 3], 0.05);
    // It stands on the ground.
    let centre = DVec3::Z;
    let apart = |mesh: &MeshData, middles: bool| {
        let place = |at: &u32| exact(mesh.points()[*at as usize]);
        let middle = |face: &[u32]| face.iter().map(place).sum::<DVec3>() / face.len() as f64;
        let faces = mesh.faces().map(middle);
        let faces = faces.map(|at| 1.0 - at.distance(centre));
        let points = mesh.points().iter();
        let points = points.map(|&at| (1.0 - exact(at).distance(centre)).abs());
        let all: Vec<_> = if middles {
            faces.collect()
        } else {
            points.collect()
        };
        all.into_iter().fold(0.0, f64::max)
    };
    assert!(apart(&ball, true) > 0.03);
    assert!(apart(&new, false) < 0.004, "{}", apart(&new, false));
    assert_eq!(open_edges(&new), 0);
}

#[test]
fn a_cylinder_keeps_its_flat_ends_and_its_straight_walls() {
    let new = refined(
        shape(Shape::Cylinder {
            radius: 1.0,
            height: 2.0,
            segments: 16,
        }),
        [1.0; 3],
        0.1,
    );
    let heights = new.points().iter().map(|point| point[2]);
    let (low, high) = heights.fold((f32::MAX, f32::MIN), |(low, high), z| {
        (low.min(z), high.max(z))
    });
    assert!((high - low - 2.0).abs() < 1e-6);
    for corners in new.faces() {
        let places = corners.iter().map(|&at| exact(new.points()[at as usize]));
        let places: Vec<_> = places.collect();
        let is_wall = area_normal(&places).normalize().z.abs() < 0.5;
        for &DVec3 { x, y, z } in &places {
            let radius = x.hypot(y);
            assert!(radius < 1.0 + 1e-3);
            let off = (z - f64::from(low)).min(f64::from(high) - z);
            match is_wall {
                true => assert!(radius > 1.0 - 1e-3, "{radius}"),
                false => assert!(off < 1e-6, "{off}"),
            }
        }
    }
    assert_eq!(open_edges(&new), 0);
    // Not one long splinter for every point on the rim. The points on it have moved out by as much
    // as the curve stands out there, and the ones beside them in the end have not.
    let out = 1.0 - (std::f64::consts::PI / 16.0).cos();
    let longest = longest(&new, [1.0; 3]);
    assert!(longest < 0.1 * 1.06 + out, "{longest}");
}

#[test]
fn a_cone_stays_straight_from_its_foot_to_its_tip() {
    let cone = shape(Shape::Cone {
        radius: 1.0,
        height: 1.0,
        segments: 24,
    });
    let low = cone.bounds().unwrap().min[2];
    let new = refined(cone, [1.0; 3], 0.1);
    for corners in new.faces() {
        let places = corners.iter().map(|&at| exact(new.points()[at as usize]));
        let places: Vec<_> = places.collect();
        let is_foot = area_normal(&places).z < 0.0;
        for &DVec3 { x, y, z } in &places {
            let height = z - f64::from(low);
            let off = if is_foot {
                height
            } else {
                x.hypot(y) - (1.0 - height)
            };
            assert!(off.abs() < 0.01, "{off} at {z}");
        }
    }
    assert_eq!(open_edges(&new), 0);
}

#[test]
fn flat_things_stay_flat_and_as_large() {
    let bay = [[0, 0], [3, 0], [3, 1], [1, 1], [1, 3], [0, 3]];
    let bay = bay.map(|[x, y]| [x as f32, y as f32, 0.0]).to_vec();
    let ring = (0..40).map(|step| {
        let turn = f64::from(step) / 40.0 * std::f64::consts::TAU;
        [turn.cos() as f32, turn.sin() as f32, 0.0]
    });
    let ring: Vec<_> = ring.collect();
    let splinter = vec![[0.0, 0.0, 0.0], [5.0, 0.01, 0.0], [0.0, 0.02, 0.0]];
    for points in [bay, ring, splinter] {
        let count = points.len() as u32;
        let plate = MeshData::new(points, vec![0, count], (0..count).collect()).unwrap();
        let new = refined(plate.clone(), [1.0; 3], 0.2);
        assert!(new.points().iter().all(|point| point[2] == 0.0));
        assert!((area(&new) / area(&plate) - 1.0).abs() < 1e-4);
        assert!(longest(&new, [1.0; 3]) < 0.2 * 1.06);
        // Nobody wants a hundred faces where ten do.
        let even = area(&plate) / 0.04;
        let count = new.face_count() as f64;
        assert!(count < even * 4.0 + 5.0 / 0.2 * 2.0, "{count} for {even}");
        let looks_up = |face: &[u32]| {
            let places = face.iter().map(|&at| exact(new.points()[at as usize]));
            area_normal(&places.collect::<Vec<_>>()).z > 0.0
        };
        assert!(new.faces().all(looks_up));
    }
}

/// An open sheet, three walls on one edge and a loose edge in one.
#[test]
fn whatever_is_there_stays_there() {
    let points = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.5, 0.0, 1.0],
        [0.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [4.0, 4.0, 4.0],
        [5.0, 5.0, 5.0],
    ];
    let mesh = MeshData::new(
        points,
        vec![0, 4, 7, 11],
        vec![0, 1, 2, 3, 0, 1, 4, 5, 6, 1, 0],
    );
    let mesh = mesh.unwrap().with_loose_edges(vec![[7, 8]]).unwrap();
    for is_smooth in [false, true] {
        let mesh = mesh.clone().with_smooth(vec![is_smooth; 3]).unwrap();
        let new = refined(mesh.clone(), [1.0; 3], 0.3);
        assert_eq!(new.loose_edges().len(), 1);
        assert!((area(&new) / area(&mesh) - 1.0).abs() < 1e-4);
        let topology = Topology::of(&new);
        let edges = 0..topology.edge_count() as u32;
        let walls = edges.filter(|&edge| topology.sides(edge).len() == 3);
        assert_eq!(walls.count(), 4, "the common edge is cut for all three");
    }
}

#[test]
fn pictures_and_sharp_edges_stay_in_their_places() {
    let block = cube(1.0).unwrap();
    // As far apart in the picture as on the object.
    let uvs = block.faces().flat_map(|face| {
        let places: Vec<_> = face
            .iter()
            .map(|&at| exact(block.points()[at as usize]))
            .collect();
        let along = (places[1] - places[0]).normalize();
        let across = area_normal(&places).normalize().cross(along);
        let place = |at: &DVec3| [at.dot(along) as f32, at.dot(across) as f32];
        places.iter().map(place).collect::<Vec<_>>()
    });
    let uvs = uvs.collect();
    let block = block.with_uvs(uvs).unwrap();
    let block = block.with_edge_looks(vec![([0, 1], Look::Sharp)]).unwrap();
    let new = refined(block, [1.0; 3], 0.2);
    assert_eq!(new.edge_looks().count(), 5);
    for (number, face) in new.faces().enumerate() {
        let uvs = new.uvs_of(number);
        for (one, next) in (0..face.len()).map(|at| (at, (at + 1) % face.len())) {
            let [a, b] = [one, next].map(|at| exact(new.points()[face[at] as usize]));
            let shown = f64::from((uvs[one][0] - uvs[next][0]).hypot(uvs[one][1] - uvs[next][1]));
            assert!((a.distance(b) - shown).abs() < 1e-5);
        }
    }
}

#[test]
fn paint_lies_where_it_lay() {
    let red = [255, 0, 0, 255];
    let block = cube(1.0).unwrap();
    let coats = block.points().iter().map(|point| match point[0] > 0.0 {
        true => red,
        false => crate::coat::BARE,
    });
    let coats = coats.collect();
    let new = refined(block.clone().with_coats(coats).unwrap(), [1.0; 3], 0.25);
    for (point, place) in new.points().iter().enumerate() {
        let cover = f32::from(new.coat(point)[3]) / 255.0;
        assert!(
            (cover - (place[0] + 0.5)).abs() < 0.01,
            "{cover} at {place:?}"
        );
    }
}

#[test]
fn linked_objects_change_along_and_the_largest_one_counts() {
    let (mut session, id) = object(cube(1.0).unwrap(), [1.0; 3]);
    let copy = Command::DuplicateObjects {
        objects: vec![id],
        offset: [3.0, 0.0, 0.0],
        linked: true,
    };
    run(&mut session, copy);
    let all: Vec<_> = session.document().objects().map(|(id, _)| id).collect();
    let larger = Command::SetTransform {
        object: all[1],
        transform: Transform {
            scale: [2.0; 3],
            ..Transform::default()
        },
    };
    run(&mut session, larger);
    run(&mut session, refine(&all, 0.5));
    let mesh = |id: ObjectId| session.document().object(id).unwrap().mesh;
    assert_eq!(mesh(all[0]), mesh(all[1]));
    assert_eq!(mesh_of(&session, all[0]).face_count(), 6 * 16);
}

#[test]
fn what_cannot_be_done_changes_nothing() {
    let (mut session, id) = object(cube(1.0).unwrap(), [1.0; 3]);
    for spacing in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let error = fails(&mut session, refine(&[id], spacing));
        assert!(matches!(error, CoreError::ValueOutOfRange { .. }));
    }
    assert_eq!(
        fails(&mut session, refine(&[id], 1.0)),
        CoreError::NothingChanges
    );
    assert_eq!(
        fails(&mut session, refine(&[id], 1e-5)),
        CoreError::TooManyFaces
    );
    assert_eq!(
        fails(&mut session, refine(&[], 0.1)),
        CoreError::NothingSelected
    );
    run(&mut session, refine(&[id], 0.5));
    assert_eq!(
        fails(&mut session, refine(&[id], 0.5)),
        CoreError::NothingChanges
    );
    session.undo().unwrap();
    assert_eq!(mesh_of(&session, id), &cube(1.0).unwrap());
}

#[test]
fn nothing_stays_selected_in_a_refined_object() {
    let mut session = edit(cube(1.0).unwrap(), Transform::default());
    let id = session.document().editing().unwrap().object;
    select(&mut session, Elements::Faces(vec![0, 4]));
    run(&mut session, refine(&[id], 0.5));
    assert!(selected(&session).is_empty());
}

#[test]
fn it_says_what_would_be_finer() {
    let (mut session, id) = object(cube(1.0).unwrap(), [1.0; 3]);
    let fineness = |session: &Session| session.document().fineness(id).unwrap();
    let first = fineness(&session);
    assert_eq!(
        first,
        Fineness {
            is_coarse: true,
            next_spacing: 0.02
        }
    );
    run(&mut session, refine(&[id], first.next_spacing));
    let next = fineness(&session);
    assert!(!next.is_coarse);
    assert_eq!(next.next_spacing, 0.01);
    run(&mut session, refine(&[id], next.next_spacing));

    // A disc with many corners is one large face.
    let ring = (0..200).map(|step| {
        let turn = f64::from(step) / 200.0 * std::f64::consts::TAU;
        [turn.cos() as f32, turn.sin() as f32, 0.0]
    });
    let disc = MeshData::new(ring.collect(), vec![0, 200], (0..200).collect()).unwrap();
    let (mut session, id) = object(disc, [1.0; 3]);
    let first = session.document().fineness(id).unwrap();
    assert!(first.is_coarse);
    run(&mut session, refine(&[id], first.next_spacing));
    assert!(!session.document().fineness(id).unwrap().is_coarse);
}

#[test]
fn somebody_else_can_do_it_beforehand() {
    let ball = Shape::Sphere {
        radius: 0.5,
        segments: 32,
        rings: 16,
    };
    let (mut session, id) = object(ball.mesh().unwrap(), [1.0, 2.0, -0.3]);
    // Whoever has time does it at once.
    session.let_effects_wait(1_000_000);
    assert_eq!(session.prepare(&refine(&[id], 0.02)), Ok(None));
    session.let_effects_wait(0);
    let ahead = |session: &mut Session, spacing: f32| {
        let question = session.prepare(&refine(&[id], spacing))?.unwrap();
        let answer = make_ahead(&question.to_vec()[..], &|_| ())?;
        session.take_prepared(&answer.to_vec()[..])
    };

    let mut alone = session.clone();
    ahead(&mut session, 0.02).unwrap();
    assert_eq!(session.prepare(&refine(&[id], 0.02)), Ok(None));
    // Another distance is another question.
    assert!(session.prepare(&refine(&[id], 0.03)).unwrap().is_some());
    for session in [&mut session, &mut alone] {
        run(session, refine(&[id], 0.02));
    }
    assert_eq!(session.document(), alone.document());
    assert_eq!(session.take_journal(), alone.take_journal());

    ahead(&mut session, 0.02).unwrap();
    let again = session.execute(refine(&[id], 0.02));
    assert_eq!(again, Err(CoreError::NothingChanges));
    assert_eq!(ahead(&mut session, 0.0001), Err(CoreError::TooManyFaces));
}
