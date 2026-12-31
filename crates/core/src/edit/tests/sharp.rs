//! Edges with a look of their own: who gets one, and what the tools make of them.

use std::collections::BTreeMap;

use super::*;
use crate::examples::{PIXEL, saved_material};
use crate::image::ImageBytes;
use crate::material::{MaterialLook, Paint};
use crate::mesh::{EdgeMark, Look, MarkedEdge};

fn mark(sharp: bool) -> Command {
    Command::MarkSharp { sharp }
}

fn smooth(mesh: MeshData) -> MeshData {
    let marks = vec![true; mesh.face_count()];
    mesh.with_smooth(marks).unwrap()
}

/// Twelve sides around the Z axis, 0.5 wide and 1 high, all smooth.
fn column() -> MeshData {
    smooth(cylinder())
}

/// The places of the ends, so that it does not matter how the points are numbered.
type Line = [[i32; 3]; 2];

fn looks(mesh: &MeshData) -> BTreeMap<Line, Look> {
    let looks = mesh.edge_looks();
    looks.map(|(edge, look)| (line(mesh, edge), look)).collect()
}

fn line(mesh: &MeshData, edge: [u32; 2]) -> Line {
    let place = |point: u32| mesh.points()[point as usize];
    // To a tenth of a millimetre.
    let mut ends = edge.map(|point| place(point).map(|value| (value * 1e4).round() as i32));
    ends.sort_unstable();
    ends
}

/// Which edges have that look, by the height of their middle: below, between or on top.
fn by_height(mesh: &MeshData, look: Look) -> [usize; 3] {
    let mut counts = [0; 3];
    for (line, own) in looks(mesh) {
        if own == look {
            counts[((line[0][2] + line[1][2]) / 10_000) as usize] += 1;
        }
    }
    counts
}

fn edges_where(mesh: &MeshData, is_meant: impl Fn([f32; 3], [f32; 3]) -> bool) -> Vec<[u32; 2]> {
    let topology = Topology::of(mesh);
    let place = |point: u32| mesh.points()[point as usize];
    let edges = topology.edges().iter().copied();
    edges
        .filter(|&[a, b]| is_meant(place(a), place(b)))
        .collect()
}

fn is_top(a: [f32; 3], b: [f32; 3]) -> bool {
    a[2] > 0.999 && b[2] > 0.999
}

