use glam::DVec3;

use super::region::{Fan, Regions};
use super::{Outcome, Work};
use crate::error::CoreError;

/// Makes the selected faces smaller and closes the gap with a frame of new faces. `depth` moves
/// them out as well, or in if it is negative.
pub(crate) fn inset(
    work: &Work,
    thickness: f32,
    depth: f32,
    each: bool,
) -> Result<Outcome, CoreError> {
    let (thickness, depth) = (f64::from(thickness), f64::from(depth));
    if !work.marks.faces.contains(&true) {
        return Err(CoreError::NeedsFaces);
    }
    if !(thickness.is_finite() && depth.is_finite()) {
        return Err(CoreError::ObjectOutOfRange);
    }
    if thickness <= 0.0 {
        return Err(CoreError::NothingChanges);
    }
    let regions = Regions::new(work, each);
    if !regions.has_rim() {
        return Err(CoreError::NoRim);
    }
    let inwards: Vec<_> = regions
        .fans
        .iter()
        .map(|fan| regions.inwards(fan))
        .collect();
    let thickness = thickness.min(regions.room(&inwards));
    let out = match depth == 0.0 {
        true => vec![DVec3::ZERO; inwards.len()],
        false => regions.ways(false, None),
    };
    let ways = inwards.iter().zip(out).map(|(inwards, out)| {
        let is_still = inwards.is_none() && depth == 0.0;
        (!is_still).then(|| inwards.unwrap_or_default() * thickness + out * depth)
    });
    regions.lift(&ways.collect::<Vec<_>>(), false)
}

impl Regions<'_> {
    /// How a fan moves so that every side of the rim moves inwards by 1; `None` if it does not
    /// touch the rim.
    fn inwards(&self, fan: &Fan) -> Option<DVec3> {
        let topology = self.work.topology;
        let mut turns = vec![];
        for &corner in &fan.corners {
            let normal = self.face_normal(topology.face(corner)).normalize_or_zero();
            for side in [topology.previous(corner), corner] {
                if self.is_rim(side) {
                    turns.push(normal.cross(self.along(side)));
                }
            }
        }
        let sum: DVec3 = turns.iter().sum();
        match *turns {
            [] => None,
            [first, second] => Some(self.along_the_fold(fan, first, second).unwrap_or_else(|| {
                // At a very sharp corner the exact point lies far inside.
                sum / (1.0 + first.dot(second)).max(0.1)
            })),
            _ => Some(sum.normalize_or_zero()),
        }
    }

    /// Where two faces meet at an angle, the new corner stays on the edge between them.
    fn along_the_fold(&self, fan: &Fan, first: DVec3, second: DVec3) -> Option<DVec3> {
        let topology = self.work.topology;
        let [a, b] = *fan.corners else {
            return None;
        };
        let normals = [a, b].map(|corner| {
            let normal = self.face_normal(topology.face(corner));
            normal.normalize_or_zero()
        });
        if normals[0].dot(normals[1]) > 0.999 {
            return None;
        }
        let sides = [a, topology.previous(a)];
        let fold = sides.into_iter().find(|&side| !self.is_rim(side))?;
        let along = if fold == a {
            self.along(fold)
        } else {
            -self.along(fold)
        };
        let (first, second) = (along.dot(first), along.dot(second));
        (first > 0.1 && second > 0.1).then(|| along * f64::midpoint(1.0 / first, 1.0 / second))
    }

    /// Direction of the side that begins at this corner.
    fn along(&self, corner: u32) -> DVec3 {
        let topology = self.work.topology;
        let ends = [topology.next(corner), corner].map(|c| self.place(topology.point(c)));
        (ends[0] - ends[1]).normalize_or_zero()
    }

    /// How far the rim can move before one of its sides has no length left.
    fn room(&self, inwards: &[Option<DVec3>]) -> f64 {
        let topology = self.work.topology;
        let way = |corner: u32| inwards[self.fan(corner)].unwrap_or_default();
        let corners = self.faces.iter().flat_map(|&face| topology.corners(face));
        let sides = corners.filter(|&corner| self.is_rim(corner));
        let room = sides.filter_map(|corner| {
            let next = topology.next(corner);
            let ends = [corner, next].map(|c| self.place(topology.point(c)));
            let shrinks = (way(corner) - way(next)).dot(self.along(corner));
            (shrinks > 1e-9).then(|| ends[0].distance(ends[1]) / shrinks)
        });
        // Not all the way, so that no two points come to lie on each other.
        room.fold(f64::INFINITY, f64::min) * 0.999
    }
}
