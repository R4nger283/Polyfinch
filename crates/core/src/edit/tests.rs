//! The tools through their commands, on everything a mesh can be: closed bodies, open sheets,
//! faces with many corners, wires, single points, edges with three faces, bodies that touch in
//! one point, and objects that are stretched and turned.

mod beam;
mod bevel;
mod bisect;
mod both_sides;
mod coats;
mod extremes;
mod flat_view;
mod form;
mod gaps;
mod inside;
mod knife;
mod loops;
mod mirror;
mod places;
mod refine;
mod repair;
mod review;
mod rip;
mod seams;
mod select;
mod sharp;
mod shear;
mod slide_points;
mod slots;
mod soft;
mod spin;
mod split;
mod triangles;
mod unsubdivide;
mod uvs;
mod weld;

use std::collections::HashSet;

use proptest::prelude::*;

use super::*;
use crate::arrange::Axis;
use crate::command::Command;
use crate::mesh::sides;
use crate::session::Session;
use crate::shapes::{Shape, cube, plane_grid};
use crate::transform::Transform;

const FACES: ElementKind = ElementKind::Faces;
const EDGES: ElementKind = ElementKind::Edges;
const POINTS: ElementKind = ElementKind::Points;

fn edit(mesh: MeshData, transform: Transform) -> Session {
    let mut document = Document::default();
    let object = document.add_mesh_object("object.unnamed", mesh, transform);
    let mut session = Session::new(document);
    run(
        &mut session,
        Command::StartEditing {
            object,
            kind: FACES,
        },
    );
    session
}

fn edit_cube() -> Session {
    edit(cube(1.0).unwrap(), Transform::default())
}

fn run(session: &mut Session, command: Command) {
    let name = command.name();
    let result = session.execute(command);
    assert!(result.is_ok(), "{name}: {result:?}");
    check(session.document());
}

fn fails(session: &mut Session, command: Command) -> CoreError {
    let before = session.document().clone();
    let error = session.execute(command).unwrap_err();
    assert_eq!(*session.document(), before);
    error
}

fn select(session: &mut Session, elements: Elements) {
    let how = SelectHow::Replace;
    run(session, Command::SelectElements { elements, how });
}

fn mesh(session: &Session) -> &MeshData {
    let document = session.document();
    let object = document.editing().unwrap().object;
    document
        .mesh(document.object(object).unwrap().mesh)
        .unwrap()
}

fn selected(session: &Session) -> &Elements {
    &session.document().editing().unwrap().elements
}

fn extrude(distance: f32) -> Command {
    Command::ExtrudeElements {
        distance,
        way: ExtrudeWay::Together,
        direction: None,
    }
}

fn inset(thickness: f32) -> Command {
    Command::InsetFaces {
        thickness,
        depth: 0.0,
        each: false,
    }
}

/// The parts of one mesh after those of another.
fn together(parts: &[MeshData]) -> MeshData {
    let (mut points, mut starts, mut corners, mut edges) = (vec![], vec![0], vec![], vec![]);
    for part in parts {
        let first = points.len() as u32;
        points.extend_from_slice(part.points());
        for face in part.faces() {
            corners.extend(face.iter().map(|point| point + first));
            starts.push(corners.len() as u32);
        }
        let loose = part.loose_edges().iter();
        edges.extend(loose.map(|edge| edge.map(|point| point + first)));
    }
    let mesh = MeshData::new(points, starts, corners).unwrap();
    mesh.with_loose_edges(edges).unwrap()
}

/// What must be true after every command.
fn check(document: &Document) {
    for (id, _) in document.meshes() {
        let mesh = document.mesh(id).unwrap();
        mesh.validate().unwrap();
        assert!(mesh.point_count() > 0);
        let mut of_faces = HashSet::new();
        of_faces.extend(mesh.faces().flat_map(sides));
        for edge in mesh.loose_edges() {
            assert!(!of_faces.contains(edge), "{edge:?} is not loose");
        }
    }
    if let Ok(edit) = document.editing() {
        let mesh = document.mesh(document.object(edit.object).unwrap().mesh);
        let topology = Topology::of(mesh.unwrap());
        let elements = Elements::clone(&edit.elements);
        assert_eq!(elements.clone().checked(&topology).unwrap(), elements);
        if edit.mirror {
            let mirror = super::mirror::Mirror::of(&topology).led_by(&elements);
            assert_eq!(mirror.leading(mirror.both(&elements)), elements);
        }
    }
}

/// Every edge joins two faces that agree on where outside is.
fn is_closed(mesh: &MeshData) -> bool {
    let topology = Topology::of(mesh);
    (0..topology.edge_count() as u32).all(|edge| topology.joined_sides(edge).is_some())
}

/// Two cubes with an edge in common, where four faces meet. One stands on the ground, the other
/// one hangs below it: faces 0 and 6 lie in the ground and look away from each other.
fn touching_cubes() -> MeshData {
    let cube = cube(1.0).unwrap();
    let mut points = cube.points().to_vec();
    let turned = cube.points()[2..]
        .iter()
        .map(|&[x, y, z]| [x, -1.0 - y, -z]);
    points.extend(turned);
    let other = |&point: &u32| if point < 2 { point } else { point + 6 };
    let corners = cube.corners().iter();
    let corners = corners.copied().chain(cube.corners().iter().map(other));
    let starts = (0..=12).map(|face| face * 4).collect();
    MeshData::new(points, starts, corners.collect()).unwrap()
}

/// Whether for every face that runs along an edge another one comes back, however many there are.
fn is_whole(mesh: &MeshData) -> bool {
    let topology = Topology::of(mesh);
    (0..topology.edge_count() as u32).all(|edge| {
        let [start, _] = topology.ends(edge);
        let sides = topology.sides(edge).iter();
        let along = sides.filter(|&&side| topology.point(side) == start);
        2 * along.count() == topology.sides(edge).len()
    })
}

/// The same thing with other numbers for faces and points, and other first corners.
fn renumbered(mesh: &MeshData, seed: u32) -> MeshData {
    let order = |count: usize| {
        let mut order: Vec<_> = (0..count).collect();
        order.sort_by_key(|&at| (at as u32 + 1).wrapping_mul(seed.wrapping_mul(0x9e37_79b9) | 1));
        order
    };
    let points = order(mesh.point_count());
    let mut number = vec![0; points.len()];
    for (new, &old) in (0..).zip(&points) {
        number[old] = new;
    }
    let (mut starts, mut corners, mut smooth) = (vec![0], vec![], vec![]);
    for old in order(mesh.face_count()) {
        let face = mesh.face(old).unwrap().iter();
        let first = corners.len();
        corners.extend(face.map(|&point| number[point as usize]));
        let turned = seed as usize % (corners.len() - first);
        corners[first..].rotate_left(turned);
        starts.push(corners.len() as u32);
        smooth.push(mesh.is_smooth(old));
    }
    let places = points.iter().map(|&old| mesh.points()[old]);
    let edges = mesh.loose_edges().iter();
    let edges = edges.map(|edge| edge.map(|point| number[point as usize]));
    let new = MeshData::new(places.collect(), starts, corners).unwrap();
    let new = new.with_loose_edges(edges.collect()).unwrap();
    new.with_smooth(smooth).unwrap()
}