fn is_upright(a: [f32; 3], b: [f32; 3]) -> bool {
    (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5
}

/// A smooth column whose upper rim is marked as sharp.
fn with_rim() -> Session {
    let mut session = edit(column(), Transform::default());
    let rim = edges_where(mesh(&session), is_top);
    select(&mut session, Elements::Edges(rim));
    run(&mut session, mark(true));
    session
}

#[test]
fn edges_become_sharp_and_round_again() {
    let mut session = edit(column(), Transform::default());
    assert_eq!(fails(&mut session, mark(true)), CoreError::NeedsEdges);
    let side = edges_where(mesh(&session), is_upright)[0];
    select(&mut session, Elements::Edges(vec![side]));
    run(&mut session, mark(true));
    let marked: Vec<_> = mesh(&session).edge_looks().collect();
    assert_eq!(marked, [(side, Look::Sharp)]);
    assert_eq!(
        session.document().edit_info().unwrap().unwrap().sharp_edges,
        1
    );
    let buffers = session.document().edit_buffers().unwrap();
    assert_eq!(buffers.sharp_edges, side);
    assert_eq!(*selected(&session), Elements::Edges(vec![side]));
    assert_eq!(fails(&mut session, mark(true)), CoreError::NothingChanges);
    // It bends so little that nothing has to be said to make it round.
    run(&mut session, mark(false));
    assert_eq!(*mesh(&session), column());
    assert_eq!(fails(&mut session, mark(false)), CoreError::NothingChanges);
    session.undo().unwrap().unwrap();
    assert_eq!(mesh(&session).edge_looks().count(), 1);

    // The rim is sharp by itself.
    let rim = edges_where(mesh(&session), is_top);
    select(&mut session, Elements::Edges(rim));
    run(&mut session, mark(false));
    assert_eq!(by_height(mesh(&session), Look::Soft), [0, 0, 12]);
    run(&mut session, mark(true));
    assert_eq!(by_height(mesh(&session), Look::Sharp), [0, 1, 12]);
}

#[test]
fn flat_faces_and_wires_say_why_nothing_happens() {
    let mut session = edit_cube();
    select(&mut session, Elements::Edges(vec![[4, 5]]));
    assert_eq!(fails(&mut session, mark(false)), CoreError::NeedsSmooth);
    // Marked first, smooth later: that is a sensible order.
    run(&mut session, mark(true));
    run(&mut session, mark(false));
    assert_eq!(mesh(&session).edge_look(4, 5), Some(Look::Soft));

    let mut session = edit(with_loose_parts(), Transform::default());
    select(&mut session, Elements::Edges(vec![[4, 5]]));
    assert_eq!(fails(&mut session, mark(true)), CoreError::NothingChanges);
    select(&mut session, Elements::Edges(vec![[4, 5], [0, 1]]));
    run(&mut session, mark(true));
    let marked: Vec<_> = mesh(&session).edge_looks().collect();
    assert_eq!(marked, [([0, 1], Look::Sharp)]);
}

#[test]
fn selected_faces_become_a_surface_of_their_own() {
    let mut session = edit(smooth(plane_grid(3.0, 3).unwrap()), Transform::default());
    let whole = Elements::Faces((0..9).collect());
    select(&mut session, whole);
    // The outline is that of the sheet, where nothing goes on anyway.
    assert_eq!(fails(&mut session, mark(true)), CoreError::NothingChanges);
    select(&mut session, Elements::Faces(vec![3, 4]));
    run(&mut session, mark(true));
    let expected = 5;
    assert_eq!(mesh(&session).edge_looks().count(), expected);
    let topology = Topology::of(mesh(&session));
    let inner = topology.corners(3).find(|&corner| {
        let sides = topology.sides(topology.edge(corner));
        sides.iter().any(|&side| topology.face(side) == 4)
    });
    let [a, b] = topology.ends(topology.edge(inner.unwrap()));
    assert_eq!(mesh(&session).edge_look(a, b), None);
    run(&mut session, mark(false));
    assert!(mesh(&session).edge_marks().is_empty());
}

#[test]
fn an_angle_decides_for_the_whole_object() {
    let mut document = Document::default();
    let object = document.add_mesh_object("shape.cylinder", cylinder(), crooked());
    let mut session = Session::new(document);
    let by_angle = |degrees: f32| Command::SmoothByAngle {
        objects: vec![object],
        angle: degrees.to_radians(),
    };
    let shape = |session: &Session| MeshData::clone(session.document().mesh_of(object).unwrap());
    // The sides bend by exactly 30 degrees, the rims by 90.
    session.execute(by_angle(30.0)).unwrap();
    assert!((0..14).all(|face| shape(&session).is_smooth(face)));
    let mesh = shape(&session);
    assert_eq!(by_height(&mesh, Look::Sharp), [12, 0, 12]);
    assert!(by_height(&mesh, Look::Soft) == [0; 3]);
    session.adjust_last(by_angle(29.0)).unwrap();
    assert_eq!(by_height(&shape(&session), Look::Sharp), [12, 12, 12]);
    session.adjust_last(by_angle(90.0)).unwrap();
    let mesh = shape(&session);
    assert_eq!(by_height(&mesh, Look::Sharp), [0; 3]);
    assert_eq!(by_height(&mesh, Look::Soft), [12, 0, 12]);
    let normals = crate::RenderBuffers::from_mesh(&mesh).normals;
    let leans = |normal: &[f32]| normal[2].abs() > 0.1 && normal[2].abs() < 0.99;
    assert!(normals.chunks(3).all(leans), "round everywhere");
    for wrong in [-0.1, 181.0, f32::NAN] {
        assert_eq!(
            session.execute(by_angle(wrong)).unwrap_err(),
            CoreError::BendOutOfRange
        );
    }

    // Neither flat nor smooth, however often, takes away what is said about the edges.
    let look = |smooth| Command::SetObjectsSmooth {
        objects: vec![object],
        smooth,
    };
    session.execute(look(false)).unwrap();
    session.execute(look(true)).unwrap();
    assert_eq!(shape(&session), mesh);
    let steps = session.depth();
    session.execute(look(true)).unwrap();
    assert_eq!(shape(&session), mesh);
    assert_eq!(session.depth(), steps);
    // Half a turn is more than any edge can bend: nothing is sharp any more.
    session.execute(by_angle(30.0)).unwrap();
    session.execute(by_angle(180.0)).unwrap();
    assert_eq!(by_height(&shape(&session), Look::Sharp), [0; 3]);
}

#[test]
fn smooth_never_takes_a_mark_away() {
    let mut session = with_rim();
    let marked = mesh(&session).clone();
    let look = |smooth| Command::SetFacesSmooth { smooth };
    for selection in [Elements::none(FACES), Elements::Faces((0..14).collect())] {
        select(&mut session, selection);
        assert_eq!(fails(&mut session, look(true)), CoreError::NothingChanges);
        run(&mut session, look(false));
        run(&mut session, look(true));
        assert_eq!(*mesh(&session), marked);
    }
}

#[test]
fn sides_that_only_look_different_are_made_alike() {
    let right = |a: [f32; 3], b: [f32; 3]| is_upright(a, b) && a[0] > 0.1 && a[1] > 0.3;
    let symmetrize = |keep| Command::Symmetrize {
        axis: Axis::X,
        keep,
    };
    // Rounding errors make the sides of the column differ a little, so it has to be done once.
    let mut even = edit(column(), Transform::default());
    run(&mut even, symmetrize(AxisSide::Positive));
    let refused = fails(&mut even, symmetrize(AxisSide::Negative));
    assert_eq!(refused, CoreError::NothingChanges);

    let mut session = even.clone();
    let edge = edges_where(mesh(&session), right)[0];
    select(&mut session, Elements::Edges(vec![edge]));
    run(&mut session, mark(true));
    run(&mut session, symmetrize(AxisSide::Positive));
    assert_eq!(by_height(mesh(&session), Look::Sharp), [0, 2, 0]);
    let again = fails(&mut session, symmetrize(AxisSide::Positive));
    assert_eq!(again, CoreError::NothingChanges);
    session.undo().unwrap().unwrap();
    run(&mut session, symmetrize(AxisSide::Negative));
    assert!(mesh(&session).edge_marks().is_empty());

    // One flat face on the right.
    let mut session = even.clone();
    let face = mesh(&session).faces().position(|face| {
        let mut points = face
            .iter()
            .map(|&point| mesh(&session).points()[point as usize]);
        points.all(|point| point[0] > 0.1)
    });
    select(&mut session, Elements::Faces(vec![face.unwrap() as u32]));
    run(&mut session, Command::SetFacesSmooth { smooth: false });
    let flat = |session: &Session| {
        let mesh = mesh(session);
        (0..mesh.face_count())
            .filter(|&face| !mesh.is_smooth(face))
            .count()
    };
    assert_eq!(flat(&session), 1);
    run(&mut session, symmetrize(AxisSide::Positive));
    assert_eq!(flat(&session), 2);
    let again = fails(&mut session, symmetrize(AxisSide::Positive));
    assert_eq!(again, CoreError::NothingChanges);
}

#[test]
fn cut_edges_stay_sharp_in_all_parts() {
    let rim = |session: &Session| by_height(mesh(session), Look::Sharp);
    let mut session = with_rim();
    run(&mut session, Command::SubdivideElements { cuts: 2 });
    assert_eq!(rim(&session), [0, 0, 36]);

    let mut session = with_rim();
    let edge = edges_where(mesh(&session), is_top)[0];
    let (cuts, slide) = (1, 0.25);
    run(
        &mut session,
        Command::CutLoop {
            edge: Some(edge),
            cuts,
            slide,
        },
    );
    // The new lines go up one side, over the cap or not, and down another one.
    assert!(rim(&session)[2] > 12 && rim(&session)[..2] == [0, 0]);

    let mut session = with_rim();
    select(&mut session, Elements::none(EDGES));
    let bisect = |keep, close| Command::Bisect {
        place: [0.0; 3],
        direction: [1.0, 0.1, 0.0],
        keep,
        close,
    };
    run(&mut session, bisect(BisectKeep::Both, false));
    assert_eq!(rim(&session), [0, 0, 14]);
    // The mouth is a new edge. It bends by 90 degrees and needs no mark.
    run(&mut session, bisect(BisectKeep::Front, true));
    assert_eq!(rim(&session), [0, 0, 7]);

    let mut session = with_rim();
    let edges = [edges_where(mesh(&session), is_top)[0], {
        let last = edges_where(mesh(&session), is_top);
        last[last.len() / 2]
    }];
    let path = edges.map(|edge| KnifePlace::Edge { edge, share: 0.5 });
    run(
        &mut session,
        Command::Knife {
            path: path.to_vec(),
            eye: None,
            direction: [0.0, 0.0, -1.0],
        },
    );
    assert_eq!(rim(&session), [0, 0, 14]);
}

#[test]
fn copies_of_an_edge_look_like_it() {
    let count = |session: &Session| mesh(session).edge_looks().count();
    let cap = |session: &Session| {
        let mesh = mesh(session);
        let topology = Topology::of(mesh);
        let edge = edges_where(mesh, is_top)[0];
        let edge = topology.edge_between(edge[0], edge[1]).unwrap();
        let faces = topology.sides(edge).iter().map(|&side| topology.face(side));
        faces
            .max_by_key(|&face| topology.points(face).len())
            .unwrap()
    };
    // The rim stays where it was, and the one above is as sharp.
    let mut session = with_rim();
    let face = cap(&session);
    select(&mut session, Elements::Faces(vec![face]));
    run(&mut session, extrude(0.5));
    assert_eq!(count(&session), 24);
    run(&mut session, inset(0.1));
    assert_eq!(count(&session), 36);

    let mut session = with_rim();
    let face = cap(&session);
    select(&mut session, Elements::Faces(vec![face]));
    run(&mut session, Command::DeleteElements {});
    assert_eq!(count(&session), 12);
    let rim = edges_where(mesh(&session), is_top);
    select(&mut session, Elements::Edges(rim));
    run(&mut session, extrude(0.5));
    assert_eq!(count(&session), 24);

    let mut session = with_rim();
    run(&mut session, Command::SplitElements {});
    assert_eq!(count(&session), 24);

    let mut session = with_rim();
    let face = cap(&session);
    select(&mut session, Elements::Faces(vec![face]));
    let object = session.document().editing().unwrap().object;
    run(&mut session, Command::SeparateFaces {});
    assert_eq!(count(&session), 12);
    run(&mut session, Command::StopEditing {});
    let mut objects: Vec<_> = session.document().object_ids().collect();
    objects.retain(|&id| id != object);
    let part = session.document().mesh_of(objects[0]).unwrap();
    assert_eq!(part.edge_looks().count(), 12);
    let join = Command::JoinObjects {
        objects: vec![object, objects[0]],
        into: object,
    };
    run(&mut session, join);
    let joined = session.document().mesh_of(object).unwrap();
    assert_eq!(joined.edge_looks().count(), 24);
}

#[test]
fn edges_that_become_one_or_none() {
    // Three points in a row are taken out of a sharp line with four parts.
    let mut session = edit(smooth(plane_grid(4.0, 4).unwrap()), Transform::default());
    let middle = |a: [f32; 3], b: [f32; 3]| a[1].abs() < 1e-5 && b[1].abs() < 1e-5;
    let line = edges_where(mesh(&session), middle);
    assert_eq!(line.len(), 4);
    select(&mut session, Elements::Edges(line));
    run(&mut session, mark(true));
    run(&mut session, Command::StopEditing {});
    let object = session.document().object_ids().next().unwrap();
    run(
        &mut session,
        Command::StartEditing {
            object,
            kind: EDGES,
        },
    );
    let across = |a: [f32; 3], b: [f32; 3]| {
        is_upright([a[0], 0.0, 0.0], [b[0], 0.0, 0.0]) && a[0].abs() < 1.5
    };
    let across = edges_where(mesh(&session), across);
    select(&mut session, Elements::Edges(across));
    run(&mut session, Command::DissolveElements {});
    let after = mesh(&session);
    assert_eq!(after.edge_looks().count(), 1);
    let ([a, b], look) = after.edge_looks().next().unwrap();
    let length = (after.points()[a as usize][0] - after.points()[b as usize][0]).abs();
    assert_eq!((look, length), (Look::Sharp, 4.0));

    // An edge that becomes round is none any more, but its neighbours stay sharp.
    let mut session = edit(smooth(cube(1.0).unwrap()), Transform::default());
    select(&mut session, Elements::Edges(vec![[4, 5], [5, 6]]));
    run(&mut session, mark(true));
    select(&mut session, Elements::Edges(vec![[4, 5]]));
    let bevel = Command::BevelEdges {
        width: 0.1,
        segments: 3,
    };
    run(&mut session, bevel);
    let left = looks(mesh(&session));
    assert_eq!(left.len(), 1);
    let ([a, b], look) = left.into_iter().next().unwrap();
    assert_eq!(look, Look::Sharp);
    assert_eq!((b[1] - a[1]).abs(), 9000);

    // Two edges that come to lie on each other are sharp if one of them was.
    let mut session = with_rim();
    let upright = edges_where(mesh(&session), is_upright)[0];
    select(&mut session, Elements::Edges(vec![upright]));
    run(
        &mut session,
        Command::MergePoints {
            at: MergeAt::Center,
        },
    );
    assert_eq!(mesh(&session).edge_looks().count(), 12);
}

#[test]
fn both_sides_of_a_mirror_get_the_same_looks() {
    let mut session = edit(column(), Transform::default());
    run(&mut session, Command::SetMirror { on: true });
    let right = |a: [f32; 3], b: [f32; 3]| is_upright(a, b) && a[0] > 0.1 && a[1] > 0.3;
    let edge = edges_where(mesh(&session), right)[0];
    select(&mut session, Elements::Edges(vec![edge]));
    run(&mut session, mark(true));
    assert_eq!(mesh(&session).edge_looks().count(), 2);

    let mut session = edit(column(), Transform::default());
    let edge = edges_where(mesh(&session), right)[0];
    select(&mut session, Elements::Edges(vec![edge]));
    run(&mut session, mark(true));
    // Only a shape with two different sides can be made symmetric.
    let (offset, soft) = ([0.05, 0.0, 0.0], None);
    run(&mut session, Command::MoveElements { offset, soft });
    let (axis, keep) = (Axis::X, AxisSide::Positive);
    run(&mut session, Command::Symmetrize { axis, keep });
    assert_eq!(mesh(&session).edge_looks().count(), 2);
}

/// A cube with nine faces on every side, all smooth, on which each of the 108 edges is a seam and
/// marked, in turn as sharp and as round; and a wire away from it.
pub(super) fn marked_block() -> Session {
    let mut session = edit_cube();
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, Command::SubdivideElements { cuts: 2 });
    let wire = MeshData::new(vec![[3.0; 3], [4.0; 3]], vec![0], vec![]).unwrap();
    let wire = wire.with_loose_edges(vec![[0, 1]]).unwrap();
    let block = smooth(together(&[mesh(&session).clone(), wire]));
    let topology = Topology::of(&block);
    let edges = topology
        .edges()
        .iter()
        .zip([Look::Sharp, Look::Soft].into_iter().cycle());
    let marks = edges.map(|(&ends, look)| {
        let (look, is_seam) = (Some(look), true);
        (ends, EdgeMark { look, is_seam })
    });
    let block = block.clone().with_edge_marks(marks.collect()).unwrap();
    assert_eq!(block.edge_looks().count(), 108);
    edit(block, Transform::default())
}

