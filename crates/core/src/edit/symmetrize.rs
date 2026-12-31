//! Makes both sides of an object the same: one of them goes away, and a mirror image of the other
//! one takes its place.

use std::collections::{HashMap, HashSet};

use glam::DVec3;
use serde::{Deserialize, Serialize};

use super::draft::Draft;
use super::slice::{Cut, Slicing};
use super::topology::{Sets, Topology};
use super::{Outcome, Work};
use crate::arrange::Axis;
use crate::error::CoreError;
use crate::mesh::{EdgeMark, FaceLook, MeshData};

/// What is nearer to the middle than this part of the object's size lies in it.
const PRECISION: f64 = 1e-5;
/// Up to here a line in the surface that was meant to be in the middle is put there. Not
/// everything that is so near: two parts with a narrow gap between them stay apart.
const SEAM: f64 = 1e-4;

/// One of the two sides of an object along one of its axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum AxisSide {
    /// Where the axis points, for X usually the right.
    #[default]
    Positive,
    Negative,
}

impl AxisSide {
    fn sign(self) -> f64 {
        match self {
            Self::Positive => 1.0,
            Self::Negative => -1.0,
        }
    }

    pub(crate) fn other(self) -> Self {
        match self {
            Self::Positive => Self::Negative,
            Self::Negative => Self::Positive,
        }
    }
}

/// The plane between the two sides, across one of the object's own axes.
#[derive(Clone, Copy)]
struct Middle {
    axis: usize,
    /// Where it crosses the axis.
    at: f32,
    /// The side that stays.
    keep: AxisSide,
}

impl Middle {
    fn cut(self, old: &MeshData) -> Cut {
        let bounds = old.bounds().unwrap_or_default();
        let sign = self.keep.sign();
        // How large it will be at most.
        let mut size = DVec3::from_array(bounds.size().map(f64::from));
        let end = match self.keep {
            AxisSide::Positive => bounds.max,
            AxisSide::Negative => bounds.min,
        };
        let height = (f64::from(end[self.axis]) - f64::from(self.at)) * sign;
        size[self.axis] = 2.0 * height.max(0.0);
        Cut {
            towards: DVec3::AXES[self.axis] * sign,
            offset: -f64::from(self.at) * sign,
            near: size.max_element() * PRECISION,
        }
    }

    fn image(self, mut place: [f32; 3]) -> [f32; 3] {
        let from = f64::from(place[self.axis]);
        place[self.axis] = (2.0 * f64::from(self.at) - from) as f32;
        place
    }
}

/// Keeps one side of the object, seen from its origin along one of its own axes.
pub(crate) fn symmetrize(work: &Work, axis: Axis, keep: AxisSide) -> Result<Outcome, CoreError> {
    let old = work.topology.mesh;
    let axis = axis as usize;
    let middle = Middle {
        axis,
        at: 0.0,
        keep,
    };
    let Some((mesh, new)) = with_image(work.topology, middle)? else {
        let cut = middle.cut(old);
        // Flat, and as it should be already, or nothing there.
        let is_flat = old.points().iter().all(|&it| cut.side(it) == 0);
        return Err(match is_flat && old.point_count() > 0 {
            true => CoreError::NothingChanges,
            false => CoreError::NothingLeft,
        });
    };
    if is_same_shape(old, &mesh) {
        return Err(CoreError::NothingChanges);
    }
    Ok(Outcome::with_faces(mesh, new, work.kind))
}

/// The same for the effect, across any place on the axis. An object that lies on one side only is
/// mirrored as a whole, whichever side is meant to stay: it never disappears. `None` if nothing
/// changes.
pub(crate) fn mirrored(
    old: &MeshData,
    axis: Axis,
    at: f32,
    keep: AxisSide,
) -> Result<Option<MeshData>, CoreError> {
    let topology = Topology::of(old);
    let axis = axis as usize;
    for keep in [keep, keep.other()] {
        if let Some((mesh, _)) = with_image(&topology, Middle { axis, at, keep })? {
            return Ok((!is_same_shape(old, &mesh)).then_some(mesh));
        }
    }
    Ok(None)
}