/// Every face as its places, beginning with the lowest one: says what a mesh looks like, however
/// its parts are numbered.
fn looks(mesh: &MeshData) -> Vec<Vec<[i64; 3]>> {
    let place = |point: &u32| {
        let place = mesh.points()[*point as usize];
        place.map(|value| (f64::from(value) * 1e5).round() as i64)
    };
    let mut faces: Vec<Vec<_>> = mesh
        .faces()
        .map(|face| {
            let mut places: Vec<_> = face.iter().map(place).collect();
            let first = (0..places.len()).min_by_key(|&index| places[index]);
            places.rotate_left(first.unwrap());
            places
        })
        .collect();
    faces.sort();
    faces
}

/// Positive if a closed body faces outwards.
fn volume(mesh: &MeshData) -> f64 {
    let place = |point: &u32| space::exact(mesh.points()[*point as usize]);
    let part = |face: &[u32]| {
        let corners: Vec<_> = face.iter().map(place).collect();
        corners[0].dot(space::area_normal(&corners)) / 6.0
    };
    mesh.faces().map(part).sum()
}

fn assert_near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-5,
        "{actual} is not {expected}"
    );
}

fn counts(mesh: &MeshData) -> (usize, usize, usize) {
    let edges = Topology::of(mesh).edge_count();
    (mesh.point_count(), edges, mesh.face_count())
}

/// Two triangles standing on one edge and a third one below it.
fn three_at_one_edge() -> MeshData {
    let points = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.5, 1.0, 0.0],
        [0.5, -1.0, 0.0],
        [0.5, 0.0, 1.0],
    ];
    MeshData::new(points, vec![0, 3, 6, 9], vec![0, 1, 2, 1, 0, 3, 0, 1, 4]).unwrap()
}

/// Two cubes that share only the point 6 of the first one.
fn hourglass() -> MeshData {
    let one = cube(1.0).unwrap();
    let number = |corner: &u32| if *corner == 0 { 6 } else { corner + 7 };
    let shift = |point: &[f32; 3]| std::array::from_fn(|axis| point[axis] + 1.0);
    let points = one.points().iter().copied();
    let points = points.chain(one.points().iter().skip(1).map(shift));
    let corners = one.corners().iter().copied();
    let corners = corners.chain(one.corners().iter().map(number));
    let starts = (0..=12).map(|face| face * 4).collect();
    MeshData::new(points.collect(), starts, corners.collect()).unwrap()
}

/// A square, a line of two edges that begins at one of its corners, and a point alone.
fn with_loose_parts() -> MeshData {
    let points = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [2.0, 1.0, 0.0],
        [3.0, 1.0, 0.0],
        [5.0, 5.0, 5.0],
    ];
    let mesh = MeshData::new(points, vec![0, 4], vec![0, 1, 2, 3]).unwrap();
    mesh.with_loose_edges(vec![[2, 4], [4, 5]]).unwrap()
}

fn cylinder() -> MeshData {
    let shape = Shape::Cylinder {
        radius: 0.5,
        height: 1.0,
        segments: 12,
    };
    shape.mesh().unwrap()
}

fn all_meshes() -> Vec<MeshData> {
    vec![
        cube(1.0).unwrap(),
        plane_grid(2.0, 3).unwrap(),
        cylinder(),
        three_at_one_edge(),
        hourglass(),
        with_loose_parts(),
    ]
}

/// Turned, stretched and far from the middle.
fn crooked() -> Transform {
    let transform = Transform {
        position: [3.0, -2.0, 1.0],
        scale: [2.0, 0.5, 1.5],
        ..Transform::default()
    };
    transform.with_degrees([30.0, 10.0, -50.0]).unwrap()
}

#[test]
fn a_face_of_a_cube_is_pulled_out() {
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, extrude(0.5));
    assert_eq!(counts(mesh(&session)), (12, 20, 10));
    assert!(is_closed(mesh(&session)));
    assert_near(volume(mesh(&session)), 1.5);
    assert_eq!(*selected(&session), Elements::Faces(vec![1]));
    // Again and again, always the same end.
    run(&mut session, extrude(0.25));
    assert_near(volume(mesh(&session)), 1.75);
    session.undo().unwrap().unwrap();
    session.undo().unwrap().unwrap();
    assert_eq!(*mesh(&session), cube(1.0).unwrap());
}

#[test]
fn a_face_that_is_pushed_in_leaves_a_hollow() {
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, inset(0.1));
    assert_eq!(counts(mesh(&session)), (12, 20, 10));
    assert_near(volume(mesh(&session)), 1.0);
    run(&mut session, extrude(-0.9));
    assert!(is_closed(mesh(&session)));
    // A cup: walls and base are 10 cm thick.
    assert_near(volume(mesh(&session)), 1.0 - 0.8 * 0.8 * 0.9);
}

#[test]
fn neighbouring_faces_are_pulled_out_in_three_ways() {
    let size = |way, faces: Vec<u32>| {
        let mut session = edit_cube();
        select(&mut session, Elements::Faces(faces));
        run(
            &mut session,
            Command::ExtrudeElements {
                distance: 0.5,
                way,
                direction: None,
            },
        );
        (counts(mesh(&session)).2, volume(mesh(&session)))
    };
    // Top and front: together, 6 walls around both.
    let (faces, together) = size(ExtrudeWay::Together, vec![1, 2]);
    assert_eq!(faces, 12);
    assert_near(together, 1.0 + 2.0 * 0.5 * f64::sqrt(0.5));
    // An even layer around the edge of the cube.
    let (faces, even) = size(ExtrudeWay::EvenThickness, vec![1, 2]);
    assert_eq!(faces, 12);
    assert_near(even, 1.5 * 1.5);
    // Two blocks with an open wedge between them.
    let (faces, each) = size(ExtrudeWay::Each, vec![1, 2]);
    assert_eq!(faces, 14);
    assert_near(each, 2.0);
    // The whole cube has no direction as a whole and just grows.
    let (faces, all) = size(ExtrudeWay::Together, (0..6).collect());
    assert_eq!(faces, 6);
    assert_near(all, 8.0);
}

#[test]
fn a_sheet_becomes_a_body_with_its_front_outside() {
    for (distance, transform) in [
        (0.2, Transform::default()),
        (-0.2, Transform::default()),
        (0.2, crooked()),
        (-0.2, crooked()),
    ] {
        let mut session = edit(plane_grid(1.0, 2).unwrap(), transform);
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        run(&mut session, extrude(distance));
        let mesh = mesh(&session);
        assert!(is_closed(mesh));
        assert_eq!(mesh.face_count(), 4 + 4 + 8);
        assert!(volume(mesh) > 0.0, "{distance}");
    }
}

#[test]
fn lengths_are_real_in_a_stretched_object() {
    let mut session = edit(cube(1.0).unwrap(), crooked());
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, extrude(0.3));
    // 1.5 m high because of the stretching, and 30 cm more.
    let bounds = mesh(&session).bounds().unwrap();
    assert_near(f64::from(bounds.max[2]) * 1.5, 1.8);
    run(&mut session, inset(0.05));
    let points = mesh(&session).points();
    let Elements::Faces(faces) = selected(&session) else {
        panic!("faces expected")
    };
    let face = mesh(&session).face(faces[0] as usize).unwrap();
    let left = face.iter().map(|&point| points[point as usize][0]);
    let left = left.fold(f32::INFINITY, f32::min);
    // 2 m wide: 5 cm are a fortieth.
    assert_near(f64::from(left), -0.5 + 0.025);
}

