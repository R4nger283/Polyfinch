//! Edges at which the surface is cut open when it is laid out: who becomes one, and what follows.

use std::sync::Arc;

use super::*;
use crate::edit::AxisSide;
use crate::file::version_for;
use crate::modifiers::{Beside, Made, Modifier, Stack, WallSide};
use crate::unwrap::{Laid, Layout, unwrap};

fn seam(is_seam: bool) -> Command {
    Command::SetSeam { is_seam }
}

fn seams(mesh: &MeshData) -> Vec<[u32; 2]> {
    mesh.seams().collect()
}

fn is_upright(mesh: &MeshData, [a, b]: [u32; 2]) -> bool {
    let place = |point: u32| mesh.points()[point as usize];
    place(a)[2] != place(b)[2]
}

/// One of the edges that go up.
fn upright(mesh: &MeshData) -> [u32; 2] {
    let topology = Topology::of(mesh);
    let mut edges = topology.edges().iter().copied();
    edges.find(|&edge| is_upright(mesh, edge)).unwrap()
}

#[test]
fn edges_become_seams_and_stop_being_them() {
    let mut session = edit_cube();
    assert_eq!(fails(&mut session, seam(true)), CoreError::NeedsEdges);
    let edge = upright(mesh(&session));
    select(&mut session, Elements::Edges(vec![edge]));
    assert_eq!(fails(&mut session, seam(false)), CoreError::NothingChanges);
    run(&mut session, seam(true));
    assert_eq!(seams(mesh(&session)), [edge]);
    assert_eq!(selected(&session), &Elements::Edges(vec![edge]));
    assert_eq!(fails(&mut session, seam(true)), CoreError::NothingChanges);
    // Sharp or not is another question.
    run(&mut session, seam(false));
    assert_eq!(seams(mesh(&session)), [[0; 2]; 0]);
    // The outline of faces, and all of their edges when it goes.
    select(&mut session, Elements::Faces(vec![0, 1]));
    run(&mut session, seam(true));
    let count = seams(mesh(&session)).len();
    assert!(count == 6 || count == 8, "{count}");
    select(&mut session, Elements::Faces((0..6).collect()));
    run(&mut session, seam(false));
    assert_eq!(seams(mesh(&session)).len(), 0);
}

#[test]
fn where_the_surface_ends_there_is_no_seam() {
    let sheet = plane_grid(1.0, 2).unwrap();
    let topology = Topology::of(&sheet);
    let edges = 0..topology.edge_count() as u32;
    let (open, inner): (Vec<_>, Vec<_>) = edges.partition(|&edge| topology.is_open(edge));
    let ends =
        |edges: Vec<u32>| Elements::Edges(edges.iter().map(|&it| topology.ends(it)).collect());
    let count = inner.len();
    let mut session = edit(sheet.clone(), Transform::default());
    select(&mut session, ends(open.clone()));
    assert_eq!(fails(&mut session, seam(true)), CoreError::NothingChanges);
    select(&mut session, ends([open, inner].concat()));
    run(&mut session, seam(true));
    assert_eq!(seams(mesh(&session)).len(), count);
}

#[test]
fn a_new_seam_lays_the_surface_out_again() {
    for layout in [None, Some(Layout::Pieces), Some(Layout::Square)] {
        let mut session = edit(cylinder(), Transform::default());
        let object = session.document().edit().unwrap().object;
        if let Some(layout) = layout {
            let objects = vec![object];
            run(&mut session, Command::UnwrapObjects { objects, layout });
        }
        let laid = layout.map(|layout| Laid {
            layout,
            by_hand: false,
        });
        assert_eq!(mesh(&session).laid(), laid);
        let before = mesh(&session).clone();
        let edges = Topology::of(&before).edges().to_vec();
        let mut edges: Vec<_> = edges
            .into_iter()
            .filter(|&it| is_upright(&before, it))
            .collect();
        edges.truncate(2);
        select(&mut session, Elements::Edges(edges));
        run(&mut session, seam(true));
        let after = mesh(&session).clone();
        assert_eq!(after.laid(), laid);
        // Two lids, and the wall in two strips instead of one.
        assert_eq!(unwrap(&after).island_count, 4);
        assert_eq!(after.uvs() != before.uvs(), layout.is_some());
        if layout == Some(Layout::Square) {
            assert_eq!(after.uvs(), unwrap(&after).places);
        }
        session.undo().unwrap();
        assert_eq!(*mesh(&session), before);
    }
}