pub(super) fn middle(mesh: &MeshData, points: &[u32]) -> [f32; 3] {
    let place = |point: &u32| mesh.points()[*point as usize];
    let sum = |axis: usize| points.iter().map(|point| place(point)[axis]).sum::<f32>();
    [0, 1, 2].map(|axis| sum(axis) / points.len() as f32)
}

fn is_near(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|axis| (a[axis] - b[axis]).abs() < 1e-4)
}

/// What to select, by its middle, and what to do with it.
pub(super) type Use = (ElementKind, fn([f32; 3]) -> bool, fn(&MeshData) -> Command);

pub(super) fn carry_out(session: &mut Session, (kind, is_meant, command): Use) {
    let mesh = mesh(session).clone();
    let is_there = |points: &[u32]| is_meant(middle(&mesh, points));
    let elements = match kind {
        FACES => {
            let faces = (0..).zip(mesh.faces());
            let faces = faces.filter(|(_, face)| is_there(face));
            Elements::Faces(faces.map(|(face, _)| face).collect())
        }
        EDGES => {
            let topology = Topology::of(&mesh);
            let edges = topology.edges().iter().copied();
            Elements::Edges(edges.filter(|edge| is_there(edge)).collect())
        }
        POINTS => {
            let points = 0..mesh.point_count() as u32;
            Elements::Points(points.filter(|&point| is_there(&[point])).collect())
        }
    };
    select(session, elements);
    run(session, command(&mesh));
}