#[test]
fn a_ring_of_walls_grows_evenly() {
    let mut session = edit(cylinder(), Transform::default());
    let sides: Vec<_> = (0..14_u32)
        .filter(|&face| mesh(&session).face(face as usize).unwrap().len() == 4)
        .collect();
    assert_eq!(sides.len(), 12);
    select(&mut session, Elements::Faces(sides));
    run(&mut session, extrude(0.1));
    let bounds = mesh(&session).bounds().unwrap();
    assert!(bounds.max[0] > 0.59 && bounds.max[2] < 1.001);
    assert!(is_closed(mesh(&session)));
}

#[test]
fn bodies_that_touch_in_a_point_come_apart_there() {
    let mut session = edit(hourglass(), Transform::default());
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, extrude(0.1));
    // Each has its own corner there now.
    assert_eq!(mesh(&session).point_count(), 16);
    assert!(is_closed(mesh(&session)));
}

#[test]
fn an_open_edge_goes_on_where_its_face_ends() {
    let mut session = edit(plane_grid(1.0, 1).unwrap(), Transform::default());
    let right = Topology::of(mesh(&session)).edges().to_vec();
    let points = mesh(&session).points().to_vec();
    let right = right.into_iter().find(|edge| {
        let [a, b] = edge.map(|end| points[end as usize][0]);
        a > 0.4 && b > 0.4
    });
    select(&mut session, Elements::Edges(vec![right.unwrap()]));
    run(&mut session, extrude(0.5));
    let mesh = mesh(&session);
    let bounds = mesh.bounds().unwrap();
    assert_eq!((bounds.max[0], bounds.max[2]), (1.0, 0.0));
    assert_eq!(counts(mesh), (6, 7, 2));
    // The new face looks to the same side as the old one.
    let inner = Topology::of(mesh);
    let shared = right.and_then(|[a, b]| inner.edge_between(a, b)).unwrap();
    assert!(inner.joined_sides(shared).is_some());
    assert_eq!(selected(&session).len(), 1);
}

#[test]
fn a_wire_becomes_a_band_that_faces_one_way() {
    let points = (0..4).map(|x| [x as f32, 0.0, 0.0]).collect();
    let wire = MeshData::new(points, vec![0], vec![]).unwrap();
    // Written down against each other on purpose.
    let wire = wire.with_loose_edges(vec![[1, 0], [1, 2], [3, 2]]).unwrap();
    let mut session = edit(wire, Transform::default());
    run(&mut session, Command::SelectKind { kind: EDGES });
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, extrude(1.0));
    let mesh = mesh(&session);
    assert_eq!(counts(mesh), (8, 10, 3));
    let topology = Topology::of(mesh);
    let inner = (0..10).filter(|&edge| topology.sides(edge).len() == 2);
    let agreeing = inner.filter(|&edge| topology.joined_sides(edge).is_some());
    assert_eq!(agreeing.count(), 2);
}

#[test]
fn points_are_pulled_out_to_edges() {
    let mut session = edit(with_loose_parts(), Transform::default());
    run(&mut session, Command::SelectKind { kind: POINTS });
    // The end of the line goes straight on, the single point upwards.
    select(&mut session, Elements::Points(vec![5, 6]));
    run(&mut session, extrude(2.0));
    let mesh = mesh(&session);
    assert_eq!(mesh.points()[7..], [[5.0, 1.0, 0.0], [5.0, 5.0, 7.0]]);
    assert_eq!(mesh.loose_edges(), [[2, 4], [4, 5], [5, 7], [6, 8]]);
    assert_eq!(*selected(&session), Elements::Points(vec![7, 8]));
}

#[test]
fn where_bodies_touch_nothing_comes_open() {
    let all_but_one = (1..12).collect();
    for (faces, count) in [
        (vec![0, 6], 20),
        (vec![2, 8], 20),
        // Neighbours, as far as anybody can tell.
        (vec![0, 2], 18),
        (all_but_one, 16),
    ] {
        for tool in [inset(0.1), extrude(0.2)] {
            let mut session = edit(touching_cubes(), Transform::default());
            select(&mut session, Elements::Faces(faces.clone()));
            run(&mut session, tool);
            let mesh = mesh(&session);
            assert!(is_whole(mesh), "{faces:?}");
            assert_eq!(mesh.face_count(), count, "{faces:?}");
        }
    }
}

#[test]
fn a_frame_never_crosses_itself() {
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, inset(20.0));
    let Elements::Faces(faces) = selected(&session).clone() else {
        panic!("faces expected")
    };
    let mesh = mesh(&session);
    let corners = mesh.face(faces[0] as usize).unwrap().iter();
    for &point in corners {
        let [x, y, z] = mesh.points()[point as usize];
        assert!(x.abs() < 0.001 && y.abs() < 0.001 && z == 1.0);
    }
    assert_near(volume(mesh), 1.0);
}

#[test]
fn frames_around_several_faces() {
    let count = |each| {
        let mut session = edit(plane_grid(2.0, 2).unwrap(), Transform::default());
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        run(
            &mut session,
            Command::InsetFaces {
                thickness: 0.1,
                depth: 0.0,
                each,
            },
        );
        counts(mesh(&session))
    };
    // One frame of 8 faces around all; or 4 frames of 4.
    assert_eq!(count(false), (17, 28, 12));
    assert_eq!(count(true), (9 + 16, 12 + 32, 20));

    // Over the edge of a cube the frame stays on the faces.
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1, 2]));
    run(&mut session, inset(0.2));
    assert!(is_closed(mesh(&session)));
    assert_near(volume(mesh(&session)), 1.0);
}

#[test]
fn the_whole_body_has_no_rim() {
    let mut session = edit_cube();
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    assert_eq!(fails(&mut session, inset(0.1)), CoreError::NoRim);
    assert_eq!(
        fails(&mut session, Command::DeleteElements {}),
        CoreError::NothingLeft
    );
    let nothing = SelectBy::Nothing;
    run(&mut session, Command::SelectBy { by: nothing });
    assert_eq!(fails(&mut session, inset(0.1)), CoreError::NeedsFaces);
    assert_eq!(fails(&mut session, extrude(1.0)), CoreError::NoElements);
}

#[test]
fn deleting_takes_along_what_cannot_stay() {
    for (elements, expected) in [
        (Elements::Faces(vec![1]), (8, 12, 5)),
        (Elements::Edges(vec![[4, 5]]), (8, 11, 4)),
        (Elements::Points(vec![6]), (7, 9, 3)),
        (Elements::Points(vec![4, 5, 6, 7]), (4, 4, 1)),
    ] {
        let mut session = edit_cube();
        select(&mut session, elements.clone());
        run(&mut session, Command::DeleteElements {});
        assert_eq!(counts(mesh(&session)), expected, "{elements:?}");
        assert!(selected(&session).is_empty());
    }
    // The point that stood alone stays until it is meant itself.
    let mut session = edit(with_loose_parts(), Transform::default());
    select(&mut session, Elements::Faces(vec![0]));
    run(&mut session, Command::DeleteElements {});
    assert_eq!(counts(mesh(&session)), (4, 2, 0));
    select(&mut session, Elements::Points(vec![3]));
    run(&mut session, Command::DeleteElements {});
    assert_eq!(counts(mesh(&session)), (3, 2, 0));
}

