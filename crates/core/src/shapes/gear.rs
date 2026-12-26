//! A gear as a machine cuts it: a toothed bar rolls along a disc and takes away what is in its
//! way. That gives teeth that push each other evenly, and it hollows out the feet of small gears
//! just as far as the tips of the other gear need.

use std::f64::consts::{PI, TAU};
use std::ops::RangeInclusive;

use super::{FaceList, SIZE_RANGE, check_length, check_segments, check_size};
use crate::error::CoreError;
use crate::mesh::MeshData;

/// With fewer teeth nothing is left between the hollow feet.
pub(crate) const TEETH: RangeInclusive<u32> = 6..=200;

/// How far the teeth reach beyond the circle on which two gears roll, and below it. As shares of
/// the tooth size, as usual; the difference keeps a tip away from the ground between two teeth.
const TIP: f64 = 1.0;
const FOOT: f64 = 1.25;
/// The slope of the sides of the bar, 20 degrees: what nearly all gears have.
const SLOPE: f64 = 20.0 * PI / 180.0;
/// Every tooth is thinner by this share of the tooth size, so that printed gears do not jam.
const PLAY: f64 = 0.05;
/// Steps up the hollow and up the side of a tooth.
const HOLLOW_STEPS: u32 = 4;
const SIDE_STEPS: u32 = 6;
/// A hole should look round, however few teeth there are.
const HOLE_POINTS: u32 = 48;
/// The largest hole, as a share of what lies within the teeth.
const LARGEST_HOLE: f64 = 0.9;

/// Lengths are in tooth sizes.
struct Teeth {
    count: f64,
    /// Radius of the circle on which two gears roll without slipping.
    rolling: f64,
}

impl Teeth {
    fn new(count: u32) -> Self {
        let count = f64::from(count);
        Self {
            count,
            rolling: count / 2.0,
        }
    }

    fn foot(&self) -> f64 {
        self.rolling - FOOT
    }

    /// Half of the gap between two teeth, as an angle, where the corner of the bar has cut it.
    /// `beside` is how far the corner is from the line between the middles of gear and bar.
    fn hollow(&self, beside: f64) -> f64 {
        let corner = (PI / 2.0 + PLAY) / 2.0 - FOOT * SLOPE.tan();
        (corner - beside) / self.rolling + (beside / self.foot()).atan()
    }

    /// The same where the side of the bar has cut it, which it does in the shape of an involute.
    fn side(&self, radius: f64) -> f64 {
        let unrolled = |angle: f64| angle.tan() - angle;
        let slope = (self.rolling * SLOPE.cos() / radius).min(1.0).acos();
        let half_tooth = (PI / 2.0 - PLAY) / (2.0 * self.rolling);
        PI / self.count - half_tooth - unrolled(SLOPE) + unrolled(slope)
    }

    /// Where the sides begin: at the last point that the bar touches before its corner comes. On
    /// small gears the corner comes too early and takes a part of the side away again.
    fn side_from(&self) -> f64 {
        if FOOT < self.rolling * SLOPE.sin().powi(2) {
            return self.foot().hypot(FOOT / SLOPE.tan());
        }
        self.rolling * SLOPE.cos()
    }

    /// Half of a tooth from its foot to its tip: distance from the axis and angle to the middle.
    fn profile(&self) -> Vec<[f64; 2]> {
        let (foot, from, tip) = (self.foot(), self.side_from(), self.rolling + TIP);
        let widest = (from * from - foot * foot).sqrt();
        let hollow = (0..HOLLOW_STEPS).map(|step| {
            let beside = widest * f64::from(step) / f64::from(HOLLOW_STEPS);
            (foot.hypot(beside), self.hollow(beside))
        });
        let side = (0..=SIDE_STEPS).map(|step| {
            let radius = from + (tip - from) * f64::from(step) / f64::from(SIDE_STEPS);
            let beside = (radius * radius - foot * foot).sqrt();
            (radius, self.side(radius).max(self.hollow(beside)))
        });
        hollow
            .chain(side)
            .map(|(radius, gap)| [radius, PI / self.count - gap])
            .collect()
    }
}

