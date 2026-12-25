//! Finds out which points are mirror images of each other. Mostly their places tell; where several
//! points lie at one place, as after joining objects that touch, the faces and edges that use them
//! do.

use std::collections::VecDeque;

use glam::DVec3;

use super::space::exact;
use super::topology::Topology;

/// Two points are mirror images if they are this near to it, as a part of the object's size. This
/// near to the mirror a point lies in it, unless it has an image on the other side: the middle
/// line of a model from elsewhere is often a little beside the middle.
const PRECISION: f64 = 1e-4;
/// What rounding makes of one and the same place.
pub(super) const ROUNDING: f64 = 1e-6;

const NONE: u32 = u32::MAX;
/// Where a point is: beyond the mirror on either side, or in it.
const ONE: u32 = 0;
const OTHER: u32 = 1;
const MIDDLE: u32 = 2;

pub(super) struct Pairs {
    /// For every point its mirror image; itself if it lies in the mirror and is alone there.
    pub images: Vec<Option<u32>>,
    /// Whatever is not farther from the mirror than this lies in it.
    pub near: f64,
}

/// One or more points at the same place, with the object folded along the mirror: images lie at
/// one place then.
struct Spot {
    place: DVec3,
    /// How far along [`LEAN`].
    along: f64,
    /// Whether there are points on the one side and on the other one, not counting those in the
    /// mirror.
    has: [bool; 2],
}

/// The places are sorted along this direction. No usual shape has many points beside each other
/// as seen from there.
const LEAN: DVec3 = DVec3::new(0.531_7, 0.618_1, 0.579_03);

impl Pairs {
    pub fn of(topology: &Topology) -> Self {
        let points = topology.mesh.points();
        let size = topology.mesh.bounds().unwrap_or_default().size();
        let size = f64::from(size.into_iter().fold(0.0, f32::max));
        let same = size * ROUNDING;
        let (mut spots, spot_of) = spots(points, same);
        // Those that are not quite as symmetric share the number of the lower one from now on.
        let groups = joined(&spots, size * PRECISION);
        for (spot, &group) in groups.iter().enumerate() {
            let has = spots[spot].has;
            let all = &mut spots[group as usize].has;
            *all = [all[0] | has[0], all[1] | has[1]];
        }
        // A narrow gap in the middle does not close. A quarter, as the middle of a narrow face
        // that ends in the mirror must not lie in there either.
        let gaps = spots.iter().zip(&groups);
        let gaps = gaps.filter(|&(_, &group)| spots[group as usize].has == [true, true]);
        let least = gaps.map(|(spot, _)| spot.place.x / 4.0);
        let near = least.fold(size * PRECISION, f64::min).max(same);

        // Alike for all points that could be each other's image, but for the side.
        let code = |(point, &spot): (&[f32; 3], &u32)| {
            let side = match f64::from(point[0]) {
                x if x.abs() <= near => MIDDLE,
                x if x > 0.0 => ONE,
                _ => OTHER,
            };
            3 * groups[spot as usize] + side
        };
        let codes: Vec<_> = points.iter().zip(&spot_of).map(code).collect();
        let mut only = vec![NONE; 3 * spots.len()];
        let mut counts = vec![0_u32; 3 * spots.len()];
        for (&code, point) in codes.iter().zip(0..) {
            only[code as usize] = point;
            counts[code as usize] += 1;
        }
        let mut unclear = vec![];
        let image = |(&code, point): (&u32, u32)| {
            let image = turned(code);
            match (counts[code as usize], counts[image as usize]) {
                (_, 0) => None,
                (1, 1) => Some(only[image as usize]),
                _ => {
                    unclear.push(point);
                    None
                }
            }
        };
        let images: Vec<_> = codes.iter().zip(0..).map(image).collect();
        let images = match unclear.is_empty() {
            true => images,
            false => Crowd::new(topology, codes, images, &unclear).sorted_out(&unclear),
        };
        Self { images, near }
    }
}

/// The code of the mirror image.
fn turned(code: u32) -> u32 {
    match code % 3 {
        ONE => code + 1,
        OTHER => code - 1,
        _ => code,
    }
}

