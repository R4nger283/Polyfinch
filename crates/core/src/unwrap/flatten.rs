//! Lays each piece on a plane.
//!
//! First its triangles are folded down one after the other. For everything that is bent only one
//! way (a cylinder, a cone, a sheet of paper) that is the answer already. What is left of errors
//! is spread out so that all angles are kept as well as possible: "least squares conformal maps"
//! (B. Lévy, S. Petitjean, N. Ray, J. Maillot, 2002), solved with conjugate gradients.

use std::collections::{HashMap, HashSet, VecDeque};
use std::f64::consts::TAU;
use std::ops::Range;

use glam::{DVec2, DVec3};

use super::islands::Cut;
use super::packing::Outline;
use super::rings::Piece;
use crate::edit::{Sets, Topology};
use crate::triangulate::triangulate;

const NONE: u32 = u32::MAX;
/// Enough for a strip of a few thousand triangles from one end to the other.
const MOST_STEPS: usize = 1500;
/// What may be left of the errors, compared with the area.
const ACCURACY: f64 = 1e-12;
/// How often the border is looked at again after something was cut off.
const LOOKS: usize = 6;
/// Less stretched than this is good enough (`Sheet::stretch`): a fifth longer or shorter all over is
/// 1.07.
const LOOSE: f64 = 1.1;
/// What a triangle counts that is turned over or has nearly vanished.
const MOST_STRETCH: f64 = 100.0;
/// At how many borders a piece is opened to see whether that helps.
const MOST_WAYS: usize = 4;

pub(super) struct Island {
    pub faces: Vec<u32>,
    /// The corners of these faces and where they are. The lowest and leftmost place is zero.
    pub places: Vec<(u32, DVec2)>,
    pub size: DVec2,
}

impl Island {
    pub fn outline(&self, topology: &Topology) -> Outline {
        let mut lines = Vec::with_capacity(self.places.len());
        let mut area = 0.0;
        let mut first = 0;
        for &face in &self.faces {
            let count = topology.corners(face).len();
            let around = &self.places[first..first + count];
            first += count;
            for (index, &(_, a)) in around.iter().enumerate() {
                let (_, b) = around[(index + 1) % count];
                lines.push([a, b]);
                area += a.perp_dot(b) / 2.0;
            }
        }
        Outline {
            size: self.size,
            area,
            lines,
        }
    }
}

/// The triangles of a piece, before anybody knows where they go.
struct Sheet {
    /// By the numbers of `corner_sets`.
    triangles: Vec<[u32; 3]>,
    /// The three corners of each triangle on its own plane, the first one at zero.
    shapes: Vec<[DVec2; 3]>,
    /// For each number a place in space.
    points: Vec<DVec3>,
    /// The number of each corner, in the order of the faces.
    corners: Vec<(u32, u32)>,
    /// Which of them each face has.
    around: HashMap<u32, Range<usize>>,
    /// Which of the faces each triangle is from.
    face_of: Vec<u32>,
}

/// Cuts further where a piece would lie on top of itself, unless somebody wanted it so.
pub(super) fn flatten(topology: &Topology, cut: &mut Cut) -> Vec<Island> {
    let mut order: Vec<u32> = (0..cut.island_of.len() as u32).collect();
    order.sort_by_key(|&face| cut.island_of[face as usize]);
    let island_of = std::mem::take(&mut cut.island_of);
    let pieces = order.chunk_by(|&a, &b| island_of[a as usize] == island_of[b as usize]);
    let mut waiting: Vec<Vec<u32>> = pieces.map(<[u32]>::to_vec).collect();
    waiting.reverse();

    let mut desk = Desk {
        number_of: vec![NONE; topology.mesh.corner_count()],
        is_here: vec![false; topology.mesh.face_count()],
    };
    let mut islands = vec![];
    while let Some(faces) = waiting.pop() {
        let sheet = desk.sheet(topology, &faces, &cut.is_joined);
        let places = sheet.lay_out();
        let is_final = faces.iter().all(|&face| cut.is_final[face as usize]);
        if is_final && places.iter().all(|place| place.is_finite()) {
            let (sheet, places) = desk.opened(topology, &faces, &mut cut.is_joined, sheet, places);
            islands.push(sheet.island(faces, &places));
            continue;
        }
        let Some(misfits) = sheet.misfits(&places) else {
            // All of it is on top of itself, like the stairs in a tower.
            let halves = desk.halves(topology, &faces, &mut cut.is_joined);
            waiting.extend(halves.into_iter().rev());
            continue;
        };
        if misfits.is_empty() {
            islands.push(sheet.island(faces, &places));
            continue;
        }
        // Everything else stays where it is.
        let out: Vec<u32> = misfits.iter().map(|&index| faces[index as usize]).collect();
        let (out, rest) = desk.parts(topology, &faces, &out, &mut cut.is_joined);
        for part in rest {
            islands.push(sheet.island(part, &places));
        }
        waiting.extend(out.into_iter().rev());
    }
    islands
}