#[test]
fn dissolving_leaves_no_hole() {
    // The edge between two faces: its ends are only bends then and go as well.
    let mut session = edit_cube();
    select(&mut session, Elements::Edges(vec![[4, 5]]));
    run(&mut session, Command::DissolveElements {});
    assert_eq!(counts(mesh(&session)), (6, 9, 5));
    assert!(is_closed(mesh(&session)));
    assert_near(volume(mesh(&session)), 0.5);

    // A corner: the three faces around it become one.
    let mut session = edit_cube();
    select(&mut session, Elements::Points(vec![6]));
    run(&mut session, Command::DissolveElements {});
    assert_eq!(counts(mesh(&session)), (7, 9, 4));
    assert!(is_closed(mesh(&session)));

    // Faces keep their outline.
    let mut session = edit(plane_grid(2.0, 2).unwrap(), Transform::default());
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, Command::DissolveElements {});
    assert_eq!(counts(mesh(&session)), (8, 8, 1));
    assert_eq!(*selected(&session), Elements::Faces(vec![0]));
    // And their superfluous points can go afterwards; a face keeps three corners.
    run(&mut session, Command::SelectKind { kind: POINTS });
    run(&mut session, Command::DissolveElements {});
    assert_eq!(counts(mesh(&session)), (3, 3, 1));
}

#[test]
fn what_cannot_be_one_face_is_not_dissolved() {
    // A ring around a hole has two outlines.
    let mut session = edit(plane_grid(3.0, 3).unwrap(), Transform::default());
    let ring = (0..9).filter(|&face| face != 4).collect();
    select(&mut session, Elements::Faces(ring));
    let error = fails(&mut session, Command::DissolveElements {});
    assert_eq!(error, CoreError::CannotDissolve);
    // A closed body has none.
    let mut session = edit_cube();
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    let error = fails(&mut session, Command::DissolveElements {});
    assert_eq!(error, CoreError::CannotDissolve);
    // Three faces at an edge cannot become one either.
    let mut session = edit(three_at_one_edge(), Transform::default());
    select(&mut session, Elements::Edges(vec![[0, 1]]));
    let error = fails(&mut session, Command::DissolveElements {});
    assert_eq!(error, CoreError::CannotDissolve);
}

#[test]
fn a_point_on_a_line_is_taken_out() {
    let mut session = edit(with_loose_parts(), Transform::default());
    select(&mut session, Elements::Points(vec![4]));
    run(&mut session, Command::DissolveElements {});
    assert_eq!(mesh(&session).loose_edges(), [[2, 4]]);
    assert_eq!(counts(mesh(&session)), (6, 5, 1));
}

#[test]
fn merging_makes_one_point() {
    // The top of a cube becomes the tip of a pyramid.
    let mut session = edit_cube();
    select(&mut session, Elements::Points(vec![4, 5, 6, 7]));
    let merge = |at| Command::MergePoints { at };
    run(&mut session, merge(MergeAt::Center));
    assert_eq!(counts(mesh(&session)), (5, 8, 5));
    assert!(is_closed(mesh(&session)));
    assert_near(volume(mesh(&session)), 1.0 / 3.0);
    assert_eq!(*selected(&session), Elements::Points(vec![4]));
    let error = fails(&mut session, merge(MergeAt::Center));
    assert_eq!(error, CoreError::TooFewPoints { needed: 2 });

    // Two opposite edges, each to its own middle: the top is only an edge then.
    let mut session = edit_cube();
    select(&mut session, Elements::Edges(vec![[4, 5], [6, 7]]));
    run(&mut session, merge(MergeAt::EachPiece));
    assert_eq!(counts(mesh(&session)), (6, 9, 5));
    assert!(is_closed(mesh(&session)));

    // Everything: one point is left.
    let mut session = edit_cube();
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, merge(MergeAt::Center));
    assert_eq!(counts(mesh(&session)), (1, 0, 0));
}

#[test]
fn a_hole_is_filled_like_it_was() {
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, Command::DeleteElements {});
    let rim = vec![[4, 5], [5, 6], [6, 7], [4, 7]];
    for elements in [
        Elements::Edges(rim.clone()),
        Elements::Points(vec![4, 5, 6, 7]),
        // Two edges across the hole.
        Elements::Edges(vec![[4, 5], [6, 7]]),
        // Three of the four.
        Elements::Edges(rim[..3].to_vec()),
    ] {
        let kind = elements.kind();
        select(&mut session, elements);
        run(&mut session, Command::FillGap { grid: false });
        assert!(is_closed(mesh(&session)));
        assert_near(volume(mesh(&session)), 1.0);
        assert_eq!(selected(&session).kind(), kind);
        assert_eq!(selected(&session).len(), 4);
        session.undo().unwrap().unwrap();
    }
    // There is a face already.
    select(&mut session, Elements::Points(vec![0, 1, 2, 3]));
    let error = fails(&mut session, Command::FillGap { grid: false });
    assert_eq!(error, CoreError::CannotFill);
}

#[test]
fn points_get_edges_and_faces() {
    let mut session = edit(with_loose_parts(), Transform::default());
    select(&mut session, Elements::Points(vec![1, 6]));
    run(&mut session, Command::FillGap { grid: false });
    assert!(mesh(&session).loose_edges().contains(&[1, 6]));
    // Five points in any order become one face without crossings.
    let ring = [0.0, 144.0, 288.0, 72.0, 216.0_f32].map(|angle| {
        let (y, x) = angle.to_radians().sin_cos();
        [x, y, 0.0]
    });
    let points = MeshData::new(ring.to_vec(), vec![0], vec![]).unwrap();
    let mut session = edit(points, Transform::default());
    run(&mut session, Command::SelectKind { kind: POINTS });
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, Command::FillGap { grid: false });
    let mesh = mesh(&session);
    let corners = mesh.face(0).unwrap().iter();
    let corners: Vec<_> = corners
        .map(|&point| space::exact(mesh.points()[point as usize]))
        .collect();
    // Twice the area of a regular pentagon, facing up.
    assert_near(
        space::area_normal(&corners).z,
        5.0 * 72.0_f64.to_radians().sin(),
    );
}

#[test]
fn faces_are_cut_into_grids() {
    for (cuts, shape, expected) in [
        (1, cube(1.0).unwrap(), (26, 48, 24)),
        (3, cube(1.0).unwrap(), (98, 192, 96)),
        (2, plane_grid(1.0, 1).unwrap(), (16, 24, 9)),
    ] {
        let before = volume(&shape);
        let mut session = edit(shape, Transform::default());
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        run(&mut session, Command::SubdivideElements { cuts });
        assert_eq!(counts(mesh(&session)), expected);
        assert_near(volume(mesh(&session)), before);
        assert_eq!(selected(&session).len(), expected.2);
    }
}

#[test]
fn faces_with_many_corners_are_cut_from_their_middle() {
    for cuts in 1..=4 {
        let mut session = edit(cylinder(), Transform::default());
        let before = volume(mesh(&session));
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        run(&mut session, Command::SubdivideElements { cuts });
        assert!(is_closed(mesh(&session)), "{cuts}");
        assert_near(volume(mesh(&session)), before);
        let mut lengths = mesh(&session).faces().map(<[u32]>::len);
        assert!(lengths.all(|length| length < 5), "{cuts}");
    }
}

#[test]
fn neighbours_of_a_cut_face_stay_joined_to_it() {
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, Command::SubdivideElements { cuts: 1 });
    // Four small faces, and four neighbours that have five corners now.
    assert_eq!(counts(mesh(&session)), (13, 20, 9));
    assert!(is_closed(mesh(&session)));
    assert_eq!(selected(&session).len(), 4);

    // Two opposite edges: straight across.
    let mut session = edit(plane_grid(1.0, 1).unwrap(), Transform::default());
    select(&mut session, Elements::Edges(vec![[0, 1], [2, 3]]));
    run(&mut session, Command::SubdivideElements { cuts: 2 });
    assert_eq!(counts(mesh(&session)), (8, 10, 3));
    for cuts in [0, 101] {
        let error = fails(&mut session, Command::SubdivideElements { cuts });
        assert_eq!(error, CoreError::CutsOutOfRange { max: 100 });
    }
}

