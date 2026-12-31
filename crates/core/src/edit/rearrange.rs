//! Where faces are in their picture (`MeshData::uvs`), moved by hand.

use glam::DVec2;

use super::{Outcome, Work};
use crate::error::CoreError;

/// Nobody can see more or less of a picture than that.
const FACTORS: [f32; 2] = [1e-3, 1e3];
/// In metres, like the size of a picture. Also the farthest that a place may be from zero.
const FARTHEST: f32 = 1e6;
/// Ten times around is a mistake, but does no harm.
const MOST_TURN: f32 = 63.0;

/// The size that things have if nobody says another one.
pub(crate) fn as_large() -> [f32; 2] {
    [1.0; 2]
}

/// What becomes of the places, in this order, around their common middle.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rearrangement {
    pub factor: [f32; 2],
    pub angle: f32,
    pub offset: [f32; 2],
}

impl Rearrangement {
    fn checked(self) -> Result<Self, CoreError> {
        let within = |value: f32, [min, max]: [f32; 2]| match (min..=max).contains(&value) {
            true => Ok(()),
            false => Err(CoreError::ValueOutOfRange { min, max }),
        };
        for factor in self.factor {
            within(factor, FACTORS)?;
        }
        within(self.angle, [-MOST_TURN, MOST_TURN])?;
        for way in self.offset {
            within(way, [-FARTHEST, FARTHEST])?;
        }
        Ok(self)
    }
}

/// Corners of other faces stay where they are, also those at the same point.
pub(crate) fn rearrange_places(
    work: &Work,
    rearrangement: Rearrangement,
) -> Result<Outcome, CoreError> {
    let Rearrangement {
        factor,
        angle,
        offset,
    } = rearrangement.checked()?;
    let topology = work.topology;
    let mesh = topology.mesh;
    let faces = work.marks.face_list();
    if faces.is_empty() {
        return Err(CoreError::NeedsFaces);
    }
    let exact = |uv: [f32; 2]| DVec2::from(uv.map(f64::from));
    let mut low = DVec2::INFINITY;
    let mut high = DVec2::NEG_INFINITY;
    for &face in &faces {
        for &uv in mesh.uvs_of(face as usize) {
            (low, high) = (low.min(exact(uv)), high.max(exact(uv)));
        }
    }
    let middle = low.midpoint(high);
    let turn = DVec2::from_angle(f64::from(angle));
    let (factor, offset) = (exact(factor), exact(offset));
    let mut uvs = mesh.uvs().to_vec();
    for &face in &faces {
        let corners = topology.corners(face);
        let around = uvs.get_mut(corners.start as usize..corners.end as usize);
        for uv in around.into_iter().flatten() {
            let place = middle + turn.rotate((exact(*uv) - middle) * factor) + offset;
            if place.abs().max_element() > f64::from(FARTHEST) {
                let [min, max] = [-FARTHEST, FARTHEST];
                return Err(CoreError::ValueOutOfRange { min, max });
            }
            *uv = place.as_vec2().to_array();
        }
    }
    let mesh = mesh.clone();
    Ok(Outcome {
        // What stays where it was nobody has put there.
        mesh: match uvs == mesh.uvs() {
            true => mesh,
            false => {
                let laid = mesh.laid();
                mesh.with_uvs_laid(uvs, laid)?.laid_by_hand()
            }
        },
        elements: work.marks.elements(work.kind, topology),
    })
}