/// Tables that are as long as the mesh, so that they need not be made again for every piece.
struct Desk {
    number_of: Vec<u32>,
    is_here: Vec<bool>,
}

impl Desk {
    /// Corners at one point are the same place if one can walk from face to face between them.
    fn sheet(&mut self, topology: &Topology, faces: &[u32], is_joined: &[bool]) -> Sheet {
        let mut corners: Vec<(u32, u32)> = vec![];
        let mut around_face = HashMap::with_capacity(faces.len());
        for &face in faces {
            let first = corners.len();
            around_face.insert(face, first..first + topology.corners(face).len());
            for corner in topology.corners(face) {
                self.number_of[corner as usize] = corners.len() as u32;
                corners.push((corner, 0));
            }
        }
        let mut sets = Sets::new(corners.len());
        for &(corner, _) in &corners {
            let edge = topology.edge(corner);
            if !is_joined[edge as usize] {
                continue;
            }
            if let Some([a, b]) = topology.joined_sides(edge) {
                let number = |corner: u32| self.number_of[corner as usize];
                sets.join(number(a), number(topology.next(b)));
                sets.join(number(topology.next(a)), number(b));
            }
        }
        let mut points = vec![];
        let mut number_of_set = vec![NONE; corners.len()];
        for (index, (corner, number)) in corners.iter_mut().enumerate() {
            let set = sets.find(index as u32) as usize;
            if number_of_set[set] == NONE {
                number_of_set[set] = points.len() as u32;
                let point = topology.point(*corner);
                let position = topology.mesh.points()[point as usize];
                points.push(DVec3::from(position.map(f64::from)));
            }
            *number = number_of_set[set];
        }

        let mut triangles = vec![];
        let mut positions = vec![];
        let mut face_of = vec![];
        let mut first = 0;
        for (index, &face) in (0..).zip(faces) {
            let count = topology.corners(face).len();
            let around = &corners[first..first + count];
            first += count;
            positions.clear();
            let position = |&point: &u32| topology.mesh.points()[point as usize];
            positions.extend(topology.points(face).iter().map(position));
            let normal = crate::render::face_normal(&positions).map(f64::from);
            triangulate(&positions, normal, |triangle| {
                triangles.push(triangle.map(|corner| around[corner as usize].1));
                face_of.push(index);
            });
        }
        let shapes = triangles.iter().map(|triangle| {
            let [a, b, c] = triangle.map(|point| points[point as usize]);
            let right = (b - a).normalize_or_zero();
            let along = (c - a).dot(right);
            let above = (c - a - right * along).length();
            [
                DVec2::ZERO,
                DVec2::new(a.distance(b), 0.0),
                DVec2::new(along, above),
            ]
        });
        Sheet {
            shapes: shapes.collect(),
            triangles,
            points,
            corners,
            around: around_face,
            face_of,
        }
    }

