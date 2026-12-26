//! Bodies out of a line that was drawn on a flat sheet: with straight walls, or turned like a vase
//! on a potter's wheel. The line is forgotten afterwards; they are shapes like any other.

use std::collections::HashMap;

use clipper2_rust::{
    ClipType, EndType, FillRule, JoinType, Path64, Paths64, Point64, boolean_op_64,
    inflate_paths_64,
};
use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::edit::{Spot, Stencil, check_range, turned};
use crate::error::CoreError;
use crate::mesh::MeshData;
use crate::shapes::{MAX_ROUND_SEGMENTS, SIZE_RANGE, check_segments, check_size};
use crate::transform::Transform;

/// How the object is called, as a key of the texts of the window.
pub(crate) const NAME: &str = "shape.drawn";

/// Of one outline. What somebody draws by hand has a few hundred.
const MAX_CORNERS: usize = 10_000;

/// Places are whole numbers while the area is cut out, so many along its longer side. 32-bit
/// numbers can tell all of them apart afterwards.
const STEPS: f64 = (1 << 22) as f64;

/// In steps.
const THINNEST_WALL: f64 = 128.0;

/// The inside of a corner of a hollow body is at most so many walls away from it.
const SHARPEST: f64 = 2.0;

/// A closed line on a flat sheet, and what becomes of the area that it goes around.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Outline {
    /// 3 to 10 000 places on the sheet, in metres, in the order in which the line goes through
    /// them. The last one is joined to the first. Where the line crosses itself, all areas that
    /// it goes around are filled.
    pub corners: Vec<[f32; 2]>,
    pub body: OutlineBody,
}

/// What becomes of a drawn area.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum OutlineBody {
    /// The sheet lies on the ground, and straight walls stand on the line.
    Thick {
        /// In metres.
        height: f32,
    },
    /// The area is turned once around a vertical axis, like a vase on a potter's wheel. Draw one
    /// half of what it looks like from the side: the first number of each corner is its distance
    /// from the axis, the second one its height. Begin and end on the axis, at distance 0, for a
    /// body without a hole in its middle. What lies beyond the axis is drawn to it.
    Turned {
        /// Flat pieces around the axis, 3 to 512.
        segments: u32,
        /// Makes it hollow, with a wall of so many metres. If the line ends level at the axis, as
        /// the upper edge of a cup does, the body stays open there. Left out it is solid.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        wall: Option<f32>,
    },
}

impl Outline {
    /// The body, and where it stands if the sheet has its origin at `position` and is turned by
    /// `degrees`. Its own origin is the middle of its base.
    pub(crate) fn build(
        &self,
        position: [f32; 3],
        degrees: [f32; 3],
    ) -> Result<(MeshData, Transform), CoreError> {
        let sheet = Transform::at(position).with_degrees(degrees)?;
        let (mesh, origin) = match self.body {
            OutlineBody::Thick { height } => self.thick(height)?,
            OutlineBody::Turned { segments, wall } => self.turned(segments, wall)?,
        };
        check_range(&mesh)?;
        let transform = Transform {
            position: sheet.apply(origin.as_vec3().into()),
            ..sheet
        };
        Ok((mesh, transform.checked()?))
    }

    /// With the place on the sheet that is its origin.
    fn thick(&self, height: f32) -> Result<(MeshData, DVec3), CoreError> {
        check_size(height)?;
        let corners = self.corners()?;
        let low = corners.iter().copied().reduce(DVec2::min);
        let grid = Grid::over(&corners, low.unwrap_or_default());
        let area = grid.area(&corners)?;
        let mut places = area.rings().into_iter().flatten().map(|it| grid.place(it));
        let first = places.next().unwrap_or_default();
        let ends = |[low, high]: [DVec2; 2], at: DVec2| [low.min(at), high.max(at)];
        let [low, high] = places.fold([first; 2], ends);
        let middle = low.midpoint(high);
        let mesh = area.body(|spot| grid.place(spot) - middle, height.into())?;
        Ok((mesh, middle.extend(0.0)))
    }

    fn turned(&self, segments: u32, wall: Option<f32>) -> Result<(MeshData, DVec3), CoreError> {
        check_segments(segments, 3..=MAX_ROUND_SEGMENTS)?;
        wall.map_or(Ok(()), check_size)?;
        let mut corners = self.corners()?;
        for corner in &mut corners {
            corner.x = corner.x.max(0.0);
        }
        let lowest = corners.iter().map(|it| it.y).reduce(f64::min);
        let grid = Grid::over(&corners, DVec2::new(0.0, lowest.unwrap_or_default()));
        let mut area = grid.area(&corners)?;
        if let Some(wall) = wall {
            // A thinner one would be taken for something left over, a thicker one is all there is.
            let wall = (f64::from(wall) / grid.step).clamp(THINNEST_WALL, STEPS);
            let shell = hollowed(&area.rings(), wall);
            area = Stencil::new(&shell)?.ok_or(CoreError::OutlineEmpty)?;
        }
        let rings = area.rings().into_iter();
        let mut rings: Vec<Vec<DVec2>> = rings
            .map(|ring| ring.into_iter().map(|it| grid.place(it)).collect())
            .collect();
        let base = rings.iter().flatten().map(|it| it.y).reduce(f64::min);
        let base = base.unwrap_or_default();
        for place in rings.iter_mut().flatten() {
            place.y -= base;
        }
        Ok((turned(&rings, segments)?, DVec3::Z * base))
    }

