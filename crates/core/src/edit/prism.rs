//! A body with straight walls out of flat outlines: letters, and drawings.

use glam::{DVec2, DVec3};

use super::draft::Draft;
use super::slice::close;
use super::topology::Topology;
use crate::error::CoreError;
use crate::mesh::{FaceLook, MeshData};

/// Closed lines that belong together, such as the outside of a letter and the hole in it. Counter-
/// clockwise around what is filled and clockwise around what is not. They do not cross.
pub(crate) type Outlines = Vec<Vec<DVec2>>;

/// Stands on the ground (z = 0). `parts` have nothing to do with each other. Walls look round
/// where they bend only a little; the two ends are flat.
pub(crate) fn prism(parts: &[Outlines], height: f64) -> Result<MeshData, CoreError> {
    let nothing = MeshData::new(vec![], vec![0], vec![])?;
    let topology = Topology::of(&nothing);
    let mut draft = Draft::new(&topology);
    for part in parts {
        let mut ends = [vec![], vec![]];
        for outline in part.iter().filter(|outline| outline.len() > 2) {
            let mut row = |z: f64| {
                let places = outline.iter().map(|at| at.extend(z).as_vec3().into());
                let points = places.map(|place| draft.add_point(place));
                points.collect::<Vec<_>>()
            };
            let (low, high) = (row(0.0), row(height));
            for at in 0..outline.len() {
                let next = (at + 1) % outline.len();
                draft.push(
                    &[low[at], low[next], high[next], high[at]],
                    FaceLook::CURVED,
                );
                ends[0].push(([low[at], low[next]], FaceLook::FLAT));
                ends[1].push(([high[next], high[at]], FaceLook::FLAT));
            }
        }
        let [low, high] = ends;
        close(&mut draft, low, DVec3::NEG_Z);
        close(&mut draft, high, DVec3::Z);
    }
    Ok(draft.finish()?.mesh)
}