    /// A piece that somebody has cut out may still be a sleeve, with a border at each end. Nobody
    /// wants to see it squeezed onto a plane, so it is opened from the one to the other. Holes in
    /// something that lies there well enough stay holes.
    fn opened(
        &mut self,
        topology: &Topology,
        faces: &[u32],
        is_joined: &mut [bool],
        sheet: Sheet,
        places: Vec<DVec2>,
    ) -> (Sheet, Vec<DVec2>) {
        let mut stretch = sheet.stretch(&places);
        let mut best = (sheet, places);
        if stretch <= LOOSE {
            return best;
        }
        let ways = Piece {
            topology,
            faces,
            is_joined,
            place_of: |corner| {
                let index = self.number_of[corner as usize];
                best.0.corners[index as usize].1
            },
            place_count: best.0.points.len(),
        }
        .ways_open();
        // Trousers need two of them before anything becomes better.
        let mut in_vain = vec![];
        for mut way in ways.into_iter().take(MOST_WAYS) {
            way.retain(|&edge| is_joined[edge as usize]);
            for &edge in &way {
                is_joined[edge as usize] = false;
            }
            in_vain.extend(way);
            let sheet = self.sheet(topology, faces, is_joined);
            let places = sheet.lay_out();
            let now = if places.iter().all(|place| place.is_finite()) {
                sheet.stretch(&places)
            } else {
                f64::INFINITY
            };
            if now - 1.0 < (stretch - 1.0) / 2.0 {
                stretch = now;
                best = (sheet, places);
                in_vain.clear();
                if stretch <= LOOSE {
                    break;
                }
            }
        }
        for edge in in_vain {
            is_joined[edge as usize] = true;
        }
        best
    }

    /// Two or more parts of about the same size, each in one piece.
    fn halves(
        &mut self,
        topology: &Topology,
        faces: &[u32],
        is_joined: &mut [bool],
    ) -> Vec<Vec<u32>> {
        for &face in faces {
            self.is_here[face as usize] = true;
        }
        let first = faces.first().copied().unwrap_or(0);
        // The face that is farthest from any one is at one end.
        let end = self
            .around(topology, first, is_joined)
            .pop()
            .unwrap_or(first);
        let mut order = self.around(topology, end, is_joined);
        // What cannot be reached is a part of its own already.
        let is_split = order.len() < faces.len();
        if !is_split {
            order.truncate(faces.len() / 2);
        }
        for &face in faces {
            self.is_here[face as usize] = false;
        }
        let (mut parts, rest) = self.parts(topology, faces, &order, is_joined);
        parts.extend(rest);
        parts
    }

    /// Cuts some of the faces out. Answers with what hangs together among them and among the rest.
    fn parts(
        &mut self,
        topology: &Topology,
        faces: &[u32],
        out: &[u32],
        is_joined: &mut [bool],
    ) -> (Vec<Vec<u32>>, Vec<Vec<u32>>) {
        for &face in out {
            self.is_here[face as usize] = true;
        }
        for &face in out {
            for corner in topology.corners(face) {
                let edge = topology.edge(corner);
                let mut sides = topology.sides(edge).iter();
                if sides.any(|&side| !self.is_here[topology.face(side) as usize]) {
                    is_joined[edge as usize] = false;
                }
            }
        }
        let mut collect = |of: &[u32]| {
            for &face in of {
                self.is_here[face as usize] = true;
            }
            let mut parts = vec![];
            for &face in of {
                if self.is_here[face as usize] {
                    let part = self.around(topology, face, is_joined);
                    for &face in &part {
                        self.is_here[face as usize] = false;
                    }
                    parts.push(part);
                }
            }
            parts
        };
        let out_parts = collect(out);
        let is_out: HashSet<u32> = out.iter().copied().collect();
        let rest: Vec<u32> = faces
            .iter()
            .copied()
            .filter(|it| !is_out.contains(it))
            .collect();
        (out_parts, collect(&rest))
    }

    /// Everything that can be reached from a face, the nearest first.
    fn around(&self, topology: &Topology, start: u32, is_joined: &[bool]) -> Vec<u32> {
        let mut found = vec![start];
        let mut is_found = HashSet::from([start]);
        let mut next = 0;
        while let Some(&face) = found.get(next) {
            next += 1;
            for corner in topology.corners(face) {
                let edge = topology.edge(corner);
                if !is_joined[edge as usize] {
                    continue;
                }
                for &side in topology.sides(edge) {
                    let other = topology.face(side);
                    if self.is_here[other as usize] && is_found.insert(other) {
                        found.push(other);
                    }
                }
            }
        }
        found
    }
}

