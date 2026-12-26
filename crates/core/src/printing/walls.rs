//! How thick the walls are, which of them lie inside the object, and what hangs in the air. All of
//! it is found by looking from many places on the surface into the material or down.

use glam::DVec3;

use super::scene::{Hit, Scene};
use super::skin::NOBODY;
use crate::picking::Line;

/// A part of a triangle.
#[derive(Clone, Copy)]
pub(super) struct Spot {
    pub triangle: u32,
    pub corners: [DVec3; 3],
}

impl Spot {
    pub fn area(&self) -> f64 {
        let [a, b, c] = self.corners;
        (b - a).cross(c - a).length() / 2.0
    }
}

pub(super) struct Thin {
    pub spot: Spot,
    pub thickness: f64,
    /// The triangle on the other side.
    pub opposite: u32,
}

pub(super) struct Walls {
    /// Where they are thinner than they should be.
    pub thin: Vec<Thin>,
    /// The thinnest place of the others; infinite if none could be measured.
    pub least: f64,
    /// Walls that lie inside of the same object.
    pub inner: Vec<Spot>,
    pub hanging: Vec<Spot>,
}

/// How far a surface may lean over without a support is 45 degrees; a little more, so that one of
/// exactly 45 is never meant.
const STEEP: f64 = -0.72;
/// What is no farther above something is held by it: that is one layer of a print, in metres.
const LAYER: f64 = 2e-4;
/// The two sides of a wall are parallel up to 20 degrees, as the cosine; those of a wedge are not,
/// and of course it is thin at its edge. Where the two sides meet in a point, it is 10.
const PARALLEL: f64 = 0.94;
const PARALLEL_AT_A_POINT: f64 = 0.985;
/// Large triangles are looked at in several places, so many along each side.
const MOST_PARTS: u32 = 5;
/// With more triangles than this, not every one is looked at for its thickness.
const MOST_LOOKS: u32 = 400_000;

pub(super) fn walls(scene: &Scene, thinnest: f64, tell: &dyn Fn(f32)) -> Walls {
    let mut walls = Walls {
        thin: vec![],
        least: f64::INFINITY,
        inner: vec![],
        hanging: vec![],
    };
    let count = scene.triangle_count();
    let step = count.div_ceil(MOST_LOOKS).max(1);
    let fineness = scene.size.max_element() / 32.0;
    let ground = scene.ground();
    let mut hits = vec![];
    for triangle in 0..count {
        if triangle % 4096 == 0 {
            tell(triangle as f32 / count as f32);
        }
        if !scene.is_closed(triangle) {
            continue;
        }
        let corners = scene.corners(triangle);
        let [a, b, c] = corners;
        let across = (b - a).cross(c - a);
        let Some(normal) = across.try_normalize() else {
            continue;
        };
        let parts = ((across.length() / 2.0).sqrt() / fineness).ceil();
        let parts = (parts as u32).clamp(1, MOST_PARTS);
        for corners in divided(corners, parts) {
            let spot = Spot { triangle, corners };
            let [a, b, c] = corners;
            // Not in the very middle: there a line often meets an edge on the other side.
            let place = a * 0.371 + b * 0.322 + c * 0.307;
            if triangle % step == 0 {
                walls.look_in(scene, spot, place, -normal, thinnest, &mut hits);
            }
            if normal.z < STEEP && place.z - ground > LAYER && hangs(scene, place, &mut hits) {
                walls.hanging.push(spot);
            }
        }
    }
    if step > 1 {
        walls.fill_gaps(scene, step);
    }
    walls
}

impl Walls {
    fn look_in(
        &mut self,
        scene: &Scene,
        spot: Spot,
        origin: DVec3,
        direction: DVec3,
        thinnest: f64,
        hits: &mut Vec<Hit>,
    ) {
        let line = Line { origin, direction };
        scene.follow(&line, -scene.touch..f64::INFINITY, hits);
        let start = hits.partition_point(|hit| hit.distance < scene.touch / 2.0);
        let (here, behind) = hits.split_at(start);
        let part = scene.part_of(spot.triangle);
        let of_part = |hit: &&Hit| scene.part_of(hit.triangle) == part;
        if bodies(behind.iter().filter(of_part)) > 1 {
            self.inner.push(spot);
        }
        // Inside of something else, or something else stands right in front of it: nobody sees it.
        if bodies(hits.iter()) > 0 {
            return;
        }
        let end = match bodies(behind.iter()) {
            // Nothing behind it, but perhaps its other side is just here.
            ..=0 => {
                let is_back = |hit: &&Hit| hit.turns > 0 && hit.triangle != spot.triangle;
                here.iter().find(is_back).map(|hit| (0.0, hit.triangle))
            }
            layers => end_of_wall(behind, layers, scene.touch),
        };
        let Some((thickness, opposite)) = end else {
            return;
        };
        let [a, b, c] = scene.corners(opposite);
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let parallel = match scene.share_a_point(spot.triangle, opposite) {
            true => PARALLEL_AT_A_POINT,
            false => PARALLEL,
        };
        if direction.dot(normal) < parallel {
            return;
        }
        if thickness < thinnest {
            self.thin.push(Thin {
                spot,
                thickness,
                opposite,
            });
        } else {
            self.least = self.least.min(thickness);
        }
    }

