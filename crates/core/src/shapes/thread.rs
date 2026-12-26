//! A screw and the nut that goes on it. The thread is a ridge that winds around a cylinder. Its
//! sides slope by 45 degrees, so that both can be printed standing and without supports.

use std::f32::consts::{SQRT_2, TAU};

use super::{FaceList, SIZE_RANGE, check_length, check_size};
use crate::error::CoreError;
use crate::mesh::MeshData;

/// Points around the thread. Six sides have to divide it.
const AROUND: u32 = 48;
const SIDES: u32 = 6;
/// Shares of the pitch: how high the ridge is, how wide on top, and what is left between two of
/// its turns.
const DEPTH: f32 = 0.3;
const FLAT: f32 = 0.2;
/// The ridge grows and ends over a quarter of a turn; the first thread then finds its way in.
const FADE: u32 = AROUND / 4;
/// Sizes of the head, and of the nut from side to side, as shares of the radius.
const HEAD_HEIGHT: f32 = 1.25;
const HALF_WIDTH: f32 = 1.6;
/// The longest thread, as a share of its radius, and the most turns.
const LONGEST: f32 = 100.0;
const MOST_TURNS: f32 = 200.0;
/// The widest room between nut and screw, as a share of the pitch: enough thread has to be left.
const WIDEST_GAP: f32 = 0.15;

/// A ridge around a cylinder that stands on `bottom`.
struct Winding {
    radius: f32,
    /// How far the ridge stands out; negative when it goes inwards.
    depth: f32,
    /// How wide it is where it leaves the cylinder and at its top.
    foot: f32,
    top: f32,
    pitch: f32,
    bottom: f32,
    height: f32,
}

impl Winding {
    /// Height of the middle of the ridge where it begins, above `bottom`.
    fn start(&self) -> f32 {
        self.foot / 2.0 + self.pitch * FLAT / 2.0
    }

    fn steps(&self) -> u32 {
        let room = self.height - 2.0 * self.start();
        // Rounding must not take the last step away.
        (room / self.pitch * AROUND as f32 + 1e-3) as u32
    }

    /// Adds its points and faces. The faces of a hole look to the middle. Both rings of the
    /// cylinder come first: `AROUND` points at the bottom, then as many at the top.
    fn build(&self, points: &mut Vec<[f32; 3]>, faces: &mut FaceList, is_hole: bool) -> u32 {
        let first = points.len() as u32;
        let place = |step: u32, radius: f32, height: f32| {
            let angle = TAU * (step % AROUND) as f32 / AROUND as f32;
            [
                radius * angle.cos(),
                radius * angle.sin(),
                self.bottom + height,
            ]
        };
        for height in [0.0, self.height] {
            points.extend((0..AROUND).map(|step| place(step, self.radius, height)));
        }
        let steps = self.steps();
        for step in 0..=steps {
            let grown = step.min(steps - step).min(FADE) as f32 / FADE as f32;
            let crest = self.radius + self.depth * grown;
            let middle = self.start() + self.pitch * step as f32 / AROUND as f32;
            points.extend([
                place(step, self.radius, middle - self.foot / 2.0),
                place(step, crest, middle - self.top / 2.0),
                place(step, crest, middle + self.top / 2.0),
                place(step, self.radius, middle + self.foot / 2.0),
            ]);
        }

        let bottom = |step: u32| first + step % AROUND;
        let top = |step: u32| first + AROUND + step % AROUND;
        // The four points of the ridge there, from below.
        let ridge = |step: u32| {
            let from = first + 2 * AROUND + 4 * step;
            from..from + 4
        };
        let mut add = |corners: Vec<u32>| {
            if is_hole {
                faces.add(corners.into_iter().rev());
            } else {
                faces.add(corners);
            }
        };
        for step in 0..steps {
            for (low, high) in ridge(step).zip(ridge(step).skip(1)) {
                add(vec![low, low + 4, high + 4, high]);
            }
        }
        // What is left of the cylinder, strip by strip: from one turn of the ridge to the next.
        for step in 0..AROUND {
            let mut left = vec![bottom(step)];
            let mut right = vec![bottom(step + 1)];
            if step + 1 == AROUND {
                right.extend(ridge(0)); // Here it begins, still flat.
            }
            for from in (step..=steps).step_by(AROUND as usize) {
                if from == steps {
                    left.extend(ridge(from)); // Here it ends, flat again.
                    continue;
                }
                left.push(ridge(from).start);
                right.push(ridge(from + 1).start);
                add(strip(&left, &right));
                left = vec![ridge(from).end - 1];
                right = vec![ridge(from + 1).end - 1];
            }
            left.push(top(step));
            right.push(top(step + 1));
            add(strip(&left, &right));
        }
        first
    }
}