impl Sheet {
    fn lay_out(&self) -> Vec<DVec2> {
        let mut places = self.folded_down();
        self.relax(&mut places);
        let area = |[a, b, c]: [DVec2; 3]| (b - a).perp_dot(c - a) / 2.0;
        let real: f64 = self.shapes.iter().map(|&shape| area(shape)).sum();
        let taken = self.triangles.iter();
        let taken = taken.map(|it| area(it.map(|point| places[point as usize])).abs());
        let scale = (real / taken.sum::<f64>().max(f64::MIN_POSITIVE)).sqrt();
        let turn = self.upright(&places);
        for place in &mut places {
            *place = turn.rotate(*place) * scale;
        }
        places
    }

    /// How far the lengths are from what they should be, both too long and too short: 1 if all of
    /// them are right ("symmetric Dirichlet energy"; J. Smith, S. Schaefer, 2015).
    fn stretch(&self, places: &[DVec2]) -> f64 {
        let (mut sum, mut all) = (0.0, 0.0);
        for (triangle, &[_, b, c]) in self.triangles.iter().zip(&self.shapes) {
            let area = b.perp_dot(c);
            // Slivers may do what they want: nobody sees them.
            if area <= 1e-6 * b.length_squared() {
                continue;
            }
            let [p, q, r] = triangle.map(|point| places[point as usize]);
            let right = (q - p) / b.x;
            let up = (r - p - right * c.x) / c.y;
            let (long, turn) = (
                right.length_squared() + up.length_squared(),
                right.perp_dot(up),
            );
            let here = if turn > 0.0 {
                (long + long / (turn * turn)) / 4.0
            } else {
                MOST_STRETCH
            };
            sum += area * here.min(MOST_STRETCH);
            all += area;
        }
        if all > 0.0 { sum / all } else { 1.0 }
    }

    /// Every triangle next to one that lies there already, starting with the largest.
    fn folded_down(&self) -> Vec<DVec2> {
        // For each side of each triangle the point across: sorted, so that both are neighbours.
        let mut sides: Vec<([u32; 2], u32)> = vec![];
        for (number, triangle) in (0..).zip(&self.triangles) {
            for corner in 0..3 {
                let [a, b] = [triangle[corner], triangle[(corner + 1) % 3]];
                sides.push(([a.min(b), a.max(b)], number));
            }
        }
        sides.sort_unstable();
        let mut next_to = vec![[NONE; 3]; self.triangles.len()];
        for pair in sides.windows(2) {
            if let [(a, first), (b, second)] = pair
                && a == b
            {
                for (from, to) in [(*first, *second), (*second, *first)] {
                    let places = &mut next_to[from as usize];
                    if let Some(free) = places.iter_mut().find(|it| **it == NONE) {
                        *free = to;
                    }
                }
            }
        }

        let area = |number: &usize| self.shapes[*number][1].perp_dot(self.shapes[*number][2]);
        let mut order: Vec<usize> = (0..self.triangles.len()).collect();
        order.sort_by(|a, b| area(b).total_cmp(&area(a)));
        let mut places = vec![DVec2::NAN; self.points.len()];
        let mut is_down = vec![false; self.triangles.len()];
        let mut waiting = VecDeque::new();
        // Usually everything hangs together, and the first one brings all others along.
        for start in order {
            if is_down[start] {
                continue;
            }
            is_down[start] = true;
            waiting.push_back(start as u32);
            while let Some(number) = waiting.pop_front() {
                self.fold(number, &mut places);
                for next in next_to[number as usize] {
                    if next != NONE && !std::mem::replace(&mut is_down[next as usize], true) {
                        waiting.push_back(next);
                    }
                }
            }
        }
        places
    }

