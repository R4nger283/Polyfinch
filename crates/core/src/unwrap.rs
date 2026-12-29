//! Lays the surface of a mesh out flat, so that a picture can be put on it ("UV unwrapping").
//!
//! 1. `islands` cuts the surface into pieces that can be laid flat without much stretching.
//! 2. `flatten` lays each of them on a plane; angles stay what they are as far as possible.
//! 3. They stay where they are, each around the middle of the picture, or `packing` puts all of them
//!    into one square ([`Layout`]).
//!
//! Every piece keeps its natural position: up in the scene is up in the picture. So wood grain runs
//! the same way everywhere, and writing is not upside down. An object that is turned counts as it
//! stands at that moment, to the nearest quarter: a wall that was drawn lying has its bricks lying
//! once it stands, and one that leans a little has them along its edges.

mod ahead;
mod flatten;
mod islands;
mod packing;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use glam::{DVec2, Mat3, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::document::{Document, MeshId, ObjectId};
use crate::edit::Topology;
use crate::error::CoreError;
use crate::mesh::MeshData;
use crate::transform::Transform;

use ahead::Surface;
pub use ahead::lay_out_ahead;
pub(crate) use ahead::{Layouts, Preparations};

/// Where the pieces of a surface go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Layout {
    /// Each with its middle in the middle of the picture, as large as it really is. For stone, wood,
    /// fabric and labels: every side shows the picture itself.
    Pieces,
    /// All beside each other in one square, none on another. For a picture that is painted for this
    /// very shape.
    Square,
}

/// Where the corners of a mesh are in the picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Unwrapped {
    /// One for each corner, from 0 to 1. To the right and upwards.
    pub places: Vec<[f32; 2]>,
    /// The piece that each face belongs to, counted from 0.
    pub islands: Vec<u32>,
    pub island_count: usize,
    /// How long the side of the picture is on the surface, in the unit of the mesh.
    pub side: f64,
}

/// Cuts and flattens a mesh by itself. `is_seam` says of an edge whether the surface must be cut
/// there in any case.
pub fn unwrap(mesh: &MeshData, is_seam: impl Fn(u32) -> bool) -> Unwrapped {
    let topology = Topology::of(mesh);
    let mut cut = islands::cut(&topology, is_seam);
    let flat = flatten::flatten(&topology, &mut cut);
    let outlines: Vec<_> = flat
        .iter()
        .map(|island| island.outline(&topology))
        .collect();
    let packed = packing::pack(&outlines);

    let mut places = vec![[0.0; 2]; mesh.corner_count()];
    let mut islands = vec![0; mesh.face_count()];
    for ((number, island), &corner_of_box) in (0..).zip(&flat).zip(&packed.places) {
        for &(corner, place) in &island.places {
            let place = (place + corner_of_box) / packed.side;
            places[corner as usize] = place.clamp(DVec2::ZERO, DVec2::ONE).as_vec2().to_array();
        }
        for &face in &island.faces {
            islands[face as usize] = number;
        }
    }
    Unwrapped {
        places,
        islands,
        island_count: flat.len(),
        side: packed.side,
    }
}

/// The same with [`Layout::Pieces`]: one place for each corner, in the unit of the mesh.
fn pieces(mesh: &MeshData) -> Vec<[f32; 2]> {
    let topology = Topology::of(mesh);
    let mut cut = islands::cut(&topology, |_| false);
    let mut places = vec![[0.0; 2]; mesh.corner_count()];
    for island in flatten::flatten(&topology, &mut cut) {
        for &(corner, place) in &island.places {
            places[corner as usize] = (place - island.size / 2.0).as_vec2().to_array();
        }
    }
    places
}

/// Everything about how a mesh is laid out that is not in the mesh.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Way {
    layout: Layout,
    /// How long the object is stretched along each of its axes. In a square only the proportions
    /// matter: there a larger object only shows the same picture larger.
    stretch: [f32; 3],
    /// The one of its axes that points upwards, forwards or backwards.
    up: [f32; 3],
}

impl Way {
    fn new(layout: Layout, transform: &Transform) -> Self {
        let scale = transform.scale;
        let [x, y, z] = scale;
        let most = x.max(y).max(z);
        let stretch = match layout {
            Layout::Pieces => scale,
            Layout::Square if x == y && y == z => [1.0; 3],
            Layout::Square => scale.map(|along| along / most),
        };
        let up = upmost_axis(Quat::from_array(transform.rotation)).to_array();
        Self {
            layout,
            stretch,
            up,
        }
    }

    /// Stretches a mesh as the object is, and puts it upright.
    fn standing(&self) -> Mat3 {
        let [x, y, z] = self.up;
        let turn = if y != 0.0 {
            Mat3::from_cols(Vec3::X, Vec3::Z * y, Vec3::NEG_Y * y)
        } else if x != 0.0 {
            Mat3::from_cols(Vec3::Z * x, Vec3::Y, Vec3::NEG_X * x)
        } else {
            Mat3::from_cols(Vec3::X, Vec3::Y * z, Vec3::Z * z)
        };
        turn * Mat3::from_diagonal(self.stretch.into())
    }
}

/// Which way of an object that is turned like this points upwards the most. Its own upper side, if
/// another one does as much.
fn upmost_axis(rotation: Quat) -> Vec3 {
    const NEARLY: f32 = 1e-3;
    let Vec3 { x, y, z } = rotation.inverse() * Vec3::Z;
    if z.abs() + NEARLY > x.abs().max(y.abs()) {
        Vec3::Z * z.signum()
    } else if y.abs() + NEARLY > x.abs() {
        Vec3::Y * y.signum()
    } else {
        Vec3::X * x.signum()
    }
}

/// What these objects are made of, each only once. Objects that share it have one picture: how much
/// it is stretched and what is up the first one says.
pub(crate) fn surfaces_of(
    document: &Document,
    ids: &BTreeSet<ObjectId>,
    layout: Layout,
) -> Result<BTreeMap<MeshId, Surface>, CoreError> {
    let mut surfaces = BTreeMap::new();
    for &id in ids {
        let object = document.object(id)?;
        let mesh = document.mesh(object.mesh)?;
        let surface = (Arc::clone(mesh), Way::new(layout, &object.transform));
        surfaces.entry(object.mesh).or_insert(surface);
    }
    Ok(surfaces)
}

/// Does it for what the objects are made of.
pub(crate) fn lay_out(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    layout: Layout,
) -> Result<(), CoreError> {
    for (id, (mesh, way)) in surfaces_of(document, ids, layout)? {
        let new = match document.layouts.find(&mesh, way) {
            Some(known) => known,
            None => Arc::new(laid_out(&mesh, way)?),
        };
        if new != mesh {
            document.replace_mesh(id, new);
        }
    }
    Ok(())
}

/// The mesh with places. A stretched object shows no stretched picture.
fn laid_out(mesh: &MeshData, way: Way) -> Result<MeshData, CoreError> {
    let places = |mesh: &MeshData| match way.layout {
        Layout::Pieces => pieces(mesh),
        Layout::Square => unwrap(mesh, |_| false).places,
    };
    let standing = way.standing();
    let places = if standing == Mat3::IDENTITY {
        places(mesh)
    } else {
        let stood = |&point: &[f32; 3]| (standing * Vec3::from(point)).to_array();
        let points = mesh.points().iter().map(stood).collect();
        places(&mesh.with_points(points)?)
    };
    Ok(mesh.clone().with_uvs(places)?)
}

#[cfg(test)]
mod tests;
