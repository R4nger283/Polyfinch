//! Edges that stay sharp on a smooth surface, and edges that look round although they bend a lot.
//! Edges of which nothing is said go by their angle (`render.rs`).

use std::collections::BTreeMap;

use super::topology::Topology;
use super::{ElementKind, Outcome, Work};
use crate::error::CoreError;
use crate::mesh::{Look, MeshData};
use crate::render::{face_normals, looks_sharp};

/// Rounding errors must not decide: the twelve sides of a cylinder all bend by exactly 30 degrees.
/// In radians.
const ALIKE: f64 = 1e-3;

/// The selected edges that have faces. Of selected faces only the outline, if a mark is put on.
pub(super) fn edges_to_mark(work: &Work, puts_on: bool) -> Result<Vec<u32>, CoreError> {
    let (topology, marks) = (work.topology, &work.marks);
    let is_outline = |edge: u32| {
        let mut faces = topology.sides(edge).iter().map(|&side| topology.face(side));
        !faces.all(|face| marks.has_face(face))
    };
    let mut edges = marks.edge_list();
    if edges.is_empty() {
        return Err(CoreError::NeedsEdges);
    }
    edges.retain(|&edge| !topology.sides(edge).is_empty());
    if puts_on && work.kind == ElementKind::Faces {
        edges.retain(|&edge| is_outline(edge));
    }
    Ok(edges)
}

/// Edges are marked as they are selected. Of selected faces it is the outline that becomes sharp,
/// so that they form a surface of their own; all their edges stop being it.
pub(crate) fn mark_sharp(work: &Work, sharp: bool) -> Result<Outcome, CoreError> {
    let (topology, marks) = (work.topology, &work.marks);
    let mesh = topology.mesh;
    let edges = edges_to_mark(work, sharp)?;
    let normals = face_normals(mesh);
    let old: BTreeMap<_, _> = mesh.edge_looks().collect();
    let mut looks = old.clone();
    let mut is_seen = sharp;
    for edge in edges {
        let ends = topology.ends(edge);
        let sides = topology.joined_sides(edge);
        let faces = sides.map(|sides| sides.map(|side| topology.face(side) as usize));
        let bends = faces.is_some_and(|[a, b]| looks_sharp(normals[a], normals[b]));
        is_seen |= faces.is_some_and(|faces| faces.iter().all(|&face| mesh.is_smooth(face)));
        is_seen |= old.contains_key(&ends);
        match (sharp, bends) {
            (true, _) => looks.insert(ends, Look::Sharp),
            // Only to say that it is not sharp would leave it as it is.
            (false, true) => looks.insert(ends, Look::Soft),
            (false, false) => looks.remove(&ends),
        };
    }
    if looks == old {
        return Err(CoreError::NothingChanges);
    }
    // Between flat faces every edge is seen, whatever is said about it.
    if !is_seen {
        return Err(CoreError::NeedsSmooth);
    }
    let mesh = mesh.clone().with_edge_looks(looks.into_iter().collect())?;
    Ok(Outcome {
        mesh,
        elements: marks.elements(work.kind, topology),
    })
}

/// Everything is smooth, and exactly the edges are sharp at which the surface bends by more than
/// `angle`, in radians.
pub(crate) fn smooth_by_angle(mesh: &MeshData, angle: f32) -> Result<MeshData, CoreError> {
    if !(0.0..=std::f32::consts::PI).contains(&angle) {
        return Err(CoreError::BendOutOfRange);
    }
    let most = (f64::from(angle) + ALIKE).min(std::f64::consts::PI).cos();
    let topology = Topology::of(mesh);
    let normals = face_normals(mesh);
    let look = |edge: u32| {
        let sides = topology.joined_sides(edge)?;
        let [a, b] = sides.map(|side| normals[topology.face(side) as usize]);
        let straight: f64 = (0..3).map(|i| f64::from(a[i]) * f64::from(b[i])).sum();
        match (straight < most, looks_sharp(a, b)) {
            (true, _) => Some((topology.ends(edge), Look::Sharp)),
            (false, true) => Some((topology.ends(edge), Look::Soft)),
            (false, false) => None,
        }
    };
    let looks = (0..topology.edge_count() as u32).filter_map(look);
    let smooth = vec![true; mesh.face_count()];
    let mesh = mesh.clone().with_smooth(smooth)?;
    Ok(mesh.with_edge_looks(looks.collect())?)
}

/// Shows all faces as smooth or as flat. Edges keep their looks for the time when the faces are
/// smooth again.
pub(crate) fn set_smooth_all(mesh: &MeshData, smooth: bool) -> Result<MeshData, CoreError> {
    let marks = vec![smooth; mesh.face_count()];
    Ok(mesh.clone().with_smooth(marks)?)
}