/// One side with its mirror image, and the numbers of the faces of the image. `None` if nothing
/// is there beside the middle.
fn with_image(
    topology: &Topology,
    middle: Middle,
) -> Result<Option<(MeshData, Vec<u32>)>, CoreError> {
    let cut = middle.cut(topology.mesh);
    let half = Slicing {
        cut,
        keep: 1,
        close: false,
        keeps_flat: true,
        faces: None,
    };
    let half = match prepared(topology, &cut, middle)? {
        Some(mesh) => half.run(&Topology::of(&mesh), &[])?.mesh,
        None => half.run(topology, &[])?.mesh,
    };
    let topology = Topology::of(&half);
    let count = half.point_count() as u32;
    let is_middle: Vec<_> = half.points().iter().map(|&it| cut.side(it) == 0).collect();
    if !is_middle.contains(&false) {
        return Ok(None);
    }

    let mut draft = Draft::with_edges(&topology);
    // The image of a point may lie in a face that reaches across the middle.
    draft.keep_paint();
    let mut together = Sets::new(half.point_count());
    for point in (0..count).filter(|&point| is_middle[point as usize]) {
        let mut place = draft.point(point);
        place[middle.axis] = middle.at;
        draft.move_point(point, place);
    }
    // What was a short way across the middle has no length any more.
    for &[a, b] in topology.edges() {
        if is_middle[a as usize] && is_middle[b as usize] && draft.point(a) == draft.point(b) {
            together.join(a, b);
        }
    }
    let own: Vec<_> = (0..count).map(|point| together.find(point)).collect();
    draft.merge_marks(&own);
    let mut image = own.clone();
    for point in (0..count).filter(|&point| !is_middle[point as usize]) {
        let place = middle.image(draft.point(point));
        image[point as usize] = draft.add_copy(point, place);
        if topology.edges_at(point).is_empty() {
            draft.keep_point(image[point as usize]);
        }
    }
    let turned = |points: &[u32], into: &[u32]| {
        let points = points.iter().map(|&point| into[point as usize]);
        points.collect::<Vec<_>>()
    };

    let is_inner = inner_faces(&topology, &is_middle);
    for (face, corners) in half.faces().enumerate() {
        if !is_inner[face] {
            draft.add_face(&turned(corners, &own), half.face_look(face));
        }
    }
    let first_new = draft.face_count();
    for (face, corners) in half.faces().enumerate() {
        if corners.iter().all(|&point| is_middle[point as usize]) {
            continue;
        }
        let mut corners = turned(corners, &image);
        corners[1..].reverse();
        draft.add_face(&corners, half.face_look(face));
    }
    let new = (first_new..draft.face_count()).collect();
    for edge in half.loose_edges() {
        let [a, b] = edge.map(|end| image[end as usize]);
        draft.add_edge(a, b);
    }
    Ok(Some((draft.finish()?.mesh, new)))
}

/// The object with its seam in the middle and without the walls there, so that the cut leaves
/// neither slivers nor loose faces. `None` if it is like that already.
fn prepared(topology: &Topology, cut: &Cut, middle: Middle) -> Result<Option<MeshData>, CoreError> {
    let points = topology.mesh.points().iter();
    let mut sides: Vec<_> = points.map(|&point| cut.side(point)).collect();
    let mut draft = Draft::with_edges(topology);
    let seam = seam(topology.mesh, cut, &sides);
    for &point in &seam {
        let mut place = draft.point(point);
        place[middle.axis] = middle.at;
        draft.move_point(point, place);
        sides[point as usize] = 0;
    }
    let is_wall = walls(topology, &sides);
    if seam.is_empty() && !is_wall.contains(&true) {
        return Ok(None);
    }
    for (face, is_wall) in (0..).zip(is_wall) {
        if !is_wall {
            draft.keep_face(face);
        }
    }
    Ok(Some(draft.finish()?.mesh))
}

/// Points a hair beside the middle that are all there is of a face or an edge on their side: what
/// they belong to is on the other one. `sides` are those of all points.
fn seam(mesh: &MeshData, cut: &Cut, sides: &[i8]) -> Vec<u32> {
    let wide = Cut {
        near: cut.near * SEAM / PRECISION,
        ..*cut
    };
    let far: Vec<_> = mesh.points().iter().map(|&it| wide.side(it)).collect();
    if far == sides {
        return vec![];
    }
    let (side, far) = (|it: u32| sides[it as usize], |it: u32| far[it as usize]);
    let mut seam = vec![];
    for (face, own) in mesh.faces().flat_map(|face| [(face, 1), (face, -1)]) {
        let Some(start) = face.iter().position(|&point| far(point) == -own) else {
            continue;
        };
        // Around from there, so that no stretch on the own side begins at the end.
        let around = [&face[start..], &face[..start]].concat();
        let stretches = around.split(|&point| side(point) != own);
        let hairs = stretches.filter(|it| it.iter().all(|&point| far(point) == 0));
        seam.extend(hairs.flatten());
    }
    for &[a, b] in mesh.loose_edges() {
        for [end, other] in [[a, b], [b, a]] {
            if side(end) != 0 && far(end) == 0 && far(other) == -side(end) {
                seam.push(end);
            }
        }
    }
    seam
}

