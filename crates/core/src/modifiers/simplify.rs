//! The effect that makes do with fewer faces. Edges are drawn together one after the other, always
//! the one whose loss is seen least: for every point the sum of the squared distances to the
//! planes around it says how far it may move (Garland and Heckbert, "Surface simplification using
//! quadric error metrics").

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use glam::{DMat3, DVec2, DVec3, Vec2};

use super::exact;
use crate::coat::{Coat, between};
use crate::edit::clear_normal;
use crate::error::CoreError;
use crate::mesh::{EdgeLook, FaceLook, Look, MeshData};
use crate::triangulate::triangulate;

/// How much more a line counts that can be seen as such, compared with the surface beside it: the
/// rim of an opening, a sharp edge, and where a smooth look or a material ends.
const LINE: f64 = 10.0;
/// Where nothing would be lost, short edges go first, so that the rest is spread evenly.
const SHORT_FIRST: f64 = 1e-8;
/// Cosine of the angle by which a face may turn when an edge goes.
const TURN: f64 = 0.2;

/// Goes on until only `share` of the triangles are left, or until every further step would tear
/// or fold the surface. All faces become triangles.
pub(super) fn simplify(old: &MeshData, share: f32, scale: [f32; 3]) -> Result<MeshData, CoreError> {
    let mut work = Surface::of(old, exact(scale));
    // A half of six is three, also if a half is a little more in 32 bits.
    let wanted = work.triangles.len() as f64 * f64::from(share);
    let wanted = (wanted * (1.0 - 1e-6)).ceil() as usize;
    work.reduce_to(wanted);
    work.finish(old, exact(scale))
}

/// The sum of weighted squared distances to planes, as a function of the place.
#[derive(Clone, Copy)]
struct Distances {
    square: DMat3,
    linear: DVec3,
    constant: f64,
    weight: f64,
}

impl Distances {
    /// The default of a matrix is not zero.
    const NONE: Self = Self {
        square: DMat3::ZERO,
        linear: DVec3::ZERO,
        constant: 0.0,
        weight: 0.0,
    };

    /// `normal` has length 1.
    fn to_plane(normal: DVec3, place: DVec3, weight: f64) -> Self {
        let offset = -normal.dot(place);
        let weighted = normal * weight;
        Self {
            square: DMat3::from_cols(
                normal * weighted.x,
                normal * weighted.y,
                normal * weighted.z,
            ),
            linear: weighted * offset,
            constant: weight * offset * offset,
            weight,
        }
    }

    fn and(&self, other: &Self) -> Self {
        Self {
            square: self.square + other.square,
            linear: self.linear + other.linear,
            constant: self.constant + other.constant,
            weight: self.weight + other.weight,
        }
    }

    fn at(&self, place: DVec3) -> f64 {
        let square = place.dot(self.square * place);
        (square + 2.0 * self.linear.dot(place) + self.constant).max(0.0)
    }

    /// Where it is least, unless that is a line or a plane.
    fn lowest(&self) -> Option<DVec3> {
        let usual = self.weight / 3.0;
        (self.square.determinant() > 1e-6 * usual * usual * usual)
            .then(|| self.square.inverse() * -self.linear)
    }
}

/// An edge that could go, with what was known when it was found.
struct Candidate {
    cost: f64,
    ends: [u32; 2],
    ages: [u32; 2],
    place: DVec3,
}

impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Candidate {}

impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The cheapest one is the greatest: that is what the heap gives out first.
impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        let cost = other.cost.total_cmp(&self.cost);
        cost.then_with(|| other.ends.cmp(&self.ends))
            .then_with(|| other.ages.cmp(&self.ages))
    }
}

/// So that edges that are alike cost the same, wherever they lie: then the older one goes first.
/// Keeps 14 binary digits.
fn roughly(cost: f64) -> f64 {
    const LOST: u32 = 52 - 14;
    f64::from_bits((cost.to_bits() + (1 << (LOST - 1))) >> LOST << LOST)
}

struct Surface {
    /// As they are seen, from the middle of the object.
    places: Vec<DVec3>,
    middle: DVec3,
    has_moved: Vec<bool>,
    distances: Vec<Distances>,
    /// Grows whenever something about the point changes: older candidates do not count any more.
    ages: Vec<u32>,
    /// On the rim of an opening.
    is_rim: Vec<bool>,
    /// Points that stay whatever happens: where more than two faces meet in an edge, and where
    /// loose edges hang.
    is_fixed: Vec<bool>,
    triangles: Vec<[u32; 3]>,
    face_looks: Vec<FaceLook>,
    /// Where the corners of each triangle are in the picture; empty if there is none.
    uvs: Vec<[DVec2; 3]>,
    /// What is painted on each point; empty if nothing is.
    coats: Vec<Coat>,
    is_gone: Vec<bool>,
    /// The triangles at each point; those that are gone are still among them.
    around: Vec<Vec<u32>>,
    looks: HashMap<[u32; 2], Look>,
    heap: BinaryHeap<Candidate>,
    left: usize,
}