/// The face between two upright lines of points, each from below.
fn strip(left: &[u32], right: &[u32]) -> Vec<u32> {
    let up = right.iter().copied();
    up.chain(left.iter().rev().copied()).collect()
}

/// Six sides from the ground to `height`. A face with a ring of points leaves room for what
/// stands there.
fn block(
    (points, faces): (&mut Vec<[f32; 3]>, &mut FaceList),
    (half_width, height): (f32, f32),
    rings: [Option<u32>; 2],
) {
    let first = points.len() as u32;
    let angle = |corner: u32| TAU * corner as f32 / SIDES as f32;
    let radius = half_width / (angle(1) / 2.0).cos();
    for height in [0.0, height] {
        points.extend((0..SIDES).map(|corner| {
            let angle = angle(corner);
            [radius * angle.cos(), radius * angle.sin(), height]
        }));
    }
    let low = |corner: u32| first + corner % SIDES;
    for side in 0..SIDES {
        let (from, to) = (low(side), low(side + 1));
        faces.add([from, to, to + SIDES, from + SIDES]);
    }
    for (ring, above) in rings.into_iter().zip([0, SIDES]) {
        let mut add = |corners: Vec<u32>| {
            if above == 0 {
                faces.add(corners.into_iter().rev());
            } else {
                faces.add(corners);
            }
        };
        let Some(ring) = ring else {
            add((0..SIDES).map(|corner| low(corner) + above).collect());
            continue;
        };
        for side in 0..SIDES {
            let steps = side * AROUND / SIDES..=(side + 1) * AROUND / SIDES;
            let around = steps.rev().map(|step| ring + step % AROUND);
            let corners = [low(side) + above, low(side + 1) + above];
            add(corners.into_iter().chain(around).collect());
        }
    }
}

fn check_thread(radius: f32, length: f32, pitch: f32) -> Result<(), CoreError> {
    check_size(radius)?;
    check_length(length, 2.0 * SIZE_RANGE.start()..=radius * LONGEST)?;
    // One whole turn between a beginning and an end.
    check_length(pitch, length / MOST_TURNS..=radius.min(length / 2.0))?;
    Ok(())
}

/// Stands on its head, so that nothing hangs in the air when it is printed.
pub(super) fn screw(radius: f32, length: f32, pitch: f32) -> Result<MeshData, CoreError> {
    check_thread(radius, length, pitch)?;
    let head = radius * HEAD_HEIGHT;
    let thread = Winding {
        radius: radius - pitch * DEPTH,
        depth: pitch * DEPTH,
        foot: pitch * (1.0 - FLAT),
        top: pitch * FLAT,
        pitch,
        bottom: head,
        height: length,
    };
    let (mut points, mut faces) = (Vec::new(), FaceList::default());
    let ring = thread.build(&mut points, &mut faces, false);
    faces.add(ring + AROUND..ring + 2 * AROUND);
    let size = (radius * HALF_WIDTH, head);
    block((&mut points, &mut faces), size, [None, Some(ring)]);
    Ok(MeshData::new(points, faces.starts, faces.corners)?)
}