    /// Puts down the corners of a triangle that have no place yet.
    fn fold(&self, number: u32, places: &mut [DVec2]) {
        let (triangle, shape) = (
            self.triangles[number as usize],
            self.shapes[number as usize],
        );
        for corner in 0..3 {
            let point = triangle[corner] as usize;
            if !places[point].is_nan() {
                continue;
            }
            let [a, b] = [(corner + 1) % 3, (corner + 2) % 3];
            let at = |corner: usize| places[triangle[corner] as usize];
            places[point] = match [at(a).is_nan(), at(b).is_nan()] {
                [false, false] => {
                    // The same turn that takes the opposite side to where it lies.
                    let [from, to] = [shape[b] - shape[a], at(b) - at(a)];
                    let turn = DVec2::new(from.dot(to), from.perp_dot(to)).normalize_or(DVec2::X);
                    at(a) + turn.rotate(shape[corner] - shape[a])
                }
                [false, true] => at(a) + shape[corner] - shape[a],
                [true, false] => at(b) + shape[corner] - shape[b],
                [true, true] => shape[corner],
            };
        }
    }

    /// Spreads the errors out. Two points far from each other stay where they are.
    fn relax(&self, places: &mut [DVec2]) {
        let rows: Vec<[DVec2; 3]> = self.shapes.iter().map(rows_of).collect();
        let Some(pins) = far_ends(places) else {
            return;
        };
        let gather = |errors: &[DVec2]| -> Vec<DVec2> {
            let mut sum = vec![DVec2::ZERO; self.points.len()];
            for ((triangle, row), &error) in self.triangles.iter().zip(&rows).zip(errors) {
                for corner in 0..3 {
                    let back = DVec2::new(row[corner].x, -row[corner].y);
                    sum[triangle[corner] as usize] += back.rotate(error);
                }
            }
            for pin in pins {
                sum[pin] = DVec2::ZERO;
            }
            sum
        };
        let mut weight = vec![0.0; places.len()];
        for (triangle, row) in self.triangles.iter().zip(&rows) {
            for corner in 0..3 {
                weight[triangle[corner] as usize] += row[corner].length_squared();
            }
        }
        let eased = |force: &[DVec2]| -> Vec<DVec2> {
            let each = force.iter().zip(&weight);
            each.map(|(&force, &weight)| {
                if weight > 0.0 {
                    force / weight
                } else {
                    DVec2::ZERO
                }
            })
            .collect()
        };
        let sum =
            |a: &[DVec2], b: &[DVec2]| -> f64 { a.iter().zip(b).map(|(a, b)| a.dot(*b)).sum() };

        let mut errors = errors_of(&self.triangles, &rows, places);
        let area: f64 = self.shapes.iter().map(|it| it[1].perp_dot(it[2])).sum();
        let mut force = gather(&errors);
        let mut step = eased(&force);
        let mut before = sum(&force, &step);
        let steps = MOST_STEPS.min(4 * places.len());
        for _ in 0..steps {
            let total: f64 = errors.iter().map(|error| error.length_squared()).sum();
            if before <= ACCURACY * area.max(total) || before.is_nan() {
                break;
            }
            let change = errors_of(&self.triangles, &rows, &step);
            let across: f64 = change.iter().map(|it| it.length_squared()).sum();
            if across <= 0.0 {
                break;
            }
            let length = before / across;
            for (place, &step) in places.iter_mut().zip(&step) {
                *place -= step * length;
            }
            for (error, change) in errors.iter_mut().zip(&change) {
                *error -= *change * length;
            }
            force = gather(&errors);
            let next = eased(&force);
            let now = sum(&force, &next);
            for (step, next) in step.iter_mut().zip(next) {
                *step = next + *step * (now / before);
            }
            before = now;
        }
    }

    /// Up in space becomes up in the picture; for what lies flat, right stays right.
    fn upright(&self, places: &[DVec2]) -> DVec2 {
        let mut rises = [DVec2::ZERO; 2];
        let mut all = 0.0;
        for triangle in &self.triangles {
            let [a, b, c] = triangle.map(|point| places[point as usize]);
            let [p, q, r] = triangle.map(|point| self.points[point as usize]);
            let (right, left) = (b - a, c - a);
            let area = right.perp_dot(left);
            all += area.abs();
            // The slope of a height over the triangle, times its area.
            let slope =
                |from: f64, to: f64| (left.perp() * -from + right.perp() * to) * area.signum();
            rises[0] += slope((q - p).z, (r - p).z);
            rises[1] += slope((q - p).x, (r - p).x);
        }
        let [up, right] = rises;
        let turned = |towards: DVec2| DVec2::new(towards.x, -towards.y).normalize_or(DVec2::X);
        if up.length() > 0.2 * all {
            DVec2::Y.rotate(turned(up))
        } else {
            turned(right)
        }
    }