    /// Those that nobody looked at are like their neighbours.
    fn fill_gaps(&mut self, scene: &Scene, step: u32) {
        let mut near = vec![];
        for thin in &self.thin {
            for other in scene.beyond(thin.spot.triangle) {
                if other != NOBODY && other % step != 0 {
                    near.push((other, thin.opposite, thin.thickness));
                }
            }
        }
        near.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.total_cmp(&b.2)));
        near.dedup_by_key(|(triangle, ..)| *triangle);
        self.thin.extend(
            near.into_iter()
                .map(|(triangle, opposite, thickness)| Thin {
                    spot: Spot {
                        triangle,
                        corners: scene.corners(triangle),
                    },
                    thickness,
                    opposite,
                }),
        );
    }
}

/// In how many bodies a line is in front of these: it comes out of each of them once more than it
/// goes in.
fn bodies<'a>(hits: impl Iterator<Item = &'a Hit>) -> i32 {
    hits.map(|hit| hit.turns).sum()
}

/// How far a line that begins in some bodies goes until it is outside of everything, and where it
/// comes out. Bodies that touch are one.
fn end_of_wall(hits: &[Hit], mut layers: i32, touch: f64) -> Option<(f64, u32)> {
    for (number, hit) in hits.iter().enumerate() {
        layers -= hit.turns;
        if layers > 0 {
            continue;
        }
        let near = hits[number + 1..].iter();
        let mut near = near.take_while(|next| next.distance - hit.distance <= touch);
        let mut behind = layers;
        let goes_on = near.any(|next| {
            behind -= next.turns;
            behind > 0
        });
        if !goes_on {
            return Some((hit.distance, hit.triangle));
        }
    }
    None
}

/// Whether there is nothing below a place that could hold it.
fn hangs(scene: &Scene, origin: DVec3, hits: &mut Vec<Hit>) -> bool {
    let line = Line {
        origin,
        direction: DVec3::NEG_Z,
    };
    scene.follow(&line, scene.touch / 2.0..f64::INFINITY, hits);
    bodies(hits.iter()) <= 0 && hits.first().is_none_or(|hit| hit.distance > LAYER)
}

/// A triangle in equal ones, so many along each side.
fn divided([a, b, c]: [DVec3; 3], parts: u32) -> impl Iterator<Item = [DVec3; 3]> {
    let (right, up) = ((b - a) / f64::from(parts), (c - a) / f64::from(parts));
    let place = move |x: u32, y: u32| a + right * f64::from(x) + up * f64::from(y);
    let rows = (0..parts).flat_map(move |y| (0..parts - y).map(move |x| (x, y)));
    rows.flat_map(move |(x, y)| {
        let upright = [place(x, y), place(x + 1, y), place(x, y + 1)];
        let is_inner = x + y + 1 < parts;
        let turned = is_inner.then(|| [place(x + 1, y), place(x + 1, y + 1), place(x, y + 1)]);
        [Some(upright), turned]
    })
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_a_triangle_cover_it_once() {
        let whole = [DVec3::ZERO, DVec3::X * 3.0, DVec3::new(1.0, 2.0, 0.0)];
        for parts in 1..=5 {
            let found: Vec<_> = divided(whole, parts).collect();
            assert_eq!(found.len() as u32, parts * parts);
            let normal = |[a, b, c]: [DVec3; 3]| (b - a).cross(c - a);
            let sum: DVec3 = found.iter().map(|it| normal(*it)).sum();
            assert!((sum - normal(whole)).length() < 1e-12);
            assert!(found.iter().all(|it| normal(*it).z > 0.0));
        }
    }

    #[test]
    fn bodies_that_touch_are_one_wall() {
        let hits = |list: &[(f64, i32)]| {
            let hit = |(triangle, &(distance, turns)): (u32, &(f64, i32))| Hit {
                distance,
                turns,
                triangle,
            };
            (0..).zip(list).map(hit).collect::<Vec<_>>()
        };
        let end = |list: &[(f64, i32)]| {
            let hits = hits(list);
            end_of_wall(&hits, bodies(hits.iter()), 0.1)
        };
        assert_eq!(end(&[(1.0, 1)]), Some((1.0, 0)));
        // Another body behind a gap, right behind it, and overlapping with it.
        assert_eq!(end(&[(1.0, 1), (2.0, -1), (3.0, 1)]), Some((1.0, 0)));
        assert_eq!(end(&[(1.0, 1), (1.05, -1), (3.0, 1)]), Some((3.0, 2)));
        assert_eq!(end(&[(0.5, -1), (1.0, 1), (3.0, 1)]), Some((3.0, 2)));
        // Two in the same place, and one that begins where two others end.
        assert_eq!(end(&[(1.0, 1), (1.0, 1)]), Some((1.0, 1)));
        assert_eq!(
            end(&[(0.5, -1), (1.0, 1), (1.0, 1), (1.0, -1), (2.0, 1)]),
            Some((2.0, 4))
        );
        assert_eq!(end(&[]), None);
    }
}