#[test]
fn a_corner_in_a_straight_side_does_not_bend_inwards() {
    // The upper rim gets a corner in the middle of every edge, as exactly as numbers allow. The
    // lid inside of it falls into twelve quads.
    let mut session = edit(cylinder(), Transform::default());
    let rim = (0..12).map(|point| [12 + point, 12 + (point + 1) % 12]);
    select(&mut session, Elements::Edges(rim.collect()));
    run(&mut session, Command::SubdivideElements { cuts: 1 });
    run(&mut session, Command::SelectKind { kind: FACES });
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, Command::SubdivideElements { cuts: 1 });
    // Twelve sides with five corners, the quads, and the lower end.
    assert_eq!(mesh(&session).face_count(), 12 * 5 + 12 * 4 + 12);
}

#[test]
fn wires_are_cut_too() {
    let mut session = edit(with_loose_parts(), Transform::default());
    select(&mut session, Elements::Edges(vec![[4, 5]]));
    run(&mut session, Command::SubdivideElements { cuts: 1 });
    assert_eq!(mesh(&session).points()[7], [2.5, 1.0, 0.0]);
    assert_eq!(mesh(&session).loose_edges(), [[2, 4], [4, 7], [5, 7]]);
    assert_eq!(selected(&session).len(), 2);
}

#[test]
fn faces_that_are_inside_out_are_found() {
    for shape in [cube(1.0).unwrap(), cylinder()] {
        let count = shape.face_count() as u32;
        // Some faces, and then all of them.
        for wrong in [vec![0, 2, 3], (0..count).collect::<Vec<_>>()] {
            let mut session = edit(shape.clone(), Transform::default());
            select(&mut session, Elements::Faces(wrong));
            run(&mut session, Command::FlipFaces {});
            let nothing = SelectBy::Nothing;
            run(&mut session, Command::SelectBy { by: nothing });
            run(&mut session, Command::FixFacing {});
            assert!(is_closed(mesh(&session)));
            assert_near(volume(mesh(&session)), volume(&shape));
            let error = fails(&mut session, Command::FixFacing {});
            assert_eq!(error, CoreError::NothingChanges);
        }
    }
    // One wrong face is enough to choose; the ones around it show what is right.
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![3]));
    run(&mut session, Command::FlipFaces {});
    run(&mut session, Command::FixFacing {});
    assert_eq!(*mesh(&session), cube(1.0).unwrap());
    // A flat sheet has no outside: most faces decide.
    let mut session = edit(plane_grid(1.0, 3).unwrap(), Transform::default());
    select(&mut session, Elements::Faces(vec![0, 4]));
    run(&mut session, Command::FlipFaces {});
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, Command::FixFacing {});
    let points = mesh(&session).points();
    for face in mesh(&session).faces() {
        let corners: Vec<_> = face
            .iter()
            .map(|&point| space::exact(points[point as usize]))
            .collect();
        assert!(space::area_normal(&corners).z > 0.0);
    }
}

#[test]
fn a_body_that_is_inside_out_is_known() {
    let is_inside_out = |session: &Session| session.document().is_inside_out().unwrap();
    for (shape, away) in [(cube(1.0).unwrap(), 0.0), (cylinder(), 4000.0)] {
        let points = shape.points().iter().map(|&[x, y, z]| [x + away, y, z]);
        let shape = shape.with_points(points.collect()).unwrap();
        let mut session = edit(shape, Transform::default());
        assert!(!is_inside_out(&session));
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        run(&mut session, Command::FlipFaces {});
        assert!(is_inside_out(&session));
        run(&mut session, Command::StopEditing {});
        assert!(!is_inside_out(&session));
    }
    // A sheet has no inside.
    let mut session = edit(plane_grid(1.0, 3).unwrap(), Transform::default());
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, Command::FlipFaces {});
    assert!(!is_inside_out(&session));
}

/// Cubes with the same middle, all of them looking outwards.
fn nested_cubes(sizes: &[f32]) -> MeshData {
    let cube = cube(1.0).unwrap();
    let points = sizes.iter().flat_map(|size| {
        let place = move |[x, y, z]: [f32; 3]| [x * size, y * size, (z - 0.5) * size];
        cube.points().iter().map(move |&point| place(point))
    });
    let corners = (0..sizes.len() as u32)
        .flat_map(|it| cube.corners().iter().map(move |&corner| 8 * it + corner));
    let starts = (0..=6 * sizes.len() as u32).map(|it| 4 * it).collect();
    MeshData::new(points.collect(), starts, corners.collect()).unwrap()
}

#[test]
fn what_is_hollow_stays_hollow() {
    // How large the cubes are, and which of them look inwards before and afterwards.
    let sizes = [4.0_f32, 3.0, 2.0, 1.0];
    let cases = [
        // A hollow cube with one of its faces turned, also in the inner skin.
        (2, vec![0], vec![1], vec![1]),
        (2, vec![6], vec![1], vec![1]),
        (2, vec![6, 7], vec![1], vec![1]),
        // Two bodies in each other, which are no hollow one.
        (2, vec![0], vec![], vec![]),
        // All of it inside out.
        (2, vec![], vec![0], vec![1]),
        // A cube in the hollow, inside out.
        (3, vec![], vec![1, 2], vec![1]),
        // The hollow in it goes with it.
        (4, vec![], vec![1, 2], vec![1, 3]),
        (4, vec![1, 8, 13, 20], vec![1, 3], vec![1, 3]),
        (4, vec![], vec![0, 2], vec![1, 3]),
    ];
    for (count, faces, before, after) in cases {
        let mut session = edit(nested_cubes(&sizes[..count]), Transform::default());
        let inwards = before.iter().flat_map(|it| 6 * it..6 * it + 6);
        // Twice turned is not turned.
        let wrong: Vec<u32> = (0..6 * count as u32)
            .filter(|face| inwards.clone().any(|it| it == *face) != faces.contains(face))
            .collect();
        if !wrong.is_empty() {
            select(&mut session, Elements::Faces(wrong));
            run(&mut session, Command::FlipFaces {});
        }
        let nothing = SelectBy::Nothing;
        run(&mut session, Command::SelectBy { by: nothing });
        if before == after && faces.is_empty() {
            fails(&mut session, Command::FixFacing {});
        } else {
            run(&mut session, Command::FixFacing {});
        }
        let sign = |it: usize| {
            if after.contains(&(it as u32)) {
                -1.0
            } else {
                1.0
            }
        };
        let sizes = sizes[..count].iter().enumerate();
        let expected = sizes.map(|(it, size)| sign(it) * f64::from(size.powi(3)));
        assert_near(volume(mesh(&session)), expected.sum());
    }
    // Only what is selected is turned, but the rest says where it lies.
    let mut session = edit(nested_cubes(&[2.0, 1.0]), Transform::default());
    select(&mut session, Elements::Faces((6..12).collect()));
    run(&mut session, Command::FlipFaces {});
    fails(&mut session, Command::FixFacing {});
    select(&mut session, Elements::Faces(vec![7]));
    run(&mut session, Command::FlipFaces {});
    run(&mut session, Command::FixFacing {});
    assert_near(volume(mesh(&session)), 7.0);
}