    /// The faces that must go so that no triangle is turned over and the border does not cross
    /// itself, by their numbers. `None` if that would be too many.
    fn misfits(&self, places: &[DVec2]) -> Option<Vec<u32>> {
        let area = |[a, b, c]: [DVec2; 3]| (b - a).perp_dot(c - a);
        let count = self.face_of.last().map_or(0, |&last| last as usize + 1);
        let mut is_out = vec![false; count];
        if count < 2 {
            return Some(vec![]);
        }
        for ((triangle, &shape), &face) in
            self.triangles.iter().zip(&self.shapes).zip(&self.face_of)
        {
            let there = area(triangle.map(|point| places[point as usize]));
            // Slivers may do what they want: nobody sees them.
            if there.is_nan() || (there < 0.0 && area(shape) > 1e-6 * shape[1].length_squared()) {
                is_out[face as usize] = true;
            }
        }
        // Where something goes there is a new border.
        for _ in 0..LOOKS {
            let border = self.border(&is_out);
            let mut crossing = crossing(&border, places);
            crossing.extend(self.wound_up(&border, &is_out, places));
            for &face in &crossing {
                is_out[face as usize] = true;
            }
            let out = is_out.iter().filter(|&&is_out| is_out).count();
            if out * 8 > count {
                return None;
            }
            if crossing.is_empty() {
                let faces = (0..).zip(&is_out).filter(|(_, is_out)| **is_out);
                return Some(faces.map(|(face, _)| face).collect());
            }
        }
        None
    }

    /// Faces at points of the border around which there is more than a full turn: both ends of the
    /// border there are on top of each other without crossing.
    fn wound_up(&self, border: &[([u32; 2], u32)], is_out: &[bool], places: &[DVec2]) -> Vec<u32> {
        let mut turns: HashMap<u32, f64> = HashMap::with_capacity(border.len());
        for &(ends, _) in border {
            turns.extend(ends.map(|point| (point, 0.0)));
        }
        for (triangle, &face) in self.triangles.iter().zip(&self.face_of) {
            if is_out[face as usize] {
                continue;
            }
            for corner in 0..3 {
                let [at, next, last] = [0, 1, 2].map(|step| triangle[(corner + step) % 3]);
                if let Some(turn) = turns.get_mut(&at) {
                    let [at, next, last] = [at, next, last].map(|point| places[point as usize]);
                    *turn += (next - at).angle_to(last - at).max(0.0);
                }
            }
        }
        let is_wound_up = |point: &u32| turns.get(point).is_some_and(|&turn| turn > TAU + 1e-6);
        let mut done = HashSet::new();
        let mut faces = vec![];
        for &(ends, face) in border {
            for point in ends.into_iter().filter(is_wound_up) {
                // One of them at each point; then there may be room enough.
                if done.insert(point) {
                    faces.push(face);
                }
            }
        }
        faces
    }

    /// The edges with only one triangle, and the face of that one.
    fn border(&self, is_out: &[bool]) -> Vec<([u32; 2], u32)> {
        let mut sides: Vec<([u32; 2], u32)> = vec![];
        for (triangle, &face) in self.triangles.iter().zip(&self.face_of) {
            if !is_out[face as usize] {
                for corner in 0..3 {
                    let [a, b] = [triangle[corner], triangle[(corner + 1) % 3]];
                    sides.push(([a.min(b), a.max(b)], face));
                }
            }
        }
        sides.sort_unstable();
        let border = sides
            .chunk_by(|a, b| a.0 == b.0)
            .filter(|same| same.len() == 1);
        border.map(|same| same[0]).collect()
    }