/// `gap` is the room between the two threads, measured straight across, also on their sides.
pub(super) fn nut(radius: f32, height: f32, pitch: f32, gap: f32) -> Result<MeshData, CoreError> {
    check_thread(radius, height, pitch)?;
    check_length(gap, 0.0..=pitch * WIDEST_GAP)?;
    // Moving a side of 45 degrees away by the gap makes the ridge this much narrower.
    let narrower = gap * 2.0 * (SQRT_2 - 1.0);
    let thread = Winding {
        radius: radius + gap,
        depth: -pitch * DEPTH,
        foot: pitch * (1.0 - FLAT) - narrower,
        top: pitch * FLAT - narrower,
        pitch,
        bottom: 0.0,
        height,
    };
    let (mut points, mut faces) = (Vec::new(), FaceList::default());
    let ring = thread.build(&mut points, &mut faces, true);
    let rings = [Some(ring), Some(ring + AROUND)];
    let size = (radius * HALF_WIDTH, height);
    block((&mut points, &mut faces), size, rings);
    Ok(MeshData::new(points, faces.starts, faces.corners)?)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use glam::Vec3;

    use super::*;
    use crate::render::RenderBuffers;

    /// How far it is from the axis to the surface, in that direction and at that height.
    struct Surface(Vec<[Vec3; 3]>);

    impl Surface {
        fn new(mesh: &MeshData) -> Self {
            let buffers = RenderBuffers::from_mesh(mesh).unwrap();
            let point = |index: u32| {
                let start = index as usize * 3;
                Vec3::from_slice(&buffers.positions[start..start + 3])
            };
            let triangles = buffers.indices.chunks(3);
            Self(
                triangles
                    .map(|t| [point(t[0]), point(t[1]), point(t[2])])
                    .collect(),
            )
        }

        fn distance(&self, angle: f32, height: f32) -> f32 {
            let from = Vec3::Z * height;
            let way = Vec3::new(angle.cos(), angle.sin(), 0.0);
            let hit = |&[a, b, c]: &[Vec3; 3]| {
                let (ab, ac) = (b - a, c - a);
                let across = way.cross(ac);
                let slope = ab.dot(across);
                let to = from - a;
                let u = to.dot(across) / slope;
                let v = way.dot(to.cross(ab)) / slope;
                let far = ac.dot(to.cross(ab)) / slope;
                let is_hit = u >= -1e-6 && v >= -1e-6 && u + v <= 1.0 + 1e-6 && far > 0.0;
                is_hit.then_some(far)
            };
            self.0.iter().filter_map(hit).fold(f32::MAX, f32::min)
        }
    }

    #[test]
    fn a_nut_goes_onto_its_screw_and_holds() {
        // Millimetres; the last one is like a small screw from the shop.
        for [radius, pitch, gap] in [[10.0, 5.0, 0.3], [10.0, 10.0, 0.5], [4.0, 1.5, 0.2]] {
            let screw = Surface::new(&screw(radius, 6.0 * pitch, pitch).unwrap());
            let nut = Surface::new(&nut(radius, 3.0 * pitch, pitch, gap).unwrap());
            let narrower = gap * 2.0 * (SQRT_2 - 1.0);
            let head = radius * HEAD_HEIGHT;
            for turn in 0..10 {
                // A tenth of a turn moves it by a tenth of the pitch.
                let turned = TAU * turn as f32 / 10.0;
                let up = head + pitch * (1.5 + turn as f32 / 10.0) + narrower / 2.0;
                let mut deepest = f32::MAX;
                for step in 0..600 {
                    let angle = step as f32 * 2.4;
                    let height = pitch * 3.0 * (step as f32 + 0.5) / 600.0;
                    let inside = nut.distance(angle - turned, height);
                    let outside = screw.distance(angle, up + height);
                    // Straight pieces instead of circles take a little of the room.
                    let least = gap - radius * (1.0 - (PI / AROUND as f32).cos()) - 1e-3;
                    assert!(
                        inside - outside > least,
                        "{angle} {height}: {inside} {outside}"
                    );
                    deepest = deepest.min(inside);
                }
                // It cannot be pulled off: its ridge reaches far behind that of the screw.
                assert!(radius - deepest > pitch * DEPTH - gap - 1e-3, "{deepest}");
            }
        }
    }

    #[test]
    fn threads_keep_to_their_measures() {
        let far = |points: &[[f32; 3]]| {
            let far = points.iter().map(|[x, y, _]| x.hypot(*y));
            let (low, high) = far.fold((f32::MAX, 0.0_f32), |(low, high), far| {
                (low.min(far), high.max(far))
            });
            (low, high)
        };
        let is = |value: f32, expected: f32| (value - expected).abs() < 1e-4;
        let screw = screw(10.0, 40.0, 5.0).unwrap();
        let above: Vec<_> = screw
            .points()
            .iter()
            .copied()
            .filter(|p| p[2] > 12.6)
            .collect();
        let (low, high) = far(&above);
        assert!(is(low, 8.5) && is(high, 10.0), "{low} {high}");
        assert!(is(screw.bounds().unwrap().max[2], 52.5));
        // From side to side, not from corner to corner.
        assert!(is(screw.bounds().unwrap().max[1], 16.0));
        let nut = nut(10.0, 15.0, 5.0, 0.3).unwrap();
        let (low, _) = far(nut.points());
        assert!(is(low, 8.8), "{low}");
        assert!(is(nut.bounds().unwrap().max[2], 15.0));
    }

    #[test]
    fn threads_refuse_what_cannot_be_wound() {
        for bad in [
            screw(0.0, 1.0, 0.1),
            screw(1.0, 200.0, 1.0),
            // Hardly any turn, and far too many.
            screw(1.0, 1.0, 0.6),
            screw(1.0, 100.0, 0.4),
            screw(0.1, 1.0, 0.2),
            screw(1.0, f32::NAN, 0.1),
            nut(1.0, 1.0, 0.1, -0.01),
            nut(1.0, 1.0, 0.1, 0.02),
            nut(1.0, 1.0, 0.1, f32::NAN),
        ] {
            assert!(matches!(bad, Err(CoreError::Shape(_))), "{bad:?}");
        }
    }
}