fn key(a: u32, b: u32) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

impl Surface {
    fn of(old: &MeshData, scale: DVec3) -> Self {
        let bounds = old.bounds().unwrap_or_default();
        let middle = (exact(bounds.min) + exact(bounds.max)) / 2.0 * scale;
        let places: Vec<_> = old
            .points()
            .iter()
            .map(|&it| exact(it) * scale - middle)
            .collect();
        let mut triangles = Vec::with_capacity(old.triangle_count());
        let mut face_looks = Vec::with_capacity(old.triangle_count());
        let mut uvs = vec![];
        for (face, corners) in old.faces().enumerate() {
            let here: Vec<_> = corners.iter().map(|&it| places[it as usize]).collect();
            let normal = clear_normal(&here, DVec3::ZERO);
            let shown = old.uvs_of(face);
            let small: Vec<_> = here.iter().map(|it| it.as_vec3().to_array()).collect();
            triangulate(&small, normal.to_array(), |triangle| {
                let [a, b, c] = triangle.map(|corner| corners[corner as usize]);
                if a != b && b != c && c != a {
                    triangles.push([a, b, c]);
                    face_looks.push(old.face_look(face));
                    if let [a, b, c] = triangle.map(|corner| shown.get(corner as usize))
                        && let (Some(&a), Some(&b), Some(&c)) = (a, b, c)
                    {
                        uvs.push([a, b, c].map(|uv| Vec2::from(uv).as_dvec2()));
                    }
                }
            });
        }
        let count = places.len();
        let mut around = vec![vec![]; count];
        for (triangle, corners) in (0_u32..).zip(&triangles) {
            for &corner in corners {
                around[corner as usize].push(triangle);
            }
        }
        let mut new = Self {
            middle,
            has_moved: vec![false; count],
            distances: vec![Distances::NONE; count],
            ages: vec![0; count],
            is_rim: vec![false; count],
            is_fixed: vec![false; count],
            is_gone: vec![false; triangles.len()],
            around,
            looks: old
                .edge_looks()
                .iter()
                .map(|&([a, b], look)| (key(a, b), look))
                .collect(),
            heap: BinaryHeap::new(),
            left: triangles.len(),
            places,
            triangles,
            face_looks,
            uvs,
            coats: old.coats().to_vec(),
        };
        for &end in old.loose_edges().iter().flatten() {
            new.is_fixed[end as usize] = true;
        }
        new.measure();
        new
    }

    /// The distances from the planes of all faces, and from the lines that are seen as such.
    fn measure(&mut self) {
        let mut edges = Vec::with_capacity(self.triangles.len() * 3);
        for (triangle, &corners) in (0_u32..).zip(&self.triangles) {
            let across = self.across(corners);
            let area = across.length() / 2.0;
            if let Some(normal) = across.try_normalize() {
                let place = self.places[corners[0] as usize];
                let plane = Distances::to_plane(normal, place, area);
                for corner in corners {
                    let all = &mut self.distances[corner as usize];
                    *all = all.and(&plane);
                }
            }
            for side in 0..3 {
                edges.push((key(corners[side], corners[(side + 1) % 3]), triangle));
            }
        }
        edges.sort_unstable();
        for here in edges.chunk_by(|a, b| a.0 == b.0) {
            let ends = here[0].0;
            let is_rim = here.len() == 1;
            for end in ends {
                self.is_rim[end as usize] |= is_rim;
                self.is_fixed[end as usize] |= here.len() > 2;
            }
            let look = |it: &(_, u32)| self.face_looks[it.1 as usize];
            let changes = here.iter().any(|it| look(it) != look(&here[0]));
            if is_rim || changes || self.looks.get(&ends) == Some(&Look::Sharp) {
                for &(_, triangle) in here {
                    self.hold_line(ends, triangle);
                }
            }
        }
        for here in edges.chunk_by(|a, b| a.0 == b.0) {
            self.consider(here[0].0);
        }
    }

    /// A wall on the edge, at right angles to a face there.
    fn hold_line(&mut self, [a, b]: [u32; 2], triangle: u32) {
        let from = self.places[a as usize];
        let way = self.places[b as usize] - from;
        let across = self.across(self.triangles[triangle as usize]);
        if let Some(normal) = way.cross(across).try_normalize() {
            let wall = Distances::to_plane(normal, from, way.length_squared() * LINE);
            for end in [a, b] {
                let all = &mut self.distances[end as usize];
                *all = all.and(&wall);
            }
        }
    }

