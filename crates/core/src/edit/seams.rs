//! Edges at which the surface is cut open when it is laid out flat for a picture (`unwrap.rs`).

use std::collections::BTreeSet;

use super::sharp::edges_to_mark;
use super::{Outcome, Work};
use crate::error::CoreError;

/// Edges are marked as they are selected. Of selected faces it is the outline that becomes a seam,
/// so that they become a piece of their own; all their edges stop being one.
pub(crate) fn mark_seams(work: &Work, is_seam: bool) -> Result<Outcome, CoreError> {
    let (topology, marks) = (work.topology, &work.marks);
    let mut seams: BTreeSet<_> = topology.mesh.seams().collect();
    let mut has_changed = false;
    for edge in edges_to_mark(work, is_seam)? {
        let ends = topology.ends(edge);
        has_changed |= match is_seam {
            // The surface ends at all others anyway.
            true => topology.joined_sides(edge).is_some() && seams.insert(ends),
            false => seams.remove(&ends),
        };
    }
    if !has_changed {
        return Err(CoreError::NothingChanges);
    }
    let seams = seams.into_iter().collect();
    Ok(Outcome {
        mesh: topology.mesh.clone().with_seams(seams)?,
        elements: marks.elements(work.kind, topology),
    })
}