/// Faces in the middle that nothing needs there once both sides are the same: they close a body
/// that then goes on, or they belong to the side that goes away. Neighbours share their fate.
fn walls(topology: &Topology, sides: &[i8]) -> Vec<bool> {
    let side = |point: &u32| sides[*point as usize];
    let faces = topology.mesh.faces();
    let is_flat: Vec<_> = faces.map(|it| it.iter().all(|it| side(it) == 0)).collect();
    if !is_flat.contains(&true) {
        return is_flat;
    }
    let count = topology.mesh.face_count();
    let mut patches = Sets::new(count);
    let mut borders = vec![];
    // Those at an edge where the surface ends or where a fin begins. Where two bodies touch, as
    // many faces run along the edge as come back.
    let mut open = vec![];
    for edge in 0..topology.edge_count() as u32 {
        let around = topology.sides(edge).iter().map(|&side| topology.face(side));
        let (flat, beside): (Vec<_>, Vec<_>) = around.partition(|&face| is_flat[face as usize]);
        let Some(&first) = flat.first() else {
            continue;
        };
        flat.iter().for_each(|&face| patches.join(first, face));
        borders.extend(beside.iter().map(|&face| (first, face)));
        let sides = topology.sides(edge);
        let along = sides
            .iter()
            .filter(|&&side| topology.point(side) == topology.ends(edge)[0]);
        if sides.len() != 2 && 2 * along.count() != sides.len() {
            open.push(first);
        }
    }
    let [mut is_open, mut stays, mut goes] = [(); 3].map(|()| vec![false; count]);
    for face in open {
        is_open[patches.find(face) as usize] = true;
    }
    for (face, beside) in borders {
        let patch = patches.find(face) as usize;
        let points = topology.points(beside);
        stays[patch] |= points.iter().any(|it| side(it) > 0);
        goes[patch] |= points.iter().any(|it| side(it) < 0);
    }
    let is_wall = |(face, &is_flat): (u32, &bool)| {
        let patch = patches.find(face) as usize;
        let is_closed = !is_open[patch] && (stays[patch] || goes[patch]);
        is_flat && (is_closed || goes[patch] && !stays[patch])
    };
    (0..).zip(&is_flat).map(is_wall).collect()
}

/// Faces in the middle that would be a wall inside the finished body: at each side of such a
/// patch it goes on beside the middle. A fin that ends there stays.
fn inner_faces(topology: &Topology, is_middle: &[bool]) -> Vec<bool> {
    let mesh = topology.mesh;
    let is_flat: Vec<_> = mesh
        .faces()
        .map(|corners| corners.iter().all(|&point| is_middle[point as usize]))
        .collect();
    let mut patches = Sets::new(mesh.face_count());
    let mut ends = vec![];
    for edge in 0..topology.edge_count() as u32 {
        let around = topology.sides(edge).iter().map(|&side| topology.face(side));
        let (flat, beside): (Vec<_>, Vec<_>) = around.partition(|&face| is_flat[face as usize]);
        match flat[..] {
            [] => {}
            [face] if beside.is_empty() => ends.push(face),
            [first, ..] => flat.iter().for_each(|&face| patches.join(first, face)),
        }
    }
    let mut is_inner = is_flat;
    let stay: HashSet<_> = ends.into_iter().map(|face| patches.find(face)).collect();
    for (is_inner, face) in is_inner.iter_mut().zip(0..) {
        *is_inner &= !stay.contains(&patches.find(face));
    }
    is_inner
}

#[derive(PartialEq, Eq, Hash)]
enum Part {
    Face(FaceLook),
    Wire,
    Mark(EdgeMark),
    Point,
}

/// Whether both have the same points, edges and faces, in whatever order, and look the same.
fn is_same_shape(a: &MeshData, b: &MeshData) -> bool {
    let is_as_large = a.point_count() == b.point_count()
        && a.face_count() == b.face_count()
        && a.loose_edges().len() == b.loose_edges().len()
        && a.edge_marks().len() == b.edge_marks().len();
    if !is_as_large {
        return false;
    }
    let parts = |mesh: &MeshData| {
        // 0 and -0 are the same place.
        let place = |point: u32| mesh.points()[point as usize].map(|it| (it + 0.0).to_bits());
        let mut parts: HashMap<(Part, Vec<[u32; 3]>), u32> = HashMap::new();
        let mut add = |part: Part, mut places: Vec<[u32; 3]>| {
            places.sort_unstable();
            *parts.entry((part, places)).or_default() += 1;
        };
        for (index, face) in mesh.faces().enumerate() {
            let look = mesh.face_look(index);
            let places = face.iter().map(|&point| place(point));
            add(Part::Face(look), places.collect());
        }
        for edge in mesh.loose_edges() {
            add(Part::Wire, edge.map(place).to_vec());
        }
        for &(edge, mark) in mesh.edge_marks() {
            add(Part::Mark(mark), edge.map(place).to_vec());
        }
        for point in 0..mesh.point_count() as u32 {
            add(Part::Point, vec![place(point)]);
        }
        parts
    };
    parts(a) == parts(b)
}