    /// Some of the faces with their places.
    fn island(&self, faces: Vec<u32>, places: &[DVec2]) -> Island {
        let mut own = Vec::with_capacity(4 * faces.len());
        for face in &faces {
            let around = self.around.get(face).cloned().unwrap_or_default();
            let around = self.corners[around].iter();
            own.extend(around.map(|&(corner, number)| (corner, places[number as usize])));
        }
        let none = (DVec2::INFINITY, DVec2::NEG_INFINITY);
        let (min, max) = own.iter().fold(none, |(min, max), &(_, place)| {
            (min.min(place), max.max(place))
        });
        for (_, place) in &mut own {
            *place -= min;
        }
        Island {
            faces,
            places: own,
            size: max - min,
        }
    }
}

/// See Lévy et al., 2.3: the sides opposite to the corners as complex numbers.
fn rows_of(shape: &[DVec2; 3]) -> [DVec2; 3] {
    let [a, b, c] = *shape;
    let area = (b - a).perp_dot(c - a);
    if area <= 0.0 {
        return [DVec2::ZERO; 3];
    }
    let factor = 1.0 / area.sqrt();
    [(c - b) * factor, (a - c) * factor, (b - a) * factor]
}

/// For every triangle a sum that is zero if all its angles are right.
fn errors_of(triangles: &[[u32; 3]], rows: &[[DVec2; 3]], places: &[DVec2]) -> Vec<DVec2> {
    let each = triangles.iter().zip(rows);
    each.map(|(triangle, row)| {
        let part = |corner: usize| row[corner].rotate(places[triangle[corner] as usize]);
        part(0) + part(1) + part(2)
    })
    .collect()
}

/// Two places that are about as far apart as any.
fn far_ends(places: &[DVec2]) -> Option<[usize; 2]> {
    let farthest = |from: DVec2| {
        let distance = |place: &DVec2| place.distance_squared(from);
        let places = places.iter().enumerate();
        places
            .max_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)))
            .map(|(index, _)| index)
    };
    let one = farthest(*places.first()?)?;
    let other = farthest(places[one])?;
    (one != other).then_some([one, other])
}

/// Compares each line with those near it, by means of a grid. Answers with one face of each two
/// that are in each other's way.
fn crossing(border: &[([u32; 2], u32)], places: &[DVec2]) -> Vec<u32> {
    let line = |[a, b]: [u32; 2]| [places[a as usize], places[b as usize]];
    let lengths = border
        .iter()
        .map(|&(ends, _)| line(ends)[0].distance(line(ends)[1]));
    let length: f64 = lengths.sum();
    if border.len() < 4 || length <= 0.0 {
        return vec![];
    }
    // Long lines among many short ones must not fill the memory.
    let corners = border.iter().flat_map(|&(ends, _)| line(ends));
    let far = corners
        .map(|place| place.abs().max_element())
        .fold(0.0, f64::max);
    let cell = (2.0 * length / border.len() as f64).max(far / 256.0);
    let number = |value: f64| (value / cell).floor() as i64;
    let mut cells: Vec<([i64; 2], u32)> = vec![];
    for (index, &(ends, _)) in (0..).zip(border) {
        let [a, b] = line(ends);
        let (min, max) = (a.min(b), a.max(b));
        for x in number(min.x)..=number(max.x) {
            for y in number(min.y)..=number(max.y) {
                cells.push(([x, y], index));
            }
        }
    }
    cells.sort_unstable();
    let turn = |a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(c - a);
    let cross = |first: [u32; 2], second: [u32; 2]| {
        if first.iter().any(|end| second.contains(end)) {
            return false;
        }
        let ([a, b], [c, d]) = (line(first), line(second));
        turn(a, b, c) * turn(a, b, d) < 0.0 && turn(c, d, a) * turn(c, d, b) < 0.0
    };
    let mut found = HashSet::new();
    for here in cells.chunk_by(|a, b| a.0 == b.0) {
        for (index, &(_, first)) in here.iter().enumerate() {
            for &(_, second) in &here[index + 1..] {
                let [first, second] = [border[first as usize], border[second as usize]];
                // One that is gone already is in nobody's way.
                let is_open = !found.contains(&first.1) && !found.contains(&second.1);
                if is_open && cross(first.0, second.0) {
                    found.insert(first.1);
                }
            }
        }
    }
    found.into_iter().collect()
}