    /// At right angles to a triangle, twice as long as its area is large.
    fn across(&self, corners: [u32; 3]) -> DVec3 {
        let [a, b, c] = corners.map(|corner| self.places[corner as usize]);
        (b - a).cross(c - a)
    }

    fn consider(&mut self, ends: [u32; 2]) {
        let [a, b] = ends.map(|end| end as usize);
        if self.is_fixed[a] || self.is_fixed[b] {
            return;
        }
        let both = self.distances[a].and(&self.distances[b]);
        let [from, to] = [self.places[a], self.places[b]];
        let middle = from.midpoint(to);
        let length = from.distance_squared(to);
        // Far away it would only be a rounding error, as on a surface that is almost flat.
        let is_near = |place: &DVec3| place.distance_squared(middle) <= 4.0 * length;
        let place = both.lowest().filter(is_near).unwrap_or_else(|| {
            let least = [middle, from, to].map(|it| both.at(it));
            let limit = least.iter().fold(f64::INFINITY, |a, &b| a.min(b));
            let limit = limit + 1e-9 * both.weight * length;
            let found = least.iter().position(|&it| it <= limit);
            [middle, from, to][found.unwrap_or(0)]
        });
        self.heap.push(Candidate {
            cost: roughly(both.at(place) + SHORT_FIRST * both.weight * length),
            ends,
            ages: [self.ages[a], self.ages[b]],
            place,
        });
    }

    fn reduce_to(&mut self, wanted: usize) {
        while self.left > wanted {
            let Some(next) = self.heap.pop() else {
                break;
            };
            let ages = next.ends.map(|end| self.ages[end as usize]);
            if ages == next.ages {
                self.try_to_join(next.ends, next.place);
            }
        }
    }

    fn living(&self, point: u32) -> Vec<u32> {
        let all = self.around[point as usize].iter().copied();
        all.filter(|&it| !self.is_gone[it as usize]).collect()
    }

