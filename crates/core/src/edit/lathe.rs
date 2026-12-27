//! Bodies that are turned around the vertical axis, like a vase on a potter's wheel.

use std::f64::consts::TAU;

use glam::DVec2;

use super::draft::Draft;
use super::topology::Topology;
use crate::error::CoreError;
use crate::mesh::{FaceLook, MeshData};
use crate::shapes::MAX_SEGMENTS;

/// As many as the largest plane has.
const MAX_FACES: usize = (MAX_SEGMENTS * MAX_SEGMENTS) as usize;

/// Of every outline x is the distance from the axis, never below 0, and y the height. They run
/// counter-clockwise around what is filled and do not cross.
pub(crate) fn turned(outlines: &[Vec<DVec2>], segments: u32) -> Result<MeshData, CoreError> {
    let places: usize = outlines.iter().map(Vec::len).sum();
    if places * segments as usize > MAX_FACES {
        return Err(CoreError::TooManyFaces);
    }
    let nothing = MeshData::new(vec![], vec![0], vec![])?;
    let topology = Topology::of(&nothing);
    let mut draft = Draft::new(&topology);
    let turns = (0..segments).map(|step| TAU * f64::from(step) / f64::from(segments));
    let turns: Vec<_> = turns.map(DVec2::from_angle).collect();
    let next = |step: usize| (step + 1) % turns.len();
    for outline in outlines {
        // `None` on the axis, where nothing goes around.
        let mut row = |place: &DVec2| -> Option<Vec<u32>> {
            let point = |turn: &DVec2| (*turn * place.x).extend(place.y).as_vec3().into();
            let points = turns.iter().map(|turn| draft.add_point(point(turn)));
            (place.x > 0.0).then(|| points.collect())
        };
        let rows: Vec<_> = outline.iter().map(&mut row).collect();
        for (here, from) in rows.iter().enumerate() {
            let there = (here + 1) % rows.len();
            let is_level = outline[here].y == outline[there].y;
            // Each time a tip of its own: where the body only touches the axis, two of them meet.
            let mut tip = |at: usize| draft.add_point([0.0, 0.0, outline[at].y as f32]);
            match (from, &rows[there]) {
                (None, None) => {}
                (Some(low), Some(high)) => {
                    for step in 0..turns.len() {
                        let after = next(step);
                        draft.push(
                            &[low[step], low[after], high[after], high[step]],
                            FaceLook::CURVED,
                        );
                    }
                }
                (None, Some(row)) if is_level => {
                    draft.push(
                        &row.iter().rev().copied().collect::<Vec<_>>(),
                        FaceLook::FLAT,
                    );
                }
                (Some(row), None) if is_level => draft.push(row, FaceLook::FLAT),
                (None, Some(row)) => {
                    let tip = tip(here);
                    for step in 0..turns.len() {
                        draft.push(&[tip, row[next(step)], row[step]], FaceLook::CURVED);
                    }
                }
                (Some(row), None) => {
                    let tip = tip(there);
                    for step in 0..turns.len() {
                        draft.push(&[row[step], row[next(step)], tip], FaceLook::CURVED);
                    }
                }
            }
        }
    }
    Ok(draft.finish()?.mesh)
}
