//! From what the user edits (the source) to what is seen, picked, measured and exported (the
//! result). Everything that reads geometry for one of these purposes asks here; only editing
//! reads [`Document::mesh`]. Today both are the same. Effects will be calculated here,
//! in the order in which objects depend on each other, and kept by their inputs.

use std::sync::Arc;

use crate::document::{Document, MeshId, Object};
use crate::error::CoreError;
use crate::mesh::MeshData;

/// The geometry of an object after everything that is calculated from its source.
#[derive(Debug, Clone, Copy)]
pub struct Evaluated<'a> {
    /// Equal for equal geometry, so that linked copies are sent to the graphics card once.
    pub id: MeshId,
    pub mesh: &'a Arc<MeshData>,
}

impl Document {
    pub fn evaluated(&self, object: &Object) -> Result<Evaluated<'_>, CoreError> {
        self.evaluated_mesh(object.mesh)
    }

    /// `id` comes from [`Document::evaluated`].
    pub fn evaluated_mesh(&self, id: MeshId) -> Result<Evaluated<'_>, CoreError> {
        let mesh = self.mesh(id)?;
        Ok(Evaluated { id, mesh })
    }
}