fn moved(offset: [f32; 2]) -> Command {
    Command::TransformPlaces {
        offset,
        angle: 0.0,
        factor: [1.0; 2],
    }
}

/// However far the pieces go, the surface knows how it was laid out, also in a file.
#[test]
fn pieces_that_somebody_has_put_somewhere_stay_there() {
    for layout in [Layout::Pieces, Layout::Square] {
        for moves in [vec![2], (0..4).collect(), (0..6).collect::<Vec<u32>>()] {
            for offset in [[3.0, 2.0], [-0.4, -0.4], [0.7, 0.0]] {
                let mut session = edit_cube();
                let object = session.document().edit().unwrap().object;
                let objects = vec![object];
                run(&mut session, Command::UnwrapObjects { objects, layout });
                select(&mut session, Elements::Faces(moves.clone()));
                run(&mut session, moved(offset));
                let laid = Some(Laid {
                    layout,
                    by_hand: true,
                });
                let before = mesh(&session).clone();
                assert_eq!(before.laid(), laid, "{moves:?} {offset:?}");
                let flat = session.document().flat_view().unwrap();
                assert_eq!(flat.info.layout, Some(layout));
                let document = session.document();
                let file = document.to_file(None).unwrap();
                assert_eq!(crate::Document::from_file(&file).unwrap(), *document);

                // A seam is only marked, and cuts when the surface is laid out the next time.
                let edges = Topology::of(&before).edges()[..2].to_vec();
                select(&mut session, Elements::Edges(edges));
                run(&mut session, seam(true));
                assert_eq!(mesh(&session).uvs(), before.uvs());
                assert_eq!(mesh(&session).laid(), laid);
                let objects = vec![object];
                run(&mut session, Command::UnwrapObjects { objects, layout });
                let anew = mesh(&session).laid().unwrap();
                assert_eq!((anew.layout, anew.by_hand), (layout, false));
                assert_ne!(mesh(&session).uvs(), before.uvs());
            }
        }
    }
}

#[test]
fn one_object_out_of_several_remembers_what_somebody_has_done_to_any_of_them() {
    let laid = |by_hand| Laid {
        layout: Layout::Square,
        by_hand,
    };
    let cube = |by_hand: Option<bool>| {
        let mesh = Shape::Cube { size: 1.0 }.mesh().unwrap();
        let places = unwrap(&mesh).places;
        match by_hand {
            Some(by_hand) => mesh.with_uvs_laid(places, Some(laid(by_hand))).unwrap(),
            None => mesh,
        }
    };
    for (first, second, wanted) in [
        (Some(false), Some(true), true),
        (Some(true), Some(false), true),
        (Some(true), None, true),
        (None, Some(true), true),
        (Some(false), Some(false), false),
        (None, Some(false), false),
    ] {
        for how in [None, Some(Combining::Join), Some(Combining::Cut)] {
            let mut document = Document::default();
            let place = Transform {
                position: [0.5, 0.3, 0.2],
                ..Transform::default()
            };
            let into = document.add_mesh_object("a", cube(first), Transform::default());
            let objects = vec![into, document.add_mesh_object("b", cube(second), place)];
            let mut session = Session::new(document);
            let command = match how {
                None => Command::JoinObjects { objects, into },
                Some(how) => Command::CombineObjects { objects, into, how },
            };
            run(&mut session, command);
            let mesh = session.document().mesh_of(into).unwrap();
            assert_eq!(mesh.laid(), Some(laid(wanted)), "{first:?} {second:?}");
        }
    }
}