#[test]
fn points_are_moved_turned_and_pressed_flat() {
    let mut session = edit_cube();
    select(&mut session, Elements::Faces(vec![1]));
    let offset = [0.0, 0.0, 0.5];
    run(&mut session, Command::MoveElements { offset, soft: None });
    assert_near(volume(mesh(&session)), 1.5);
    let turn = Command::RotateElements {
        axis: [0.0, 0.0, 2.0],
        angle: std::f32::consts::PI,
        pivot: [0.0; 3],
        soft: None,
    };
    run(&mut session, turn);
    let [x, y, z] = mesh(&session).points()[4];
    assert!((x - 0.5).abs() < 1e-6 && (y - 0.5).abs() < 1e-6 && z == 1.5);
    let resize = |factor| Command::ResizeElements {
        factor,
        pivot: [0.0, 0.0, 1.5],
        soft: None,
    };
    run(&mut session, resize([0.5, 0.5, 1.0]));
    let [x, y, _] = mesh(&session).points()[4];
    assert!((x - 0.25).abs() < 1e-6 && (y - 0.25).abs() < 1e-6);
    let error = fails(&mut session, resize([-1.0, 1.0, 1.0]));
    assert_eq!(error, CoreError::NegativeFactor);
    let far = [2e6, 0.0, 0.0];
    let error = fails(
        &mut session,
        Command::MoveElements {
            offset: far,
            soft: None,
        },
    );
    assert_eq!(error, CoreError::ObjectOutOfRange);
    let error = fails(
        &mut session,
        Command::MoveElements {
            offset: [f32::NAN; 3],
            soft: None,
        },
    );
    assert!(matches!(error, CoreError::Mesh(_)), "{error:?}");
}

#[test]
fn linked_copies_change_together() {
    let mut session = edit_cube();
    let object = session.document().editing().unwrap().object;
    let copy = Command::DuplicateObjects {
        objects: vec![object],
        offset: [2.0, 0.0, 0.0],
        linked: true,
    };
    run(&mut session, copy);
    // Something else is selected now.
    assert_eq!(session.document().edit(), None);
    run(
        &mut session,
        Command::StartEditing {
            object,
            kind: FACES,
        },
    );
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, extrude(1.0));
    let infos = session.document().object_infos().unwrap();
    assert!(infos.iter().all(|info| info.face_count == 10));
}

#[test]
fn editing_ends_with_the_object() {
    let mut session = edit_cube();
    let object = session.document().editing().unwrap().object;
    let objects = vec![object];
    // Selecting the same object again changes nothing.
    run(&mut session, Command::SetSelection { objects });
    assert!(session.document().edit().is_some());
    for command in [
        Command::SetSelection { objects: vec![] },
        Command::DeleteObjects {
            objects: vec![object],
        },
        Command::SetVisible {
            objects: vec![object],
            visible: false,
        },
        Command::StopEditing {},
    ] {
        run(&mut session, command);
        assert_eq!(session.document().edit(), None);
        session.undo().unwrap().unwrap();
        assert!(session.document().edit().is_some());
    }
    run(
        &mut session,
        Command::SetVisible {
            objects: vec![object],
            visible: false,
        },
    );
    let start = Command::StartEditing {
        object,
        kind: FACES,
    };
    assert_eq!(fails(&mut session, start), CoreError::HiddenObject);
}

#[test]
fn choosing_elements_is_one_step_but_beginning_is_another() {
    let mut session = edit_cube();
    let depth = session.depth();
    for face in 0..4 {
        select(&mut session, Elements::Faces(vec![face]));
    }
    assert_eq!(session.depth(), depth + 1);
    session.undo().unwrap().unwrap();
    assert!(selected(&session).is_empty());
    session.undo().unwrap().unwrap();
    assert_eq!(session.document().edit(), None);
}

#[test]
fn a_selection_grows_and_shrinks() {
    let mut session = edit(plane_grid(5.0, 5).unwrap(), Transform::default());
    let by = |session: &mut Session, by| {
        run(session, Command::SelectBy { by });
        selected(session).len()
    };
    select(&mut session, Elements::Faces(vec![12]));
    assert_eq!(by(&mut session, SelectBy::More), 9);
    assert_eq!(by(&mut session, SelectBy::Less), 1);
    assert_eq!(by(&mut session, SelectBy::Invert), 24);
    assert_eq!(by(&mut session, SelectBy::Linked), 25);
    select(&mut session, Elements::Points(vec![14]));
    assert_eq!(by(&mut session, SelectBy::More), 5);
    assert_eq!(by(&mut session, SelectBy::Less), 1);
    // Only the piece that is hit.
    let mut session = edit(with_loose_parts(), Transform::default());
    select(&mut session, Elements::Points(vec![0]));
    assert_eq!(by(&mut session, SelectBy::Linked), 6);
}

#[test]
fn faces_move_into_an_object_of_their_own_and_back() {
    let mut session = edit(cube(1.0).unwrap(), crooked());
    let object = session.document().editing().unwrap().object;
    select(&mut session, Elements::Faces(vec![1, 2]));
    run(&mut session, Command::SeparateFaces {});
    assert_eq!(counts(mesh(&session)), (8, 11, 4));
    let infos = session.document().object_infos().unwrap();
    assert_eq!(infos.len(), 2);
    assert_eq!((infos[1].face_count, infos[1].point_count), (2, 6));
    assert_eq!(infos[1].transform, infos[0].transform);

    let objects = vec![object, infos[1].id];
    let join = Command::JoinObjects {
        objects,
        into: object,
    };
    run(&mut session, join);
    let infos = session.document().object_infos().unwrap();
    assert_eq!(infos.len(), 1);
    assert_eq!((infos[0].face_count, infos[0].point_count), (6, 14));
}

#[test]
fn joined_objects_stay_where_they_were() {
    let mut document = Document::default();
    let names = [Transform::default(), crooked(), Transform::at([9.0; 3])];
    let ids = names.map(|place| document.add_mesh_object("shape.cube", cube(1.0).unwrap(), place));
    let mut session = Session::new(document);
    run(
        &mut session,
        Command::AttachObjects {
            objects: vec![ids[2]],
            to: ids[0],
        },
    );
    let before = [0, 1].map(|index| {
        let bounds = session.document().exact_bounds(ids[index]);
        bounds.unwrap().unwrap()
    });
    let join = Command::JoinObjects {
        objects: vec![ids[0], ids[1]],
        into: ids[1],
    };
    run(&mut session, join);
    let after = session.document().exact_bounds(ids[1]).unwrap().unwrap();
    for axis in 0..3 {
        let min = before[0].min[axis].min(before[1].min[axis]);
        let max = before[0].max[axis].max(before[1].max[axis]);
        assert_near(after.min[axis].into(), min.into());
        assert_near(after.max[axis].into(), max.into());
    }
    let follower = session.document().object(ids[2]).unwrap();
    assert_eq!(follower.follows, Some(ids[1]));
}

