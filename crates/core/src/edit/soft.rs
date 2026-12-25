//! Soft selection: what lies near the selection comes along, less and less with the distance.

use serde::{Deserialize, Serialize};

use super::places::Places;
use super::topology::Topology;
use super::{Work, view::triangles_of};
use crate::document::Document;
use crate::error::CoreError;
use crate::shapes::{SIZE_RANGE, ShapeError};

/// Takes along what is near the selection, too.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Soft {
    /// How far away from the selection something still moves, in metres.
    pub radius: f32,
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Falloff>"))]
    pub falloff: Falloff,
    /// Only what hangs together with the selection within this distance: not the next finger of
    /// a hand.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
    pub connected: bool,
}

/// How the effect fades out with the distance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Falloff {
    /// Like a hill with a soft top and a soft foot.
    #[default]
    Smooth,
    /// Like half a ball.
    Round,
    /// Like a tent.
    Linear,
    /// Like a thorn.
    Sharp,
}

impl Falloff {
    /// From 0 at the rim to 1 at the selection.
    fn at(self, near: f64) -> f64 {
        match self {
            Self::Smooth => near * near * (3.0 - 2.0 * near),
            Self::Round => (near * (2.0 - near)).sqrt(),
            Self::Linear => near,
            Self::Sharp => near * near,
        }
    }
}

impl Soft {
    /// For every point how much of the change it takes part in: 1 if it is selected.
    pub(super) fn weights(self, work: &Work) -> Result<Vec<f64>, CoreError> {
        if !SIZE_RANGE.contains(&self.radius) {
            return Err(ShapeError::SizeOutOfRange {
                size: self.radius,
                min: *SIZE_RANGE.start(),
                max: *SIZE_RANGE.end(),
            }
            .into());
        }
        let radius = f64::from(self.radius);
        let marked = &work.marks.points;
        let count = marked.len() as u32;
        let selected = (0..count).filter(|&point| marked[point as usize]);
        let places = Places::new(selected.map(|point| work.place(point)).collect());
        let mut weights: Vec<_> = marked.iter().map(|&it| f64::from(u8::from(it))).collect();
        for point in 0..count {
            if marked[point as usize] {
                continue;
            }
            if let Some((away, _)) = places.nearest(work.place(point), radius) {
                weights[point as usize] = self.falloff.at(1.0 - away / radius);
            }
        }
        if self.connected {
            drop_separate(&mut weights, work);
        }
        Ok(weights)
    }
}

/// How far a soft selection reaches, for the picture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoftArea {
    /// For every point of the edited object how much of a change it takes part in: 0 to 1.
    pub weights: Vec<f32>,
    /// Three points each: all faces with a part in it that are not selected themselves.
    pub triangles: Vec<u32>,
}

impl Document {
    pub fn soft_area(&self, soft: Soft) -> Result<SoftArea, CoreError> {
        let edit = self.editing()?;
        let mesh = self.mesh(self.object(edit.object)?.mesh)?;
        let topology = Topology::of(mesh);
        let work = self.work(edit, &topology)?;
        let weights = soft.weights(&work)?;
        let takes_part = |&(face, points): &(u32, &[u32])| {
            !work.marks.faces[face as usize]
                && points.iter().any(|&point| weights[point as usize] > 0.0)
        };
        let faces = (0..).zip(mesh.faces()).filter(takes_part);
        Ok(SoftArea {
            triangles: triangles_of(mesh, faces.map(|(_, points)| points)),
            weights: weights.iter().map(|&weight| weight as f32).collect(),
        })
    }
}

/// Only what can be reached from the selection without leaving the reach. Another body may have
/// points at the very same places, so the full weight does not mean that a point is selected.
fn drop_separate(weights: &mut [f64], work: &Work) {
    let topology = work.topology;
    let mut is_reached = work.marks.points.clone();
    let mut open = work.marks.point_list();
    while let Some(point) = open.pop() {
        for end in topology
            .edges_at(point)
            .iter()
            .flat_map(|&edge| topology.ends(edge))
        {
            if !is_reached[end as usize] && weights[end as usize] > 0.0 {
                is_reached[end as usize] = true;
                open.push(end);
            }
        }
    }
    for (weight, is_reached) in weights.iter_mut().zip(is_reached) {
        if !is_reached {
            *weight = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_falloff_ends_at_nothing() {
        for falloff in [
            Falloff::Smooth,
            Falloff::Round,
            Falloff::Linear,
            Falloff::Sharp,
        ] {
            assert_eq!([falloff.at(0.0), falloff.at(1.0)], [0.0, 1.0]);
            let half = falloff.at(0.5);
            assert!(half > 0.2 && half < 0.9, "{falloff:?} {half}");
        }
    }
}
