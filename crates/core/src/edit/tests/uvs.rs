//! Which part of a picture the faces show, and what the tools make of it.

use super::sharp::{carry_out, marked_block, uses};
use super::slots::side_of;
use super::*;
use crate::arrange::Axis;
use crate::edit::AxisSide;
use crate::edit::combine::{Combining, Other, combine as combine_bodies};
use crate::edit::uvs::{Faces, lay_rest};
use crate::mesh::Look;
use crate::modifiers::{Beside, Made, Modifier, Stack, WallSide};
use crate::unwrap::{Laid, Layout};
use std::sync::Arc;

/// Where a place on one side of the cube is in the picture: every side has a part of its own, some
/// of them mirrored, all of them askew.
fn shown(side: u16, place: [f32; 3]) -> [f32; 2] {
    let across = usize::from(side - 1) / 2;
    let [a, b] = [(across + 1) % 3, (across + 2) % 3].map(|axis| place[axis]);
    let far = 2.0 * f32::from(side);
    [0.7 * a + 0.1 * b + far, 0.4 * b - 0.2 * a]
}

/// A cube of 1 m that stands on the ground, cut into squares.
fn with_picture(mesh: &MeshData) -> MeshData {
    let uvs = mesh.faces().flat_map(|face| {
        let side = side_of(mesh, face).unwrap();
        let places = face.iter().map(|&point| mesh.points()[point as usize]);
        places.map(move |place| shown(side, place))
    });
    // Not what one would think who sees them, so that a tool that forgets it is found out.
    let laid = Laid {
        layout: Layout::Pieces,
        by_hand: false,
    };
    let uvs: Vec<_> = uvs.collect();
    assert_ne!(Laid::seen(&uvs), Some(laid));
    mesh.clone().with_uvs_laid(uvs, Some(laid)).unwrap()
}

fn block() -> Session {
    edit(with_picture(mesh(&marked_block())), Transform::default())
}

/// Corners of faces in the sides of the cube that show something else than before.
fn misplaced(mesh: &MeshData) -> usize {
    let mut count = 0;
    for (number, face) in mesh.faces().enumerate() {
        let Some(side) = side_of(mesh, face) else {
            continue;
        };
        for (&point, uv) in face.iter().zip(mesh.uvs_of(number)) {
            let wanted = shown(side, mesh.points()[point as usize]);
            let is_there = (0..2).all(|axis| (uv[axis] - wanted[axis]).abs() < 1e-3);
            count += usize::from(!is_there);
        }
    }
    count
}

fn uv_area(mesh: &MeshData, face: usize) -> f64 {
    let uvs = mesh.uvs_of(face);
    let next = uvs.iter().cycle().skip(1);
    let parts = uvs.iter().zip(next);
    let sum: f64 = parts
        .map(|(a, b)| f64::from(a[0]) * f64::from(b[1]) - f64::from(b[0]) * f64::from(a[1]))
        .sum();
    sum.abs() / 2.0
}

fn area(mesh: &MeshData, face: usize) -> f64 {
    let corners = mesh.face(face).unwrap().iter();
    let places: Vec<_> = corners
        .map(|&it| exact(mesh.points()[it as usize]))
        .collect();
    clear_normal(&places, glam::DVec3::ZERO).length() / 2.0
}

/// How much larger or smaller the picture is on a face than it was on the cube, where a square
/// metre shows 0.3 of it.
fn stretched(mesh: &MeshData, face: usize) -> f64 {
    uv_area(mesh, face) / area(mesh, face) / 0.3
}

