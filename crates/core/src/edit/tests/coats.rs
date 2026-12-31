//! What becomes of paint when the mesh below it is changed.

use super::sharp::{carry_out, marked_block, uses};
use super::slots::side_of;
use super::*;
use crate::coat::{BARE, Coat, light_of, mixed};
use crate::edit::AxisSide;
use crate::edit::combine::{Combining, Other, combine as combine_bodies};
use crate::file::version_for;
use crate::mesh::Look;
use crate::modifiers::{Beside, Made, Modifier, Stack, WallSide};
use std::sync::Arc;

const RED: Coat = [255, 0, 0, 255];

/// Light grows evenly from one side of the cube to the other, in each direction another colour.
/// So wherever a face is cut, it can be said what has to be seen there.
fn shade(place: [f32; 3]) -> [f64; 3] {
    let [x, y, z] = place.map(f64::from);
    [x + 0.5, y + 0.5, z]
}

fn coat(place: [f32; 3]) -> Coat {
    // The light between two colours is what `mixed` knows how to write down.
    let [red, green, blue] = shade(place).map(|light| light.clamp(0.0, 1.0));
    let part = |color: Coat, share: f64| mixed([(color, share), ([0, 0, 0, 255], 1.0 - share)]);
    let [r, ..] = part([255, 0, 0, 255], red);
    let [_, g, ..] = part([0, 255, 0, 255], green);
    let [_, _, b, _] = part([0, 0, 255, 255], blue);
    [r, g, b, 255]
}

fn with_paint(mesh: &MeshData) -> MeshData {
    let coats = mesh.points().iter().map(|&place| coat(place));
    mesh.clone().with_coats(coats.collect()).unwrap()
}

fn block() -> Session {
    edit(with_paint(mesh(&marked_block())), Transform::default())
}

/// Points on the surface of the cube that have another colour than what was seen there.
fn faded(mesh: &MeshData) -> usize {
    let mut on_cube = vec![false; mesh.point_count()];
    for face in mesh.faces().filter(|face| side_of(mesh, face).is_some()) {
        for &point in face {
            on_cube[point as usize] = true;
        }
    }
    let is_wrong = |point: usize| {
        let [now, wanted] = [mesh.coat(point), coat(mesh.points()[point])];
        let light = |coat: Coat, part: usize| light_of(f64::from(coat[part]) / 255.0);
        // Every cut rounds once more.
        now[3] != 255 || (0..3).any(|part| (light(now, part) - light(wanted, part)).abs() > 0.02)
    };
    let points = on_cube.iter().enumerate();
    let wrong = points.filter(|&(point, &is_there)| is_there && is_wrong(point));
    wrong.count()
}

#[test]
fn tools_leave_the_paint_where_it_is() {
    let block = block();
    assert_eq!(faded(mesh(&block)), 0);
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
            let coats = mesh.coats();
            if coats.len() != mesh.point_count() || coats.contains(&BARE) {
                wrong.push(format!("{name}: bare points"));
                continue;
            }
            // Points that only go elsewhere take their paint along.
            if mesh.point_count() == old.point_count() && mesh.faces().eq(old.faces()) {
                if coats != old.coats() {
                    wrong.push(format!("{name}: the paint has not stayed on the points"));
                }
                continue;
            }
            // One half looks like the other one.
            if name == "mesh.symmetrize" {
                continue;
            }
            let count = faded(mesh);
            if count > 0 {
                wrong.push(format!("{name}: {count} points"));
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn effects_keep_the_paint() {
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
        assert_eq!(mesh.coats().len(), mesh.point_count(), "{effect:?}");
        assert!(!mesh.coats().contains(&BARE), "{effect:?}");
        // The points themselves move here, and take their paint along.
        if !matches!(effect, Modifier::SmoothSurface { .. }) {
            assert_eq!(faded(mesh), 0, "{effect:?}");
        }
    }
}

#[test]
fn what_is_cut_out_leaves_its_own_paint() {
    let block = with_paint(&cube(1.0).unwrap());
    let rod = Shape::Cylinder {
        radius: 0.2,
        height: 3.0,
        segments: 12,
    };
    for is_painted in [true, false] {
        let mut rod = rod.mesh().unwrap();
        if is_painted {
            let coats = vec![RED; rod.point_count()];
            rod = rod.with_coats(coats).unwrap();
        }
        let other = Other {
            mesh: Arc::new(rod),
            transform: Transform::at([0.1, 0.0, -1.0]),
            slots: vec![],
        };
        let new = combine_bodies(&block, Transform::default(), &[other], Combining::Cut);
        let new = new.unwrap().unwrap();
        assert_eq!(new.coats().len(), new.point_count());
        // The rim belongs to both, and then the first one says what is seen.
        assert_eq!(faded(&new), 0);
    }
}

#[test]
fn joining_leaves_the_others_bare() {
    let mut document = Document::default();
    let plain =
        document.add_mesh_object("object.unnamed", cube(1.0).unwrap(), Transform::default());
    let shown = with_paint(&cube(1.0).unwrap());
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
    let (first, second) = mesh.coats().split_at(8);
    assert_eq!((first, second), (&[BARE; 8][..], shown.coats()));
}

/// New points in a chain, far from everything that was painted.
#[test]
fn walls_take_on_what_is_beside_them() {
    let mut session = block();
    select(&mut session, Elements::Faces(vec![0]));
    run(&mut session, extrude(0.5));
    let mesh = mesh(&session);
    assert_eq!(faded(mesh), 0);
    assert!(!mesh.coats().contains(&BARE));
}

#[test]
fn only_files_with_paint_or_seams_need_their_versions() {
    let bare = |mesh: &MeshData| {
        let mesh = mesh.clone().with_seams(vec![]).unwrap();
        mesh.with_coats(vec![]).unwrap()
    };
    let with_seams = mesh(&marked_block()).clone();
    let with_paint = with_paint(&bare(&with_seams));
    let version = |mesh: &MeshData| {
        let session = edit(mesh.clone(), Transform::default());
        let document = session.document();
        let file = document.to_file(None).unwrap();
        assert_eq!(crate::Document::from_file(&file).unwrap(), *document);
        version_for(document)
    };
    assert!(version(&bare(&with_seams)) < 5);
    assert_eq!([with_seams, with_paint].map(|it| version(&it)), [6, 5]);
}
