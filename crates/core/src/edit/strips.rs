//! Divides a mesh into slices of the same height, so that it can be bent.

use glam::DVec3;

use super::slice::{Cut, Slicing};
use super::topology::Topology;
use crate::error::CoreError;
use crate::mesh::MeshData;

// Neither number is a round one: rows that divide a shape evenly would lie exactly at the limit,
// and the last digit of a coordinate would decide.

/// A row of points that is nearer to a cut than this part of a slice takes its place: next to it
/// there would only be slivers.
const NEAR: f64 = 0.0987;
/// A mesh whose faces are all lower than this many slices is fine enough as it is.
const LOW: f64 = 1.513;

/// Where the lowest slice begins, and how high all of them are.
fn slices(mesh: &MeshData, axis: usize, count: u32) -> (f64, f64) {
    let bounds = mesh.bounds().unwrap_or_default();
    let [min, max] = [bounds.min, bounds.max].map(|corner| f64::from(corner[axis]));
    (min, (max - min) / f64::from(count))
}

/// Whether faces or loose edges are too high to be bent as they are.
pub(crate) fn is_rough(mesh: &MeshData, axis: usize, count: u32) -> bool {
    let (_, height) = slices(mesh, axis, count);
    let is_high = |points: &[u32]| {
        let heights = points.iter().map(|&it| mesh.points()[it as usize][axis]);
        let (low, high) = heights.fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), it| {
            (low.min(it), high.max(it))
        });
        f64::from(high) - f64::from(low) > height * LOW
    };
    let mut edges = mesh.loose_edges().iter();
    count > 1 && (mesh.faces().any(is_high) || edges.any(|edge| is_high(edge)))
}

/// `None` if it is fine enough already. `axis`: the direction in which the slices follow one
/// another.
pub(crate) fn cut_into_strips(
    mesh: &MeshData,
    axis: usize,
    count: u32,
) -> Result<Option<MeshData>, CoreError> {
    if !is_rough(mesh, axis, count) {
        return Ok(None);
    }
    let (min, height) = slices(mesh, axis, count);
    let mut new: Option<MeshData> = None;
    for step in 1..count {
        let slicing = Slicing {
            cut: Cut {
                towards: DVec3::AXES[axis],
                offset: -(min + height * f64::from(step)),
                near: height * NEAR,
            },
            keep: 0,
            close: false,
            keeps_flat: true,
            faces: None,
        };
        let topology = Topology::of(new.as_ref().unwrap_or(mesh));
        new = Some(slicing.run(&topology, &[])?.mesh);
    }
    Ok(new)
}
