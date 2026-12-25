//! Cuts with a plane, like a saw.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use super::mirror::flipped;
use super::slice::{Cut, Sliced, Slicing, nearness};
use super::space::exact;
use super::topology::Topology;
use super::{ElementKind, Outcome, Work};
use crate::error::CoreError;

/// What stays when a plane cuts an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum BisectKeep {
    /// Everything; there is only a new line of edges.
    #[default]
    Both,
    /// The side to which the direction of the plane points.
    Front,
    /// The other side.
    Back,
}

/// `place` and `direction` are in the world. With mirror editing the mirror image of the plane
/// cuts as well.
pub(crate) fn bisect(
    work: &Work,
    place: [f32; 3],
    direction: [f32; 3],
    keep: BisectKeep,
    close: bool,
) -> Result<Outcome, CoreError> {
    let (topology, mesh) = (work.topology, work.topology.mesh);
    let normal = exact(direction).try_normalize();
    let normal = normal.ok_or(CoreError::NoDirection)?;
    let place = exact(place);
    if !place.is_finite() {
        return Err(CoreError::ObjectOutOfRange);
    }
    let cut = Cut {
        towards: DVec3::from_array(DVec3::AXES.map(|axis| normal.dot(work.space.shift_out(axis)))),
        offset: normal.dot(work.space.to_world_exact(DVec3::ZERO) - place),
        near: nearness(mesh, work.space),
    };

    // Only with faces as such: a line that is selected all around a face, such as the one of the
    // last cut, does not mean that face. All of them are the whole object, loose edges included.
    let marked = &work.marks.faces[..];
    let is_some = marked.contains(&true) && marked.contains(&false);
    let faces = (work.kind == ElementKind::Faces && is_some).then_some(marked);
    let slicing = Slicing {
        cut,
        keep: match keep {
            BisectKeep::Both => 0,
            BisectKeep::Front => 1,
            BisectKeep::Back => -1,
        },
        close,
        keeps_flat: false,
        faces,
    };
    let mut sliced = slicing.run(topology, &[])?;
    let image = Cut {
        towards: flipped(cut.towards),
        ..cut
    };
    let is_other = !is_same_plane(&cut, &image);
    if work.mirror.is_some() && is_other {
        let first = sliced;
        if first.mesh.point_count() == 0 {
            return Err(CoreError::NothingLeft);
        }
        let topology = Topology::of(&first.mesh);
        let again = Slicing {
            cut: image,
            faces: faces.map(|_| &first.is_meant[..]),
            ..slicing
        };
        let second = again.run(&topology, &first.line)?;
        sliced = Sliced {
            changed: first.changed || second.changed,
            ..second
        };
    }
    if !sliced.changed {
        return Err(CoreError::NothingChanges);
    }
    // Lines cannot be shown as selected faces.
    let kind = match work.kind {
        ElementKind::Faces => ElementKind::Edges,
        kind => kind,
    };
    Ok(Outcome::with_line(sliced.mesh, sliced.line, kind))
}

/// Also if they face in opposite directions.
fn is_same_plane(a: &Cut, b: &Cut) -> bool {
    let same = |sign: f64| {
        let turned = (a.towards - b.towards * sign).length();
        turned <= a.towards.length() * 1e-6 && (a.offset - b.offset * sign).abs() <= a.near
    };
    same(1.0) || same(-1.0)
}