    fn corners(&self) -> Result<Vec<DVec2>, CoreError> {
        if !(3..=MAX_CORNERS).contains(&self.corners.len()) {
            return Err(CoreError::OutlineEmpty);
        }
        // Also refuses what is no number.
        let is_near = |value: &f32| value.abs() <= *SIZE_RANGE.end();
        if !self.corners.iter().flatten().all(is_near) {
            return Err(CoreError::ObjectOutOfRange);
        }
        let place = |it: &[f32; 2]| DVec2::from(it.map(f64::from));
        Ok(self.corners.iter().map(place).collect())
    }
}

/// The sheet in whole numbers.
struct Grid {
    low: DVec2,
    /// In metres.
    step: f64,
    /// Where the corners were before they became whole numbers.
    corners: HashMap<Spot, DVec2>,
}

impl Grid {
    fn over(corners: &[DVec2], low: DVec2) -> Self {
        let longer = corners.iter().map(|&it| (it - low).max_element());
        let longer = longer.fold(f64::from(*SIZE_RANGE.start()), f64::max);
        let mut grid = Self {
            low,
            step: longer / STEPS,
            corners: HashMap::new(),
        };
        for &corner in corners {
            let spot = grid.spot(corner);
            // What is hardly beside the left edge lies on it: that may be the axis.
            let x = if spot[0] == 0 { low.x } else { corner.x };
            grid.corners.entry(spot).or_insert(DVec2::new(x, corner.y));
        }
        grid
    }

    fn spot(&self, at: DVec2) -> Spot {
        let steps = (at - self.low) / self.step;
        [steps.x.round() as i64, steps.y.round() as i64]
    }

    fn place(&self, spot: Spot) -> DVec2 {
        let steps = DVec2::new(spot[0] as f64, spot[1] as f64);
        let place = self.corners.get(&spot).copied();
        place.unwrap_or_else(|| self.low + steps * self.step)
    }

    fn area(&self, corners: &[DVec2]) -> Result<Stencil, CoreError> {
        let line = corners.iter().map(|&it| self.spot(it)).collect();
        Stencil::new(&[line])?.ok_or(CoreError::OutlineEmpty)
    }
}

/// Leaves a wall of so many steps along the outline of what is turned around x = 0.
fn hollowed(rings: &[Vec<Spot>], wall: f64) -> Vec<Vec<Spot>> {
    let path = |ring: &Vec<Spot>| ring.iter().map(|&[x, y]| Point64::new(x, y)).collect();
    let half: Paths64 = rings.iter().map(path).collect();
    // With both halves there is no wall at the axis.
    let mut whole = half.clone();
    for path in &half {
        let mirrored = path.iter().rev().map(|at| Point64::new(-at.x, at.y));
        whole.push(mirrored.collect());
    }
    // It goes on above the opening, so that there is no wall either.
    if let Some([x, low]) = rim(rings) {
        let high = low + (2.0 * wall).ceil() as i64;
        let corners = [[-x, low], [x, low], [x, high], [-x, high]];
        whole.push(path(&corners.to_vec()));
    }
    let nothing = Paths64::new();
    let whole = boolean_op_64(ClipType::Union, FillRule::NonZero, &whole, &nothing);
    let room = inflate_paths_64(
        &whole,
        -wall,
        JoinType::Miter,
        EndType::Polygon,
        SHARPEST,
        0.0,
    );
    let shell = boolean_op_64(ClipType::Difference, FillRule::NonZero, &half, &room);
    let spots = |path: &Path64| path.iter().map(|at| [at.x, at.y]).collect();
    shell.iter().map(spots).collect()
}

/// Where the level line begins with which the outline comes to the axis at the top, if it does.
fn rim(rings: &[Vec<Spot>]) -> Option<Spot> {
    let rims = rings.iter().flat_map(|ring| {
        let back = |from: usize, steps: usize| ring[(from + ring.len() - steps) % ring.len()];
        let ends = (0..ring.len()).filter(move |&at| {
            let [end, before] = [back(at, 0), back(at, 1)];
            end[0] == 0 && before[0] > 0 && before[1] == end[1]
        });
        ends.filter_map(move |at| {
            let level = back(at, 0)[1];
            let line = (1..ring.len()).map(|steps| back(at, steps));
            line.take_while(|spot| spot[1] == level).last()
        })
    });
    rims.max_by_key(|spot| spot[1])
}

#[cfg(test)]
#[path = "outline_tests.rs"]
mod tests;