/// Every tool that works on parts, first what it needs beforehand, and how many marks there have
/// to be when it is done with a [`marked_block`]: edges that stay keep their mark, the parts of a
/// cut edge and the copy of an edge have that of the old one, and new edges have none. A tool that
/// goes another way for faces than for edges needs a line for each. The number is that of the edges
/// with a look.
pub(super) fn uses() -> Vec<(Option<Use>, Use, usize)> {
    const CAP: [f32; 3] = [0.0, 0.0, 1.0];
    const BESIDE: [f32; 3] = [1.0 / 3.0, 0.0, 1.0];
    const BETWEEN: [f32; 3] = [1.0 / 6.0, 0.0, 1.0];
    let nothing: fn([f32; 3]) -> bool = |_| false;
    // The face in the middle of the top, its edges, and the face to the right of it.
    let cap: fn([f32; 3]) -> bool = |it| is_near(it, CAP);
    let rim: fn([f32; 3]) -> bool = |it| {
        let far = it[0].abs().max(it[1].abs());
        it[2] > 0.999 && (it[0] * it[1]).abs() < 1e-4 && (far - BETWEEN[0]).abs() < 1e-4
    };
    // Also the triangles into which it is cut.
    let in_cap: fn([f32; 3]) -> bool =
        |it| it[2] > 0.999 && it[0].abs().max(it[1].abs()) < 0.99 * BETWEEN[0];
    let pair: fn([f32; 3]) -> bool = |it| is_near(it, CAP) || is_near(it, BESIDE);
    let between: fn([f32; 3]) -> bool = |it| is_near(it, BETWEEN);
    let ends: fn([f32; 3]) -> bool = |it| is_near(it, CAP) || is_near(it, [0.0; 3]);
    let belt: fn([f32; 3]) -> bool = |it| (it[2] - 1.0 / 3.0).abs() < 1e-4;
    let corner: fn([f32; 3]) -> bool = |it| is_near(it, [0.5, 0.0, 1.0]);
    let knot: fn([f32; 3]) -> bool = |it| is_near(it, [BETWEEN[0], BETWEEN[0], 1.0]);

    let hole: Option<Use> = Some((FACES, cap, |_| Command::DeleteElements {}));
    let loose: Option<Use> = Some((FACES, cap, |_| Command::SplitElements {}));
    let turned: Option<Use> = Some((FACES, cap, |_| Command::FlipFaces {}));
    let triangles: fn(&MeshData) -> Command = |_| Command::Triangulate {
        way: TriangleWay::default(),
        height: 0.0,
    };
    // On the even grid some selections are as they should be already.
    let moved: [Use; 7] = [
        (FACES, cap, |_| Command::MoveElements {
            offset: [0.0, 0.0, 0.25],
            soft: None,
        }),
        (FACES, cap, |_| Command::RotateElements {
            axis: [0.0, 1.0, 0.0],
            angle: 0.25,
            pivot: CAP,
            soft: None,
        }),
        (FACES, cap, |_| Command::ResizeElements {
            factor: [0.5, 1.0, 1.0],
            pivot: CAP,
            soft: None,
        }),
        (FACES, cap, |_| Command::InflateElements {
            distance: 0.1,
            soft: None,
        }),
        (EDGES, corner, |_| Command::RelaxElements {
            strength: 0.5,
            repeats: 1,
            rim: false,
            soft: None,
        }),
        (FACES, pair, |_| Command::ElementsToSphere {
            share: 1.0,
            soft: None,
        }),
        (FACES, cap, |_| Command::ScatterElements {
            distance: 0.05,
            seed: 1,
            soft: None,
        }),
    ];
    let mut uses: Vec<(Option<Use>, Use, usize)> = vec![
        (None, (FACES, cap, |_| extrude(0.25)), 112),
        (hole, (EDGES, rim, |_| extrude(0.25)), 112),
        (
            None,
            (FACES, pair, |_| Command::ExtrudeElements {
                distance: 0.25,
                way: ExtrudeWay::Each,
                direction: None,
            }),
            116,
        ),
        (None, (FACES, cap, |_| inset(0.05)), 112),
        (
            None,
            (FACES, pair, |_| Command::InsetFaces {
                thickness: 0.05,
                depth: 0.0,
                each: true,
            }),
            116,
        ),
        (
            None,
            (EDGES, between, |_| Command::MergePoints {
                at: MergeAt::Center,
            }),
            107,
        ),
        (
            hole,
            (EDGES, rim, |_| Command::FillGap { grid: false }),
            108,
        ),
        (
            None,
            (FACES, ends, |_| Command::BridgeEdges { cuts: 1, twist: 0 }),
            108,
        ),
        (
            loose,
            (FACES, nothing, |_| Command::MergeNearPoints {
                distance: 0.0001,
            }),
            108,
        ),
        (None, (FACES, nothing, |_| Command::DeleteLoose {}), 108),
        (
            hole,
            (FACES, nothing, |_| Command::CloseHoles { most_edges: 0 }),
            108,
        ),
        (
            None,
            (FACES, pair, |_| Command::DissolveFlat { angle: 0.1 }),
            107,
        ),
        // The four edges of the face are cut in two.
        (
            None,
            (FACES, cap, |_| Command::SubdivideElements { cuts: 1 }),
            112,
        ),
        (None, (FACES, cap, triangles), 108),
        (
            Some((FACES, cap, triangles)),
            (FACES, in_cap, |_| Command::JoinTriangles {
                bend: 0.5,
                slant: 0.5,
            }),
            108,
        ),
        (None, (FACES, cap, |_| Command::SplitElements {}), 112),
        (None, (EDGES, rim, |_| Command::SplitElements {}), 112),
        // Once around the block, through twelve edges.
        (
            None,
            (EDGES, between, |_| Command::CutLoop {
                edge: None,
                cuts: 1,
                slide: 0.0,
            }),
            120,
        ),
        (
            None,
            (FACES, nothing, |_| Command::Bisect {
                place: [0.0, 0.0, 0.5],
                direction: [0.0, 0.0, 1.0],
                keep: BisectKeep::Both,
                close: false,
            }),
            120,
        ),
        // 48 on each side, and the twelve that the middle cuts in two.
        (
            None,
            (FACES, nothing, |_| Command::Symmetrize {
                axis: Axis::X,
                keep: AxisSide::Positive,
            }),
            120,
        ),
        (
            None,
            (FACES, nothing, |mesh| {
                let topology = Topology::of(mesh);
                let place = |at: [f32; 3]| {
                    let mut edges = topology.edges().iter().copied();
                    let edge = edges.find(|edge| is_near(middle(mesh, edge), at));
                    let (edge, share) = (edge.unwrap(), 0.5);
                    KnifePlace::Edge { edge, share }
                };
                Command::Knife {
                    path: vec![place(BETWEEN), place([-BETWEEN[0], 0.0, 1.0])],
                    eye: None,
                    direction: [0.0, 0.0, -1.0],
                }
            }),
            110,
        ),
        (
            None,
            (EDGES, belt, |_| Command::SlideEdges { amount: 0.25 }),
            108,
        ),
        (
            None,
            (EDGES, corner, |_| Command::BevelEdges {
                width: 0.05,
                segments: 2,
            }),
            107,
        ),
        (None, (FACES, cap, |_| Command::DeleteElements {}), 108),
        (None, (FACES, pair, |_| Command::DissolveElements {}), 107),
        (None, (FACES, cap, |_| Command::FlipFaces {}), 108),
        (turned, (FACES, cap, |_| Command::FixFacing {}), 108),
        (
            None,
            (FACES, cap, |_| Command::SetFacesSmooth { smooth: false }),
            108,
        ),
        (
            None,
            (FACES, cap, |_| Command::PaintFaces {
                paint: Paint::Look(MaterialLook::default()),
                faces: None,
            }),
            108,
        ),
        (
            None,
            (FACES, cap, |_| Command::TextureFaces {
                data: ImageBytes::from(PIXEL),
                map: None,
                faces: None,
            }),
            108,
        ),
        (
            None,
            (FACES, cap, |_| Command::PaintFacesSaved {
                clip: saved_material().unwrap(),
                name: String::new(),
                faces: None,
            }),
            108,
        ),
        (
            None,
            (EDGES, between, |_| Command::MarkSharp { sharp: false }),
            107,
        ),
        (
            None,
            (EDGES, between, |_| Command::SetSeam { is_seam: false }),
            108,
        ),
        (
            None,
            (FACES, cap, |_| Command::TransformPlaces {
                offset: [0.5, 0.0],
                angle: 0.25,
                factor: [1.0, 2.0],
            }),
            108,
        ),
        // The edge at the beginning, and its two copies.
        (
            None,
            (EDGES, between, |_| Command::SpinElements {
                angle: 1.0,
                steps: 2,
                axis: [0.0, 1.0, 0.0],
                pivot: Some([0.0; 3]),
                rise: 0.0,
            }),
            110,
        ),
        (
            None,
            (FACES, cap, |_| Command::RipElements {
                offset: [0.0, 0.0, 0.25],
            }),
            112,
        ),
        (
            None,
            (EDGES, rim, |_| Command::RipElements {
                offset: [0.0, 0.0, 0.25],
            }),
            112,
        ),
        (
            None,
            (FACES, cap, |_| Command::ShearElements {
                along: Axis::X,
                up: Axis::Y,
                angle: 0.25,
                pivot: [0.0; 3],
                soft: None,
            }),
            108,
        ),
        (
            None,
            (POINTS, knot, |_| Command::SlidePoints {
                direction: [1.0, 0.0, 0.0],
                amount: 0.5,
            }),
            108,
        ),
        // Without the edge between the two points.
        (
            None,
            (POINTS, knot, |mesh| {
                let mut points = (0..).zip(mesh.points());
                let next = [BETWEEN[0], -BETWEEN[0], 1.0];
                let (to, _) = points.find(|&(_, &point)| is_near(point, next)).unwrap();
                Command::WeldPoints { to }
            }),
            107,
        ),
        // The twelve edges of the cube, as far as their three parts were alike.
        (
            None,
            (FACES, |_| true, |_| Command::UnsubdivideFaces { cuts: 2 }),
            4,
        ),
        // In both objects together.
        (None, (FACES, cap, |_| Command::SeparateFaces {}), 112),
    ];
    uses.extend(moved.map(|tool| (None, tool, 108)));
    uses
}