/// Every place once, sorted along [`LEAN`], and for every point the number of its place.
fn spots(points: &[[f32; 3]], same: f64) -> (Vec<Spot>, Vec<u32>) {
    let folded = |point: [f32; 3]| exact([point[0].abs(), point[1], point[2]]);
    let along = |&point: &[f32; 3]| folded(point).dot(LEAN);
    let (low, high) = points
        .iter()
        .map(along)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), it| {
            (low.min(it), high.max(it))
        });
    // As whole numbers, together with the number of the point: sorts far faster than anything
    // that has to be looked up.
    let steps = f64::from(u32::MAX);
    let scale = if high > low {
        steps / (high - low)
    } else {
        0.0
    };
    let key = |point: &[f32; 3]| ((along(point) - low) * scale).min(steps) as u64;
    let mut order: Vec<_> = points
        .iter()
        .zip(0_u64..)
        .map(|(point, number)| key(point) << 32 | number)
        .collect();
    order.sort_unstable();
    // Lengths along LEAN are no longer than they are in space, except for rounding.
    let beside = same + 2.0 * (high - low) / steps;

    let mut spots: Vec<Spot> = Vec::with_capacity(points.len());
    let mut spot_of = vec![0; points.len()];
    for number in order {
        let number = (number & u64::from(u32::MAX)) as usize;
        let point = points[number];
        let (place, along) = (folded(point), along(&point));
        let before = (0..spots.len()).rev();
        let mut near = before.take_while(|&spot| along - spots[spot].along <= beside);
        let found = near.find(|&spot| spots[spot].place.distance_squared(place) <= same * same);
        let spot = found.unwrap_or_else(|| {
            let has = [false; 2];
            spots.push(Spot { place, along, has });
            spots.len() - 1
        });
        if place.x > same {
            spots[spot].has[usize::from(point[0] < 0.0)] = true;
        }
        spot_of[number] = spot as u32;
    }
    (spots, spot_of)
}

/// For every spot its own number; or, where two that are not quite at the same place are nearest
/// to each other and have points on different sides, the lower one of the two.
fn joined(spots: &[Spot], reach: f64) -> Vec<u32> {
    let only_on = |has: [bool; 2]| -> Vec<usize> {
        let there = (0..spots.len()).filter(|&spot| spots[spot].has == has);
        there.collect()
    };
    let (one, other) = (only_on([true, false]), only_on([false, true]));
    let mut nearest: Vec<Option<usize>> = vec![None; spots.len()];
    for (own, others) in [(&one, &other), (&other, &one)] {
        for &spot in own {
            let Spot { place, along, .. } = spots[spot];
            let first = others.partition_point(|&it| spots[it].along < along);
            let (below, above) = others.split_at(first);
            let mut best = reach;
            let mut look = |other: usize| {
                let away = spots[other].place.distance(place);
                if away < best {
                    best = away;
                    nearest[spot] = Some(other);
                }
                (spots[other].along - along).abs() <= best
            };
            // As far as anything could still be nearer.
            let _ = above.iter().all(|&it| look(it)) & below.iter().rev().all(|&it| look(it));
        }
    }
    let group = |(own, other): (usize, &Option<usize>)| match *other {
        Some(other) if nearest[other] == Some(own) => own.min(other) as u32,
        _ => own as u32,
    };
    nearest.iter().enumerate().map(group).collect()
}

/// Which parts may say what belongs together, the best ones first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Trust {
    /// Those with only one possible image, but for those that lie in the mirror as a whole: such
    /// a face may as well be its own image, from behind.
    Beside,
    /// Of those in the mirror the ones with a point that has its image already.
    Led,
    /// All with only one possible image.
    Sure,
    Guesses,
}

/// Points of which several could be the image of one. Which of them it is follows from the faces
/// and loose edges, called parts here: every part looks for the one that runs the same way in the
/// mirror, from place to place.
struct Crowd<'a> {
    topology: &'a Topology<'a>,
    codes: Vec<u32>,
    images: Vec<Option<u32>>,
    /// Everything that has such a point, by its way.
    parts: Vec<(u64, u32)>,
    /// Those that have found their image.
    is_done: Vec<bool>,
    /// Points that have just got their image: that may be enough for the parts around them.
    waiting: VecDeque<u32>,
}