#[test]
fn the_origin_moves_but_the_object_does_not() {
    let mut document = Document::default();
    let object = document.add_mesh_object("shape.cube", cube(1.0).unwrap(), crooked());
    let mut session = Session::new(document);
    let copy = Command::DuplicateObjects {
        objects: vec![object],
        offset: [4.0, 0.0, 0.0],
        linked: true,
    };
    run(&mut session, copy);
    let places = |session: &Session| {
        let document = session.document();
        let ids: Vec<_> = document.object_ids().collect();
        ids.into_iter()
            .map(|id| document.exact_bounds(id).unwrap().unwrap())
            .collect::<Vec<_>>()
    };
    let before = places(&session);
    let origin = |at| Command::SetOrigin {
        objects: vec![object],
        at,
    };
    run(&mut session, origin(OriginAt::Center));
    let mesh = session.document().mesh_of(object).unwrap();
    assert_eq!(mesh.bounds().unwrap().min, [-0.5; 3]);
    for (before, after) in before.iter().zip(places(&session)) {
        for axis in 0..3 {
            assert_near(before.min[axis].into(), after.min[axis].into());
            assert_near(before.max[axis].into(), after.max[axis].into());
        }
    }
    run(&mut session, origin(OriginAt::Base));
    let mesh = session.document().mesh_of(object).unwrap();
    assert_eq!(*mesh.points(), *cube(1.0).unwrap().points());
}

#[test]
fn parts_can_be_found_without_seeing_them() {
    let transform = Transform {
        position: [3.0, 0.0, 0.0],
        scale: [2.0, 1.0, 1.0],
        ..Transform::default()
    };
    let mut session = edit(cube(1.0).unwrap(), transform);
    let faces = session.document().edit_parts(100).unwrap();
    assert_eq!(faces.len(), 6);
    let top = faces.iter().find(|it| it.facing == Some([0.0, 0.0, 1.0]));
    let top = top.unwrap();
    assert_eq!((top.middle, top.size), ([3.0, 0.0, 1.0], [2.0, 1.0, 0.0]));
    let PartName::Number(face) = top.name else {
        panic!("a face has a number");
    };

    select(&mut session, Elements::Faces(vec![face]));
    let info = session.document().edit_info().unwrap().unwrap();
    assert_eq!(info.middle, Some([3.0, 0.0, 1.0]));
    // Those that are selected come first.
    let first = session.document().edit_parts(1).unwrap();
    assert!(first.len() == 1 && first[0].selected && first[0].name == top.name);

    run(&mut session, Command::SelectKind { kind: EDGES });
    let edges = session.document().edit_parts(100).unwrap();
    assert_eq!(edges.iter().filter(|it| it.selected).count(), 4);
    let PartName::Ends(ends) = edges[0].name else {
        panic!("an edge has two ends");
    };
    select(&mut session, Elements::Edges(vec![ends]));
    assert_eq!(selected(&session).len(), 1);

    run(&mut session, Command::StopEditing {});
    assert!(session.document().edit_parts(100).unwrap().is_empty());
}

#[test]
fn a_file_and_a_journal_remember_what_was_selected() {
    let mut session = edit_cube();
    select(&mut session, Elements::Edges(vec![[4, 5]]));
    let file = session.document().to_file(None).unwrap();
    assert_eq!(Document::from_file(&file).unwrap(), *session.document());

    let mut session = Session::default();
    session.open(&file).unwrap();
    run(&mut session, extrude(0.5));
    run(&mut session, Command::StopEditing {});
    let journal = session.take_journal();
    let mut recovered = Session::default();
    recovered.recover(Some(&file), &journal).unwrap();
    assert_eq!(recovered.document(), session.document());
}

fn any_elements() -> impl Strategy<Value = (ElementKind, Vec<prop::sample::Index>)> {
    let kind = prop_oneof![Just(FACES), Just(EDGES), Just(POINTS)];
    (
        kind,
        prop::collection::vec(any::<prop::sample::Index>(), 1..6),
    )
}

/// The same choice whatever the mesh looks like by then.
fn choose(mesh: &MeshData, kind: ElementKind, picks: &[prop::sample::Index]) -> Option<Elements> {
    let topology = Topology::of(mesh);
    let count = match kind {
        ElementKind::Faces => mesh.face_count(),
        ElementKind::Edges => topology.edge_count(),
        ElementKind::Points => mesh.point_count(),
    };
    let picks = (count > 0).then(|| picks.iter().map(|pick| pick.index(count) as u32))?;
    Some(match kind {
        ElementKind::Faces => Elements::Faces(picks.collect()),
        ElementKind::Edges => Elements::Edges(picks.map(|edge| topology.ends(edge)).collect()),
        ElementKind::Points => Elements::Points(picks.collect()),
    })
}

fn any_choice() -> impl Strategy<Value = Command> {
    let which = prop_oneof![
        Just(ElementTrait::OpenEdges),
        Just(ElementTrait::CrowdedEdges),
        Just(ElementTrait::Loose),
        Just(ElementTrait::InteriorFaces),
        Just(ElementTrait::Triangles),
        Just(ElementTrait::ManySided),
        Just(ElementTrait::SharpEdges)
    ];
    let by = prop_oneof![
        Just(SimilarBy::Size),
        Just(SimilarBy::Direction),
        Just(SimilarBy::Count)
    ];
    let angle = || 0.0_f32..1.5;
    prop_oneof![
        (which, angle()).prop_map(|(which, angle)| Command::SelectTrait { which, angle }),
        (by, 0.0_f32..1.0, angle()).prop_map(|(by, difference, angle)| Command::SelectSimilar {
            by,
            difference,
            angle,
        }),
        Just(Command::SelectPath {}),
        (2..5_u32, 0..3_u32).prop_map(|(step, first)| Command::SelectEvery { step, first }),
    ]
}

fn any_form() -> impl Strategy<Value = Command> {
    let soft = || {
        prop::option::of((0.1_f32..1.0, any::<bool>())).prop_map(|soft| {
            soft.map(|(radius, connected)| Soft {
                radius,
                falloff: Falloff::Smooth,
                connected,
            })
        })
    };
    prop_oneof![
        (-0.3_f32..0.3, soft())
            .prop_map(|(distance, soft)| Command::InflateElements { distance, soft }),
        (any_axis(), any_axis(), -0.8_f32..0.8, 0.0_f32..1.0, soft()).prop_map(
            |(along, up, angle, middle, soft)| Command::ShearElements {
                along,
                up,
                angle,
                pivot: [middle; 3],
                soft,
            }
        ),
        (0.1_f32..1.0, 1..4_u32, any::<bool>(), soft()).prop_map(
            |(strength, repeats, rim, soft)| Command::RelaxElements {
                strength,
                repeats,
                rim,
                soft,
            }
        ),
        (0.1_f32..1.0, soft()).prop_map(|(share, soft)| Command::ElementsToSphere { share, soft }),
        (0.01_f32..0.2, any::<u32>(), soft()).prop_map(|(distance, seed, soft)| {
            Command::ScatterElements {
                distance,
                seed,
                soft,
            }
        }),
    ]
}

/// Full turns and others, around axes that often run right through points and along edges.
fn any_spin() -> impl Strategy<Value = Command> {
    let coarse = || prop::array::uniform3((-2..=2_i8).prop_map(|step| f32::from(step) / 2.0));
    let fine = || prop::array::uniform3(-1.0_f32..1.0);
    let angle = prop_oneof![Just(std::f32::consts::TAU), -7.0_f32..7.0];
    let rise = prop_oneof![Just(0.0_f32), -1.0_f32..1.0];
    let axis = prop_oneof![coarse(), fine()];
    let pivot = prop::option::of(prop_oneof![coarse(), fine()]);
    (angle, 1..8_u32, axis, pivot, rise).prop_map(|(angle, steps, axis, pivot, rise)| {
        Command::SpinElements {
            angle,
            steps,
            axis,
            pivot,
            rise,
        }
    })
}