    /// Sorted, each one once.
    fn neighbours(&self, point: u32, triangles: &[u32]) -> Vec<u32> {
        let corners = triangles.iter().flat_map(|&it| self.triangles[it as usize]);
        let mut all: Vec<_> = corners.filter(|&it| it != point).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// `b` moves into `a`, and `a` to `place`, unless that would do harm.
    fn try_to_join(&mut self, [a, b]: [u32; 2], place: DVec3) {
        let [at_a, at_b] = [a, b].map(|end| self.living(end));
        let has = |triangle: u32, point: u32| self.triangles[triangle as usize].contains(&point);
        let (between, rest_b): (Vec<_>, Vec<_>) = at_b.iter().partition(|&&it| has(it, a));
        let rest_a: Vec<_> = at_a.into_iter().filter(|&it| !has(it, b)).collect();

        // Two rims must not touch in one point, and nothing may be left of a body but two faces
        // on each other.
        let is_rim = self.is_rim[a as usize] && self.is_rim[b as usize];
        if between.is_empty() || is_rim && between.len() != 1 {
            return;
        }
        let near_a = self.neighbours(a, &[&rest_a[..], &between].concat());
        let near_b = self.neighbours(b, &at_b);
        let shared = near_a.iter().filter(|it| near_b.binary_search(it).is_ok());
        if shared.count() != between.len() {
            return;
        }
        let rest = || rest_a.iter().chain(&rest_b).copied();
        let mut others: Vec<_> = rest()
            .map(|triangle| {
                let corners = self.triangles[triangle as usize];
                let mut two = corners.into_iter().filter(|&it| it != a && it != b);
                key(two.next().unwrap_or(a), two.next().unwrap_or(a))
            })
            .collect();
        others.sort_unstable();
        if others.is_empty() || others.windows(2).any(|two| two[0] == two[1]) {
            return;
        }
        let folds = |triangle: u32| {
            let corners = self.triangles[triangle as usize];
            let before = self.across(corners);
            let places = corners.map(|corner| match corner == a || corner == b {
                true => place,
                false => self.places[corner as usize],
            });
            let after = (places[1] - places[0]).cross(places[2] - places[0]);
            let lengths = before.length() * after.length();
            // What had no area before has nothing to lose.
            before != DVec3::ZERO && (after.dot(before) <= TURN * lengths || lengths == 0.0)
        };
        if rest().any(folds) {
            return;
        }

        for &triangle in &between {
            self.is_gone[triangle as usize] = true;
        }
        self.pull_picture([a, b], place, &between, [&rest_a, &rest_b]);
        self.left -= between.len();
        for &triangle in &rest_b {
            for corner in &mut self.triangles[triangle as usize] {
                if *corner == b {
                    *corner = a;
                }
            }
        }
        for &other in near_b.iter().filter(|&&it| it != a) {
            if let Some(look) = self.looks.remove(&key(b, other)) {
                // Of two that become one the sharp one counts.
                let there = self.looks.entry(key(a, other)).or_insert(look);
                if look == Look::Sharp {
                    *there = look;
                }
            }
        }
        self.looks.remove(&key(a, b));
        let [one, two] = [a, b].map(|end| self.distances[end as usize]);
        self.distances[a as usize] = one.and(&two);
        self.has_moved[a as usize] |= place != self.places[a as usize];
        self.places[a as usize] = place;
        self.is_rim[a as usize] |= self.is_rim[b as usize];
        self.ages[a as usize] += 1;
        self.ages[b as usize] += 1;
        let all = [rest_a, rest_b].concat();
        self.around[b as usize] = vec![];
        let near = self.neighbours(a, &all);
        self.around[a as usize] = all;
        for other in near {
            self.consider(key(a, other));
        }
    }

    /// Where the two points of an edge become one, picture and paint are what they were at that
    /// place of the edge. On the other side of a seam, where no triangle of the edge is, it stays with its
    /// corner.
    fn pull_picture(&mut self, ends: [u32; 2], place: DVec3, gone: &[u32], rest: [&[u32]; 2]) {
        let [from, to] = ends.map(|end| self.places[end as usize]);
        let way = to - from;
        let share = (place - from).dot(way) / way.length_squared();
        let share = if share.is_finite() {
            share.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if let [Some(&a), Some(&b)] = ends.map(|end| self.coats.get(end as usize)) {
            self.coats[ends[0] as usize] = between(a, b, share);
        }
        if self.uvs.is_empty() {
            return;
        }
        // Of every triangle that goes, the two ends of the edge.
        let shown = gone.iter().filter_map(|&triangle| {
            let corners = self.triangles[triangle as usize];
            let uv = |end: u32| {
                let corner = corners.iter().position(|&it| it == end)?;
                Some(self.uvs[triangle as usize][corner])
            };
            Some([uv(ends[0])?, uv(ends[1])?])
        });
        let shown: Vec<_> = shown.collect();
        for (side, triangles) in rest.into_iter().enumerate() {
            for &triangle in triangles {
                let corners = self.triangles[triangle as usize];
                let Some(corner) = corners.iter().position(|&it| it == ends[side]) else {
                    continue;
                };
                let uv = &mut self.uvs[triangle as usize][corner];
                if let Some([a, b]) = shown.iter().find(|pair| pair[side] == *uv) {
                    *uv = a.lerp(*b, share);
                }
            }
        }
    }

    fn finish(&self, old: &MeshData, scale: DVec3) -> Result<MeshData, CoreError> {
        let count = old.point_count();
        let mut is_used = vec![false; count];
        for point in 0..count {
            // A point without a face was no part of this.
            is_used[point] = self.around[point].is_empty() && self.ages[point] == 0;
        }
        let left = (0..self.triangles.len()).filter(|&it| !self.is_gone[it]);
        let left: Vec<_> = left.collect();
        for &triangle in &left {
            for corner in self.triangles[triangle] {
                is_used[corner as usize] = true;
            }
        }
        let mut number = vec![0_u32; count];
        let (mut points, mut coats) = (vec![], vec![]);
        for (point, &place) in old.points().iter().enumerate() {
            if !is_used[point] {
                continue;
            }
            coats.extend(self.coats.get(point));
            number[point] = points.len() as u32;
            points.push(match self.has_moved[point] {
                true => ((self.places[point] + self.middle) / scale)
                    .as_vec3()
                    .to_array(),
                false => place,
            });
        }
        let new = |point: u32| number[point as usize];
        let mut looks: Vec<EdgeLook> = vec![];
        let mut starts = Vec::with_capacity(left.len() + 1);
        let mut corners = Vec::with_capacity(left.len() * 3);
        starts.push(0);
        for &triangle in &left {
            let here = self.triangles[triangle];
            corners.extend(here.map(new));
            starts.push(corners.len() as u32);
            for side in 0..3 {
                let edge = key(here[side], here[(side + 1) % 3]);
                if let Some(&look) = self.looks.get(&edge) {
                    looks.push((edge.map(new), look));
                }
            }
        }
        looks.sort_unstable_by_key(|look| look.0);
        looks.dedup_by_key(|look| look.0);
        let edges = old.loose_edges().iter().map(|&edge| edge.map(new));
        let face_looks = left.iter().map(|&it| self.face_looks[it]).collect();
        let mesh = MeshData::new(points, starts, corners)?
            .with_loose_edges(edges.collect())?
            .with_face_looks(face_looks)?;
        let uvs = left.iter().filter_map(|&it| self.uvs.get(it));
        let uvs = uvs.flatten().map(|uv| uv.as_vec2().to_array());
        let mesh = mesh.with_edge_looks(looks)?.with_uvs(uvs.collect())?;
        Ok(mesh.with_coats(coats)?)
    }
}