impl<'a> Crowd<'a> {
    fn new(
        topology: &'a Topology<'a>,
        codes: Vec<u32>,
        images: Vec<Option<u32>>,
        unclear: &[u32],
    ) -> Self {
        let mut crowd = Self {
            topology,
            codes,
            images,
            parts: vec![],
            is_done: vec![false; topology.mesh.face_count() + topology.edge_count()],
            waiting: VecDeque::new(),
        };
        let mut is_listed = crowd.is_done.clone();
        for &point in unclear {
            for part in crowd.parts_at(point) {
                if !std::mem::replace(&mut is_listed[part as usize], true) {
                    crowd.parts.push((crowd.way(part, false), part));
                }
            }
        }
        crowd.parts.sort_unstable();
        crowd
    }

    /// Faces by their number, then edges.
    fn parts_at(&self, point: u32) -> Vec<u32> {
        let topology = self.topology;
        let first_edge = topology.mesh.face_count() as u32;
        let faces = topology.corners_at(point).iter();
        let faces = faces.map(|&corner| topology.face(corner));
        let edges = topology.edges_at(point).iter();
        let loose = edges.filter(|&&edge| topology.sides(edge).is_empty());
        faces.chain(loose.map(|edge| edge + first_edge)).collect()
    }

    fn points(&self, part: u32) -> &'a [u32] {
        let topology = self.topology;
        match part.checked_sub(topology.mesh.face_count() as u32) {
            Some(edge) => &topology.edges()[edge as usize],
            None => topology.points(part),
        }
    }

    /// A number for the way that a part, or its mirror image, takes from place to place: the same
    /// from wherever one starts, but another one for the way back.
    fn way(&self, part: u32, is_image: bool) -> u64 {
        let code = |point: &u32| self.codes[*point as usize];
        let points = self.points(part).iter();
        let next = points.clone().cycle().skip(1);
        let steps = points.zip(next).map(|(from, to)| match is_image {
            false => [code(from), code(to)],
            true => [turned(code(to)), turned(code(from))],
        });
        // The end of SplitMix64: G. Steele, D. Lea and C. Flood, "Fast Splittable Pseudorandom
        // Number Generators" (2014).
        let mixed = steps.map(|[from, to]| {
            let mut bits = (u64::from(from) << 32 | u64::from(to)).wrapping_add(0x9e37_79b9);
            bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            bits ^ (bits >> 31)
        });
        mixed.fold(0, u64::wrapping_add)
    }

    /// Where the parts that take this way are in the list.
    fn those_with(&self, way: u64) -> std::ops::Range<usize> {
        let start = self.parts.partition_point(|&(other, _)| other < way);
        let count = self.parts[start..].partition_point(|&(other, _)| other == way);
        start..start + count
    }

    /// The points of `part`, each with its image in `other`, as far as that agrees with what is
    /// known already. Along with whether there is no other way: a face that has collapsed into one
    /// place could be turned around at will.
    fn fit(&self, part: u32, other: u32) -> Option<(Vec<[u32; 2]>, bool)> {
        let (points, there) = (self.points(part), self.points(other));
        let belong = |&[point, image]: &[u32; 2]| {
            let known = [point, image].map(|it| self.images[it as usize]);
            let is_free = |known: Option<u32>, wanted| known.is_none_or(|it| it == wanted);
            self.codes[image as usize] == turned(self.codes[point as usize])
                && is_free(known[0], image)
                && is_free(known[1], point)
        };
        let count = there.len();
        let ways = (0..count).filter(|_| points.len() == count).map(|start| {
            let backwards = (0..count).map(move |step| there[(start + count - step) % count]);
            points.iter().zip(backwards).map(|(&a, b)| [a, b])
        });
        let mut fitting = ways.filter(|way| way.clone().all(|pair| belong(&pair)));
        let way = fitting.next()?.collect();
        Some((way, fitting.next().is_none()))
    }

    /// The parts that take the way of this one in the mirror. As soon as one of its points has an
    /// image, only those around that are left: at one place there may be very many.
    fn candidates(&self, part: u32) -> Box<dyn Iterator<Item = u32> + '_> {
        let way = self.way(part, true);
        let points = self.points(part).iter();
        let known = points.filter_map(|&point| self.images[point as usize]);
        if let Some(image) = known.min_by_key(|&image| self.topology.edges_at(image).len()) {
            let around = self.parts_at(image).into_iter();
            return Box::new(around.filter(move |&other| self.way(other, false) == way));
        }
        // Of several that lie on each other the first one belongs to the first one.
        let list = &self.parts[self.those_with(self.way(part, false))];
        let rank = list.partition_point(|&(_, other)| other < part);
        let others = &self.parts[self.those_with(way)];
        let (before, after) = others.split_at(rank.min(others.len()));
        Box::new(after.iter().chain(before).map(|&(_, other)| other))
    }

    fn is_in_mirror(&self, part: u32) -> bool {
        let mut points = self.points(part).iter();
        points.all(|&point| self.codes[point as usize] % 3 == MIDDLE)
    }

    /// Looks for the image of a part, unless there is a choice and `trust` does not reach for it.
    fn settle(&mut self, part: u32, trust: Trust) {
        if self.is_done[part as usize] {
            return;
        }
        let points = self.points(part);
        let is_in_mirror = self.is_in_mirror(part);
        let is_known = |&point: &u32| self.images[point as usize].is_some();
        let is_early = match trust {
            Trust::Beside => is_in_mirror,
            Trust::Led => is_in_mirror && !points.iter().any(is_known),
            Trust::Sure | Trust::Guesses => false,
        };
        if is_early {
            return;
        }
        let mut fitting = self
            .candidates(part)
            .filter(|&other| !self.is_done[other as usize])
            .filter_map(|other| Some((other, self.fit(part, other)?)));
        let Some((other, (pairs, is_only))) = fitting.next() else {
            drop(fitting);
            let is_own = |&point: &u32| self.images[point as usize] == Some(point);
            if is_in_mirror && points.iter().any(is_own) {
                // Then it is its own image as a whole.
                self.is_done[part as usize] = true;
                for &point in points {
                    if self.images[point as usize].is_none() {
                        self.images[point as usize] = Some(point);
                        self.waiting.push_back(point);
                    }
                }
            }
            return;
        };
        if trust < Trust::Guesses && (!is_only || fitting.next().is_some()) {
            return;
        }
        drop(fitting);
        self.is_done[part as usize] = true;
        self.is_done[other as usize] = true;
        for [point, image] in pairs {
            if self.images[point as usize].is_none() {
                self.images[point as usize] = Some(image);
                self.images[image as usize] = Some(point);
                self.waiting.extend([point, image]);
            }
        }
    }

    fn sorted_out(mut self, unclear: &[u32]) -> Vec<Option<u32>> {
        let mut parts: Vec<_> = self.parts.iter().map(|&(_, part)| part).collect();
        parts.sort_unstable();
        for trust in [Trust::Beside, Trust::Led, Trust::Sure, Trust::Guesses] {
            for &part in &parts {
                self.settle(part, trust);
                // From there on along the surface.
                while let Some(point) = self.waiting.pop_front() {
                    for part in self.parts_at(point) {
                        self.settle(part, trust.min(Trust::Sure));
                    }
                }
            }
        }
        self.pair_the_rest(unclear);
        self.images
    }

    /// Single points, and those whose faces look different on the other side.
    fn pair_the_rest(&mut self, unclear: &[u32]) {
        let left = unclear.iter().copied();
        let left = left.filter(|&point| self.images[point as usize].is_none());
        let mut left: Vec<_> = left
            .map(|point| (self.codes[point as usize], point))
            .collect();
        left.sort_unstable();
        for of_spot in left.chunk_by(|a, b| a.0 / 3 == b.0 / 3) {
            let on = |side: u32| {
                let points = of_spot.iter().filter(move |(code, _)| code % 3 == side);
                points.map(|&(_, point)| point)
            };
            for (one, other) in on(ONE).zip(on(OTHER)) {
                self.images[one as usize] = Some(other);
                self.images[other as usize] = Some(one);
            }
            for point in on(MIDDLE) {
                self.images[point as usize] = Some(point);
            }
        }
    }
}