fn any_axis() -> impl Strategy<Value = Axis> {
    prop_oneof![Just(Axis::X), Just(Axis::Y), Just(Axis::Z)]
}

/// Planes in any direction, and some that run right through points and along edges.
fn any_bisect() -> impl Strategy<Value = Command> {
    let coarse = prop::array::uniform3((-2..=2_i8).prop_map(|step| f32::from(step) / 2.0));
    let fine = || prop::array::uniform3(-1.0_f32..1.0);
    let keep = prop_oneof![
        2 => Just(BisectKeep::Both),
        1 => Just(BisectKeep::Front),
        1 => Just(BisectKeep::Back)
    ];
    let place = prop_oneof![coarse.clone(), fine()];
    let direction = prop_oneof![coarse, fine()];
    (place, direction, keep, any::<bool>(), any::<bool>()).prop_map(
        |(place, direction, keep, close, is_near)| Command::Bisect {
            // Half of the objects stand elsewhere.
            place: match is_near {
                true => place,
                false => crooked().apply(place),
            },
            direction,
            keep,
            close,
        },
    )
}

fn any_tool() -> impl Strategy<Value = Command> {
    let length = -0.5_f32..0.5;
    let way = prop_oneof![
        Just(ExtrudeWay::Together),
        Just(ExtrudeWay::EvenThickness),
        Just(ExtrudeWay::Each)
    ];
    let by = prop_oneof![
        Just(SelectBy::Linked),
        Just(SelectBy::More),
        Just(SelectBy::Less),
        Just(SelectBy::Invert),
        Just(SelectBy::Loop),
        Just(SelectBy::Ring)
    ];
    prop_oneof![
        3 => (length.clone(), way).prop_map(|(distance, way)| Command::ExtrudeElements {
            distance,
            way,
            direction: None,
        }),
        2 => (0.01_f32..0.4, length.clone(), any::<bool>()).prop_map(
            |(thickness, depth, each)| Command::InsetFaces {
                thickness,
                depth,
                each,
            }
        ),
        2 => prop_oneof![Just(MergeAt::Center), Just(MergeAt::EachPiece)]
            .prop_map(|at| Command::MergePoints { at }),
        1 => (0..20_u32).prop_map(|to| Command::WeldPoints { to }),
        2 => any::<bool>().prop_map(|grid| Command::FillGap { grid }),
        3 => (0..3_u32, -2..3).prop_map(|(cuts, twist)| Command::BridgeEdges { cuts, twist }),
        1 => (0.001_f32..0.5).prop_map(|distance| Command::MergeNearPoints { distance }),
        1 => Just(Command::DeleteLoose {}),
        1 => (0..8_u32).prop_map(|most_edges| Command::CloseHoles { most_edges }),
        1 => (0.0_f32..1.5).prop_map(|angle| Command::DissolveFlat { angle }),
        1 => (1..3_u32).prop_map(|cuts| Command::SubdivideElements { cuts }),
        2 => (1..4_u32).prop_map(|cuts| Command::UnsubdivideFaces { cuts }),
        2 => (1..3_u32, -0.9_f32..0.9)
            .prop_map(|(cuts, slide)| Command::CutLoop { edge: None, cuts, slide }),
        1 => (-1.0_f32..1.0).prop_map(|amount| Command::SlideEdges { amount }),
        2 => (prop::array::uniform3(-1.0_f32..1.0), 0.0_f32..=1.0)
            .prop_map(|(direction, amount)| Command::SlidePoints { direction, amount }),
        3 => any_bisect(),
        3 => any_spin(),
        // Many of these points are not there; the paths of `tests/knife.rs` fit their mesh.
        2 => (prop::collection::vec(0..16_u32, 2..4), prop::array::uniform3(-1.0_f64..1.0)).prop_map(
            |(points, direction)| Command::Knife {
                path: points.into_iter().map(|point| KnifePlace::Point { point }).collect(),
                eye: None,
                direction,
            }
        ),
        1 => (any_axis(), any::<bool>()).prop_map(|(axis, positive)| Command::Symmetrize {
            axis,
            keep: if positive { AxisSide::Positive } else { AxisSide::Negative },
        }),
        3 => (0.001_f32..0.6, 1..5_u32)
            .prop_map(|(width, segments)| Command::BevelEdges { width, segments }),
        2 => Just(Command::DeleteElements {}),
        2 => Just(Command::DissolveElements {}),
        1 => Just(Command::FlipFaces {}),
        1 => Just(Command::FixFacing {}),
        1 => any::<bool>().prop_map(|smooth| Command::SetFacesSmooth { smooth }),
        2 => any::<bool>().prop_map(|sharp| Command::MarkSharp { sharp }),
        2 => any::<bool>().prop_map(|is_seam| Command::SetSeam { is_seam }),
        1 => Just(Command::SeparateFaces {}),
        1 => by.prop_map(|by| Command::SelectBy { by }),
        2 => (any::<bool>(), -0.2_f32..0.2).prop_map(|(center, height)| {
            let way = if center { TriangleWay::Center } else { TriangleWay::Corners };
            Command::Triangulate { way, height }
        }),
        2 => (0.0_f32..1.5, 0.0_f32..1.5)
            .prop_map(|(bend, slant)| Command::JoinTriangles { bend, slant }),
        2 => Just(Command::SplitElements {}),
        2 => prop_oneof![Just([0.0; 3]), prop::array::uniform3(-0.5_f32..0.5)]
            .prop_map(|offset| Command::RipElements { offset }),
        2 => any_choice(),
        2 => any_form(),
        3 => any::<bool>().prop_map(|on| Command::SetMirror { on }),
        1 => prop::array::uniform3(length).prop_map(|offset| Command::MoveElements { offset, soft: None }),
        1 => (prop::array::uniform3(-0.4_f32..0.4), 0.05_f32..2.0, any::<bool>()).prop_map(|(offset, radius, connected)| {
            let soft = Some(Soft { radius, falloff: Falloff::Round, connected });
            Command::MoveElements { offset, soft }
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(400), failure_persistence: None, ..Default::default() })]

    /// Whatever is done in whatever order: the mesh stays whole, a refused tool changes
    /// nothing, and undo leads back to the beginning.
    #[test]
    fn any_tools_in_any_order_leave_a_whole_mesh(
        shape in 0..6_usize,
        steps in prop::collection::vec((any_elements(), any_tool()), 1..9),
    ) {
        let transform = if shape % 2 == 0 { Transform::default() } else { crooked() };
        let mut session = edit(all_meshes().swap_remove(shape), transform);
        let start = session.document().clone();
        let depth = session.depth();
        for ((kind, picks), tool) in steps {
            if let Some(elements) = choose(mesh(&session), kind, &picks) {
                select(&mut session, elements);
            }
            let before = session.document().clone();
            let again = {
                let mut copy = Session::new(before.clone());
                copy.execute(tool.clone()).map(|_| copy.document().clone())
            };
            match session.execute(tool) {
                Ok(_) => {
                    check(session.document());
                    prop_assert_eq!(&again.unwrap(), session.document());
                }
                Err(_) => prop_assert_eq!(session.document(), &before),
            }
            // Growing without end would only make the test slow.
            if mesh(&session).face_count() > 3000 {
                break;
            }
        }
        while session.depth() > depth {
            session.undo().unwrap().unwrap();
        }
        prop_assert_eq!(session.document(), &start);
    }
}
