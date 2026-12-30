//! Repairs of whole objects that have to be solid bodies, for example to be printed.

use std::collections::BTreeSet;
use std::sync::Arc;

use glam::DVec3;
use serde::{Deserialize, Serialize};

use super::body::Body;
use super::cleanup::{close_holes, stitch};
use super::combine::joined;
use super::draft::Draft;
use super::facing::with_turned;
use super::inside::faces_inside;
use super::space::exact;
use super::topology::Topology;
use super::{ElementKind, Elements, Outcome, Work, check_range};
use crate::document::{Document, MeshId, ObjectId};
use crate::error::CoreError;
use crate::mesh::MeshData;

/// What is to be put right about a whole object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Repair {
    /// Closes the surface: rims that almost touch grow together, walls inside of the object
    /// disappear, and every opening that is left gets a face. An open bowl gets a lid.
    CloseHoles,
    /// Turns faces that look inwards; hollows stay hollow.
    FixFacing,
    /// Makes one body out of parts that stand in each other, without the walls inside. They must
    /// be closed.
    JoinPieces,
}

/// Linked copies change along.
pub(crate) fn repair(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    repair: Repair,
) -> Result<(), CoreError> {
    let mut is_done = false;
    for &id in ids {
        let mesh_id = document.object(id)?.mesh;
        let Some(new) = repaired(document.mesh(mesh_id)?, repair)? else {
            continue;
        };
        replace_whole(document, mesh_id, Arc::new(new))?;
        is_done = true;
    }
    match is_done {
        true => Ok(()),
        false => Err(CoreError::NothingChanges),
    }
}

/// A tool for whole objects has made something else of a mesh, also while one of them is edited.
pub(super) fn replace_whole(
    document: &mut Document,
    mesh_id: MeshId,
    new: Arc<MeshData>,
) -> Result<(), CoreError> {
    check_range(&new)?;
    document.replace_mesh(mesh_id, new);
    // The numbers of what is selected mean something else now.
    let edited = document.edit().map(|edit| edit.object);
    let is_new = |id: ObjectId| document.object(id).is_ok_and(|it| it.mesh == mesh_id);
    if let Some(edited) = edited.filter(|id| is_new(*id)) {
        document.forget_elements(edited);
    }
    Ok(())
}

/// Rims that are nearer to each other than this part of the size of the object were meant to be
/// one.
const NEAR: f64 = 1e-4;

/// `None` if there is nothing to be done.
fn repaired(mesh: &MeshData, repair: Repair) -> Result<Option<MeshData>, CoreError> {
    let new = match repair {
        Repair::CloseHoles => closed(mesh)?,
        Repair::FixFacing => facing_outwards(mesh)?,
        Repair::JoinPieces => joined(mesh),
    };
    Ok(new.filter(|new| new != mesh))
}

fn closed(mesh: &MeshData) -> Result<Option<MeshData>, CoreError> {
    // A wall that a room without its last wall ended with is inside only after that has its lid.
    let steps = [
        stitched,
        without_inner_faces,
        facing_outwards,
        with_lids,
        without_inner_faces,
        facing_outwards,
    ];
    let mut new = None;
    for step in steps {
        new = step(new.as_ref().unwrap_or(mesh))?.or(new);
    }
    Ok(new)
}

/// Runs a tool on a whole mesh of which nothing is selected.
fn on_all<T>(mesh: &MeshData, tool: impl FnOnce(&Work) -> T) -> T {
    let topology = Topology::of(mesh);
    let nothing = Elements::none(ElementKind::Faces);
    tool(&Work::on_all(&topology, [1.0; 3], &nothing))
}

/// Only the points of rims grow together: other parts may be near each other on purpose.
fn stitched(mesh: &MeshData) -> Result<Option<MeshData>, CoreError> {
    let size = mesh.bounds().unwrap_or_default().size();
    let distance = DVec3::from(size.map(f64::from)).length() * NEAR;
    let outcome = on_all(mesh, |work| {
        let topology = work.topology;
        let is_rim = |edge: &u32| topology.sides(*edge).len() == 1;
        let rims = (0..topology.edge_count() as u32).filter(is_rim);
        let mut points: Vec<_> = rims.flat_map(|edge| topology.ends(edge)).collect();
        points.sort_unstable();
        points.dedup();
        stitch(work, &points, distance)
    });
    Ok(outcome.transpose()?.map(|outcome| outcome.mesh))
}

fn without_inner_faces(mesh: &MeshData) -> Result<Option<MeshData>, CoreError> {
    on_all(mesh, |work| {
        let inside = faces_inside(work);
        if inside.is_empty() {
            return Ok(None);
        }
        let mut draft = Draft::with_edges(work.topology);
        for face in 0..mesh.face_count() as u32 {
            if inside.binary_search(&face).is_err() {
                draft.keep_face(face);
            }
        }
        Ok(Some(draft.finish()?.mesh))
    })
}

/// Also right where points are only in the same place and not joined.
fn facing_outwards(mesh: &MeshData) -> Result<Option<MeshData>, CoreError> {
    let body = Body::of(mesh, exact);
    let Some(wrong) = body.wrong_triangles() else {
        return Ok(None);
    };
    // How many triangles of each face are wrong, less those that are right.
    let mut votes = vec![0_i32; mesh.face_count()];
    for (&face, &is_wrong) in body.faces.iter().zip(&wrong) {
        votes[face as usize] += if is_wrong { 1 } else { -1 };
    }
    let turned: Vec<_> = votes.iter().map(|votes| *votes > 0).collect();
    let outcome = on_all(mesh, |work| with_turned(work, &turned))?;
    Ok(Some(outcome.mesh))
}

fn with_lids(mesh: &MeshData) -> Result<Option<MeshData>, CoreError> {
    match on_all(mesh, |work| close_holes(work, 0)) {
        Ok(Outcome { mesh, .. }) => Ok(Some(mesh)),
        Err(CoreError::NoHoles) => Ok(None),
        Err(error) => Err(error),
    }
}