#[test]
fn tools_leave_the_picture_where_it_is() {
    let block = block();
    assert_eq!(misplaced(mesh(&block)), 0);
    let mut wrong = vec![];
    for (before, tool, _) in uses() {
        let mut session = block.clone();
        if let Some(before) = before {
            carry_out(&mut session, before);
        }
        let old = mesh(&session).clone();
        carry_out(&mut session, tool);
        let name = session.history().undo.unwrap().name();
        for (_, mesh) in session.document().meshes() {
            if mesh.uvs().len() != mesh.corner_count() {
                wrong.push(format!("{name}: no picture"));
            }
            if mesh.laid() != old.laid() && name != "mesh.transformPlaces" {
                wrong.push(format!("{name}: {:?}", mesh.laid()));
            }
            // They are there to lay the surface out in another way.
            if name == "mesh.setSeam" || name == "mesh.transformPlaces" {
                continue;
            }
            // Points that only go elsewhere stretch the surface, and the picture with it.
            if mesh.faces().eq(old.faces()) {
                if mesh.uvs() != old.uvs() {
                    wrong.push(format!("{name}: the picture has not stayed on the points"));
                }
                continue;
            }
            // One half shows the picture of the other one, in the same size.
            if name == "mesh.symmetrize" {
                let faces = 0..mesh.face_count();
                let is_whole = |face: usize| (stretched(mesh, face) - 1.0).abs() < 1e-3;
                if !faces.clone().all(is_whole) {
                    wrong.push(format!("{name}: the picture is stretched"));
                }
                continue;
            }
            let count = misplaced(mesh);
            if count > 0 {
                wrong.push(format!("{name}: {count} corners"));
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn walls_get_a_picture_of_the_usual_size() {
    let mut session = block();
    select(&mut session, Elements::Faces(vec![0]));
    run(&mut session, extrude(0.5));
    let mesh = mesh(&session);
    let walls = (0..mesh.face_count()).filter(|&face| {
        let is_side = side_of(mesh, mesh.face(face).unwrap()).is_some();
        !is_side
    });
    let walls: Vec<_> = walls.collect();
    assert_eq!(walls.len(), 5);
    for face in walls {
        let stretched = stretched(mesh, face);
        assert!((0.4..2.5).contains(&stretched), "{face}: {stretched}");
    }
}

#[test]
fn effects_keep_the_picture() {
    let block = mesh(&block()).clone();
    let edges: Vec<_> = Topology::of(&block).edges().to_vec();
    // Sharp everywhere, so that it stays a cube.
    let looks = edges.into_iter().map(|edge| (edge, Look::Sharp));
    let block = block.with_edge_looks(looks.collect()).unwrap();
    let effects = [
        Modifier::Repeat {
            count: 3,
            beside: Beside::default(),
            gap: [1.0, 0.0, 0.0],
            join: true,
        },
        Modifier::Thicken {
            thickness: 0.1,
            side: WallSide::Inside,
        },
        Modifier::SmoothSurface { level: 2 },
        Modifier::Simplify { share: 0.3 },
        Modifier::RoundEdges {
            width: 0.05,
            segments: 2,
            angle: 0.5,
        },
        Modifier::Mirror {
            axis: Axis::X,
            keep: AxisSide::default(),
            offset: 5.0,
        },
    ];
    for effect in effects {
        let stack = Stack::new(vec![effect], [1.0; 3]);
        let shape = Made::of(&Arc::new(block.clone()), &stack);
        let mesh = &shape.mesh;
        assert_ne!(mesh.face_count(), block.face_count(), "{effect:?}");
        assert_eq!(mesh.uvs().len(), mesh.corner_count(), "{effect:?}");
        assert_eq!(mesh.laid(), block.laid(), "{effect:?}");
        assert_eq!(misplaced(mesh), 0, "{effect:?}");
    }
}

#[test]
fn a_sheet_gets_walls_with_a_picture() {
    let sheet = plane_grid(1.0, 2).unwrap();
    let uvs = sheet.corners().iter().map(|&point| {
        let [x, y, _] = sheet.points()[point as usize];
        [x, y]
    });
    let sheet = sheet.clone().with_uvs(uvs.collect()).unwrap();
    let thick = Modifier::Thicken {
        thickness: 0.25,
        side: WallSide::Both,
    };
    let stack = Stack::new(vec![thick], [1.0; 3]);
    let shape = Made::of(&Arc::new(sheet), &stack);
    let mesh = &shape.mesh;
    for face in 0..mesh.face_count() {
        let ratio = uv_area(mesh, face) / area(mesh, face);
        assert!((ratio - 1.0).abs() < 1e-4, "{face}: {ratio}");
    }
}

#[test]
fn a_hole_shows_the_picture_of_what_cut_it() {
    let block = with_picture(&cube(1.0).unwrap());
    let rod = Shape::Cylinder {
        radius: 0.2,
        height: 3.0,
        segments: 12,
    };
    for has_picture in [true, false] {
        let mut rod = rod.mesh().unwrap();
        if has_picture {
            let uvs = vec![[0.5, 0.5]; rod.corner_count()];
            rod = rod.with_uvs(uvs).unwrap();
        }
        let other = Other {
            mesh: Arc::new(rod),
            transform: Transform::at([0.1, 0.0, -1.0]),
            slots: vec![],
        };
        let new = combine_bodies(&block, Transform::default(), &[other], Combining::Cut);
        let new = new.unwrap().unwrap();
        assert_eq!(new.uvs().len(), new.corner_count());
        assert_eq!(misplaced(&new), 0);
        let walls = (0..new.face_count()).filter(|&face| {
            let corners = new.face(face).unwrap();
            side_of(&new, corners).is_none()
        });
        let walls: Vec<_> = walls.collect();
        assert_eq!(walls.len(), 12);
        for face in walls {
            let is_plain = new.uvs_of(face).iter().all(|uv| *uv == [0.5, 0.5]);
            assert_eq!(is_plain, has_picture);
        }
    }
}

/// Trying all faces again after each one would take minutes here.
#[test]
fn a_picture_goes_on_along_a_very_long_strip() {
    let count = 100_000;
    let points: Vec<_> = (0..=count)
        .flat_map(|at| [[at as f32, 0.0, 0.0], [at as f32, 1.0, 0.0]])
        .collect();
    let quad = |face: u32| [0, 2, 3, 1].map(|it| 2 * face + it);
    let corners: Vec<_> = (0..count).flat_map(quad).collect();
    let starts: Vec<_> = (0..=count).map(|face| 4 * face).collect();
    let faces = Faces {
        points: &points,
        starts: &starts,
        corners: &corners,
    };
    let mut laid = vec![None; count as usize];
    laid[0] = Some(
        [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]
            .map(glam::DVec2::from)
            .to_vec(),
    );
    let uvs = lay_rest(faces, laid, || unreachable!("all of them touch each other"));
    let end = count as f32;
    let last = [[end - 1.0, 0.0], [end, 0.0], [end, 1.0], [end - 1.0, 1.0]];
    for (uv, wanted) in uvs[uvs.len() - 4..].iter().zip(last) {
        assert!(
            (uv[0] - wanted[0]).abs() < 0.1 && (uv[1] - wanted[1]).abs() < 0.1,
            "{uv:?}"
        );
    }
}

#[test]
fn joining_gives_every_part_a_picture() {
    let mut document = Document::default();
    let plain =
        document.add_mesh_object("object.unnamed", cube(1.0).unwrap(), Transform::default());
    let shown = with_picture(&cube(1.0).unwrap());
    let place = Transform::at([3.0, 0.0, 0.0]);
    let other = document.add_mesh_object("object.unnamed", shown.clone(), place);
    let mut session = Session::new(document);
    let join = Command::JoinObjects {
        objects: vec![plain, other],
        into: plain,
    };
    run(&mut session, join);
    let document = session.document();
    let mesh = document.mesh(document.object(plain).unwrap().mesh).unwrap();
    assert_eq!(mesh.uvs().len(), 48);
    let with = (0..12).filter(|&face| mesh.uvs_of(face) == shown.uvs_of(face % 6));
    assert_eq!(with.count(), 6);
    assert!((0..12).all(|face| uv_area(mesh, face) > 0.1));
}