#[test]
fn only_places_that_hide_how_they_were_laid_out_need_a_new_version() {
    let version = |layout: Layout, offset: Option<[f32; 2]>| {
        let mut session = edit_cube();
        let objects = vec![session.document().edit().unwrap().object];
        run(&mut session, Command::UnwrapObjects { objects, layout });
        if let Some(offset) = offset {
            select(&mut session, Elements::Faces((0..6).collect()));
            run(&mut session, moved(offset));
        }
        version_for(session.document())
    };
    assert_eq!(version(Layout::Pieces, None), 4);
    assert_eq!(version(Layout::Square, None), 6);
    // An older program shows them right, and thinks that they come from elsewhere.
    assert_eq!(version(Layout::Square, Some([0.1, 0.0])), 4);
    assert_eq!(version(Layout::Pieces, Some([0.1, 0.0])), 6);
    assert_eq!(version(Layout::Pieces, Some([9.0, 9.0])), 6);
}

/// The two faces beside a seam are never on one piece because of a strip between them.
#[test]
fn a_round_seam_still_keeps_its_sides_apart() {
    let mut session = edit_cube();
    let edges = Topology::of(mesh(&session)).edges().to_vec();
    select(&mut session, Elements::Edges(edges));
    run(&mut session, seam(true));
    assert_eq!(unwrap(mesh(&session)).island_count, 6);
    let edge = upright(mesh(&session));
    select(&mut session, Elements::Edges(vec![edge]));
    for segments in [1, 2, 3] {
        let mut session = session.clone();
        let width = 0.1;
        run(&mut session, Command::BevelEdges { width, segments });
        // On both sides of the strip, and at its ends, where the seams around the lids go on.
        let count = 11 + 2 + 2 * segments as usize;
        assert_eq!(seams(mesh(&session)).len(), count, "{segments}");
        assert_eq!(unwrap(mesh(&session)).island_count, 7, "{segments}");
    }
}

#[test]
fn effects_keep_the_seams() {
    let sheet = plane_grid(1.0, 8).unwrap();
    let topology = Topology::of(&sheet);
    let is_middle = |point: u32| sheet.points()[point as usize][0].abs() < 1e-6;
    let line = topology.edges().iter().copied();
    let line = line.filter(|edge| edge.iter().all(|&it| is_middle(it)));
    let sheet = sheet.clone().with_seams(line.collect()).unwrap();
    let count = sheet.seams().count();
    assert!(count > 0);
    let effects = [
        (
            Modifier::Repeat {
                count: 3,
                beside: Beside::default(),
                gap: [1.0, 0.0, 0.0],
                join: true,
            },
            3 * count,
        ),
        (
            Modifier::Thicken {
                thickness: 0.1,
                side: WallSide::Inside,
            },
            2 * count,
        ),
        (Modifier::SmoothSurface { level: 1 }, 2 * count),
        (
            Modifier::Mirror {
                axis: Axis::X,
                keep: AxisSide::default(),
                offset: 5.0,
            },
            2 * count,
        ),
    ];
    for (effect, expected) in effects {
        let stack = Stack::new(vec![effect], [1.0; 3]);
        let shape = Made::of(&Arc::new(sheet.clone()), &stack);
        assert_eq!(shape.mesh.seams().count(), expected, "{effect:?}");
    }
    // It still goes from side to side.
    let fewer = Modifier::Simplify { share: 0.1 };
    let shape = Made::of(&Arc::new(sheet), &Stack::new(vec![fewer], [1.0; 3]));
    assert!(shape.mesh.seams().next().is_some());
    assert_eq!(unwrap(&shape.mesh).island_count, 2);
}