#[test]
fn no_tool_forgets_the_marks() {
    let block = marked_block();
    let old = all_edges(mesh(&block)).unwrap();
    let mut tried = std::collections::BTreeSet::new();
    let mut wrong = vec![];
    for (before, tool, expected) in uses() {
        let mut session = block.clone();
        if let Some(before) = before {
            carry_out(&mut session, before);
        }
        carry_out(&mut session, tool);
        let name = session.history().undo.unwrap().name();
        tried.insert(name);
        let document = session.document();
        let meshes = document.meshes().map(|(id, _)| document.mesh(id).unwrap());
        let counts = meshes.map(|mesh| [mesh.edge_looks().count(), mesh.seams().count()]);
        let count = counts.fold([0, 0], |sum: [usize; 2], it| {
            [sum[0] + it[0], sum[1] + it[1]]
        });
        let seams = match name {
            "mesh.markSharp" => 108,
            "mesh.setSeam" => 107,
            // All of them were seams, whatever else.
            "mesh.unsubdivide" => 12,
            // One on each side of the strip, and its two segments at both ends.
            "mesh.bevel" => 107 + 2 + 2 * 2,
            _ => expected,
        };
        if count != [expected, seams] {
            wrong.push(format!(
                "{name}: {count:?} instead of {expected} and {seams}"
            ));
        }
        if matches!(name, "mesh.symmetrize" | "mesh.markSharp" | "mesh.setSeam") {
            continue;
        }
        let mesh = mesh(&session);
        for &[a, b] in Topology::of(mesh).edges() {
            let line = line(mesh, [a, b]);
            if old
                .get(&line)
                .is_some_and(|&mark| mark != mesh.edge_mark(a, b))
            {
                wrong.push(format!("{name}: {line:?} has another mark"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    let (_, ids, group) = crate::examples::scene().unwrap();
    let commands = crate::examples::commands(ids, group).unwrap();
    let names = commands.iter().map(Command::name);
    let missing = names.filter(|name| name.starts_with("mesh.") && !tried.contains(name));
    let missing: Vec<_> = missing.collect();
    assert!(missing.is_empty(), "no line in `uses` for {missing:?}");
}

/// Those that mark existing edges, or that put something else in their place.
fn is_about_marks(tool: &Command) -> bool {
    matches!(
        tool,
        Command::SetFacesSmooth { .. }
            | Command::MarkSharp { .. }
            | Command::SetSeam { .. }
            | Command::BevelEdges { .. }
            | Command::Symmetrize { .. }
            | Command::SetMirror { .. }
    )
}

/// Every edge by where it is, with what is said about it. `None` if two points lie on the same
/// place or an edge is there twice.
fn all_edges(mesh: &MeshData) -> Option<BTreeMap<Line, EdgeMark>> {
    let topology = Topology::of(mesh);
    let mut edges = BTreeMap::new();
    for &[a, b] in topology.edges() {
        let place = line(mesh, [a, b]);
        if place[0] == place[1] || edges.insert(place, mesh.edge_mark(a, b)).is_some() {
            return None;
        }
    }
    Some(edges)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(400), failure_persistence: None, ..Default::default() })]

    /// Whatever a tool does: an edge that is still there is marked as before, and no other edge
    /// between old points has got a mark, unless it is what is left of a line.
    #[test]
    fn edges_that_stay_keep_their_mark(
        shape in 0..6_usize,
        marks in prop::collection::vec((any::<prop::sample::Index>(), 0..5_u8), 1..12),
        steps in prop::collection::vec((any_elements(), any_tool()), 1..5),
    ) {
        let start = smooth(all_meshes().swap_remove(shape));
        let topology = Topology::of(&start);
        let marks = marks.iter().map(|(pick, mark)| -> MarkedEdge {
            let edge = topology.ends(pick.index(topology.edge_count()) as u32);
            let look = [None, Some(Look::Sharp), Some(Look::Soft)][usize::from(mark % 3)];
            let is_seam = look.is_none() || *mark > 2;
            (edge, EdgeMark { look, is_seam })
        });
        let start = start.clone().with_edge_marks(marks.collect()).unwrap();
        let mut session = edit(start, Transform::default());
        for ((kind, picks), tool) in steps {
            if let Some(elements) = choose(mesh(&session), kind, &picks) {
                select(&mut session, elements);
            }
            let before = mesh(&session).clone();
            let name = tool.name();
            let is_other = is_about_marks(&tool);
            if session.execute(tool).is_err() {
                continue;
            }
            check(session.document());
            let after = mesh(&session);
            if after.face_count() > 1000 {
                break;
            }
            let (Some(old), Some(new)) = (all_edges(&before), all_edges(after)) else {
                break;
            };
            if is_other {
                continue;
            }
            // Only points have moved. One edge may lie now where another one was. But a cut can put
            // a new point in the place of one that it takes away: then the numbers say nothing.
            if name != "mesh.bisect" && before.has_same_parts(after) {
                prop_assert_eq!(before.edge_marks(), after.edge_marks(), "{}", name);
                continue;
            }
            for (line, mark) in &new {
                if let Some(was) = old.get(line) {
                    let is_wire = |mesh: &MeshData| {
                        let mut wires = mesh.loose_edges().iter();
                        wires.any(|&edge| self::line(mesh, edge) == *line)
                    };
                    // A wire has no mark, and what becomes one loses it.
                    // One that came to lie on it may have had one; of two the sharp one counts.
                    let joins = name.starts_with("mesh.merge") || name == "mesh.weld";
                    let look = mark.look;
                    let is_joined = joins && (was.look.is_none() || look == Some(Look::Sharp));
                    // So it is when the point in the middle of a line beside it goes.
                    let beside = |other: &Line| {
                        other != line && other.iter().any(|end| line.contains(end))
                    };
                    let had = |is_same: &dyn Fn(&EdgeMark) -> bool| {
                        let mut others = old.iter().filter(|(other, _)| beside(other));
                        name == "mesh.dissolve" && others.any(|(_, had)| is_same(had))
                    };
                    let is_joined = is_joined
                        || (look.is_some() && had(&|other| other.look == look));
                    if is_wire(after) || is_wire(&before) {
                        continue;
                    }
                    if !is_joined {
                        prop_assert_eq!(was.look, look, "{} {:?}", name, line);
                    }
                    if !(mark.is_seam && (joins || had(&|other| other.is_seam))) {
                        prop_assert_eq!(was.is_seam, mark.is_seam, "{} {:?}", name, line);
                    }
                }
            }
            if name == "mesh.delete" || name == "mesh.triangulate" || name == "mesh.joinTriangles" {
                let is_known = |line: &Line| old.contains_key(line);
                prop_assert!(new.iter().all(|(line, it)| it.says_nothing() || is_known(line)));
            }
        }
    }
}