/// `size` is the module: what the radius grows by with every two teeth.
pub(super) fn gear(
    size: f32,
    count: u32,
    height: f32,
    hole_radius: f32,
) -> Result<MeshData, CoreError> {
    check_size(size)?;
    check_size(height)?;
    check_segments(count, TEETH)?;
    let teeth = Teeth::new(count);
    let within = (f64::from(size) * teeth.foot() * LARGEST_HOLE) as f32;
    if hole_radius != 0.0 {
        check_length(hole_radius, *SIZE_RANGE.start()..=within)?;
    }

    let half = teeth.profile();
    let mut outline = Vec::new();
    for tooth in 0..count {
        // A quarter of a step aside. Two gears next to each other along an axis then fit without
        // being turned, if the number of teeth of the farther one is even.
        let middle = TAU * (f64::from(tooth) + 0.25) / teeth.count;
        outline.extend(half.iter().map(|&[radius, angle]| (radius, middle - angle)));
        let down = half.iter().rev();
        outline.extend(down.map(|&[radius, angle]| (radius, middle + angle)));
    }
    let around = outline.len() as u32;
    let first = outline.first().map_or(0.0, |&(_, angle)| angle);
    // Between the teeth lies a disc with two corners for every tooth.
    let disc = 2 * count;
    let per_edge = if hole_radius == 0.0 {
        0
    } else {
        HOLE_POINTS.div_ceil(disc)
    };
    let hole = disc * per_edge;
    outline
        .iter_mut()
        .for_each(|(radius, _)| *radius *= f64::from(size));
    outline.extend((0..hole).map(|step| {
        let angle = first + TAU * f64::from(step) / f64::from(hole);
        (f64::from(hole_radius), angle)
    }));
    let level = outline.len() as u32;
    let place = |height: f32| {
        outline.iter().map(move |&(radius, angle)| {
            [
                (radius * angle.cos()) as f32,
                (radius * angle.sin()) as f32,
                height,
            ]
        })
    };
    let points = place(0.0).chain(place(height)).collect();

    let per_tooth = around / count;
    let foot = |corner: u32| {
        let corner = corner % disc;
        corner / 2 * per_tooth + corner % 2 * (per_tooth - 1)
    };
    let mut faces = FaceList::default();
    for tooth in 0..count {
        faces.add_both(tooth * per_tooth..(tooth + 1) * per_tooth, level);
    }
    for from in 0..around {
        let to = (from + 1) % around;
        faces.add([from, to, to + level, from + level]);
    }
    if hole == 0 {
        faces.add_both((0..disc).map(foot), level);
        return Ok(MeshData::new(points, faces.starts, faces.corners)?);
    }
    let wall = |step: u32| around + step % hole;
    for edge in 0..disc {
        let inner = (edge * per_edge..=(edge + 1) * per_edge).rev().map(wall);
        let corners = [foot(edge), foot(edge + 1)].into_iter().chain(inner);
        faces.add_both(corners, level);
    }
    for step in 0..hole {
        let (from, to) = (wall(step), wall(step + 1));
        faces.add([to, from, from + level, to + level]);
    }
    Ok(MeshData::new(points, faces.starts, faces.corners)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The outline of a gear with a tooth size of 1, turned and moved along x.
    fn outline(count: u32, turn: f64, x: f64) -> Vec<[f64; 2]> {
        let mesh = gear(1.0, count, 1.0, 0.0).unwrap();
        let around = mesh.point_count() / 2;
        mesh.points()[..around]
            .iter()
            .map(|&[px, py, _]| {
                let (px, py) = (f64::from(px), f64::from(py));
                let (sin, cos) = turn.sin_cos();
                [px * cos - py * sin + x, px * sin + py * cos]
            })
            .collect()
    }

    fn is_inside([x, y]: [f64; 2], outline: &[[f64; 2]]) -> bool {
        let mut inside = false;
        let mut before = outline[outline.len() - 1];
        for &corner in outline {
            if (corner[1] > y) != (before[1] > y)
                && x < (before[0] - corner[0]) * (y - corner[1]) / (before[1] - corner[1])
                    + corner[0]
            {
                inside = !inside;
            }
            before = corner;
        }
        inside
    }

    /// Points on the edges as well, not only the corners.
    fn dense(outline: &[[f64; 2]]) -> Vec<[f64; 2]> {
        let next = outline.iter().cycle().skip(1);
        outline
            .iter()
            .zip(next)
            .flat_map(|(a, b)| {
                [0.0, 0.25, 0.5, 0.75]
                    .map(|part| [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part])
            })
            .collect()
    }

    fn overlap(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
        dense(a).into_iter().any(|point| is_inside(point, b))
            || dense(b).into_iter().any(|point| is_inside(point, a))
    }

    #[test]
    fn two_gears_turn_each_other_without_touching_elsewhere() {
        for (one, other) in [
            (16, 16),
            (6, 6),
            (6, 40),
            (8, 12),
            (12, 30),
            (17, 20),
            (23, 24),
        ] {
            let apart = f64::from(one + other) / 2.0;
            let mut most_play = 0.0_f64;
            for step in 0..24 {
                let turn = TAU / f64::from(one) * f64::from(step) / 24.0;
                let back = -turn * f64::from(one) / f64::from(other);
                let driving = outline(one, turn, 0.0);
                assert!(
                    !overlap(&driving, &outline(other, back, apart)),
                    "{one} and {other} teeth, step {step}"
                );
                // How far the other one can be turned until it is stopped, either way.
                let stops = |way: f64| {
                    (1..40)
                        .map(|tick| f64::from(tick) * 0.005)
                        .find(|play| {
                            let turn = back + way * play / (f64::from(other) / 2.0);
                            overlap(&driving, &outline(other, turn, apart))
                        })
                        .unwrap()
                };
                most_play = most_play.max(stops(1.0) + stops(-1.0));
            }
            // In tooth sizes: the play of both teeth, and more where between two small gears no
            // pair of teeth touches for a moment.
            let allowed = if one.min(other) < 12 { 0.21 } else { 0.13 };
            assert!(most_play < allowed, "{one} and {other}: {most_play}");
        }
    }

    #[test]
    fn teeth_have_the_usual_measures() {
        for count in [6, 16, 25, 60, 200] {
            let mesh = gear(0.003, count, 0.01, 0.0).unwrap();
            let far = |point: &[f32; 3]| f64::from(point[0]).hypot(f64::from(point[1])) / 0.003;
            let farthest = mesh.points().iter().map(far).fold(0.0, f64::max);
            let nearest = mesh.points().iter().map(far).fold(f64::MAX, f64::min);
            let rolling = f64::from(count) / 2.0;
            assert!((farthest - rolling - 1.0).abs() < 1e-3, "{count}");
            assert!((nearest - rolling + 1.25).abs() < 1e-3, "{count}");
        }
        // Where two gears roll on each other a tooth is half a step wide, less the play.
        let teeth = Teeth::new(30);
        let half = PI / 30.0 - teeth.side(teeth.rolling);
        assert!((2.0 * half * teeth.rolling - (PI / 2.0 - PLAY)).abs() < 1e-9);
    }

    #[test]
    fn no_tooth_is_cut_through_at_its_foot() {
        for count in TEETH {
            let teeth = Teeth::new(count);
            for [radius, angle] in teeth.profile() {
                assert!(radius * angle * 2.0 > 0.35, "{count}: {radius} {angle}");
            }
        }
    }
}
