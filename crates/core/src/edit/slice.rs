//! Cuts a mesh at a plane, and closes the opening if one side of it goes away.

use std::collections::HashMap;
use std::f64::consts::TAU;

use glam::{DVec2, DVec3};

use super::divide::split_by_side;
use super::draft::Draft;
use super::space::{Space, area_normal, exact};
use super::subdivide::MAX_FACES;
use super::topology::Topology;
use crate::error::CoreError;
use crate::mesh::{FaceLook, MeshData};
use crate::triangulate::triangulate;

/// A plane in the object's own space, but with heights above it as they are in the world.
#[derive(Clone, Copy)]
pub(super) struct Cut {
    /// How the height grows along each axis.
    pub towards: DVec3,
    /// The height of the origin.
    pub offset: f64,
    /// What is nearer to the plane than this lies in it.
    pub near: f64,
}

impl Cut {
    fn height(&self, point: [f32; 3]) -> f64 {
        self.towards.dot(exact(point)) + self.offset
    }

    /// 1 in front of the plane, -1 behind it and 0 in it.
    pub fn side(&self, point: [f32; 3]) -> i8 {
        let height = self.height(point);
        i8::from(height > self.near) - i8::from(height < -self.near)
    }

    fn crossing(&self, a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        let (from, to) = (self.height(a), self.height(b));
        exact(a).lerp(exact(b), from / (from - to)).as_vec3().into()
    }
}

/// Places nearer to a plane than this part of the object's size lie in it: no slivers.
const PRECISION: f64 = 1e-5;
/// What `f32` cannot tell apart, as a part of the distance from the origin.
const ROUNDING: f64 = 1e-6;

/// How near to a plane is as good as in it, in metres.
pub(super) fn nearness(mesh: &MeshData, space: Space) -> f64 {
    let places = mesh.points().iter().map(|&point| space.to_world(point));
    let outside = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    let (min, max) = places.fold(outside, |(min, max), it| (min.min(it), max.max(it)));
    let far = min.abs().max(max.abs()).max_element();
    ((max - min).max_element() * PRECISION).max(far * ROUNDING)
}

pub(super) struct Slicing<'a> {
    pub cut: Cut,
    /// 1 or -1: only this side stays. 0: both.
    pub keep: i8,
    /// Closes the opening. Not if both sides stay.
    pub close: bool,
    /// Whether faces in the plane stay in any case. Otherwise only those whose inside, behind
    /// their front, is on the side that stays.
    pub keeps_flat: bool,
    /// `None` for the whole object, also its loose edges and points.
    pub faces: Option<&'a [bool]>,
}

/// A side of a face from point to point, and how that face looks.
pub(super) type Side = ([u32; 2], FaceLook);

pub(super) struct Sliced {
    pub mesh: MeshData,
    /// For every new face whether it comes from one that was to be cut.
    pub is_meant: Vec<bool>,
    /// The edges in the plane, and what has become of the edges that were passed on.
    pub line: Vec<[u32; 2]>,
    pub changed: bool,
}

impl Slicing<'_> {
    /// `line`: edges of the old mesh that should be found again.
    pub fn run(&self, topology: &Topology, line: &[[u32; 2]]) -> Result<Sliced, CoreError> {
        let mesh = topology.mesh;
        let is_meant = |face: u32| self.faces.is_none_or(|faces| faces[face as usize]);
        let mut draft = Draft::new(topology);
        let mut side_of: Vec<i8> = mesh.points().iter().map(|&it| self.cut.side(it)).collect();
        let mut cut_at = HashMap::new();
        for (edge, &[a, b]) in (0_u32..).zip(topology.edges()) {
            if side_of[a as usize] * side_of[b as usize] != -1 {
                continue;
            }
            let around = topology.sides(edge);
            let is_cut = match around.is_empty() {
                true => self.faces.is_none(),
                false => around.iter().any(|&side| is_meant(topology.face(side))),
            };
            if is_cut {
                let [from, to] = [a, b].map(|end| mesh.points()[end as usize]);
                let place = self.cut.crossing(from, to);
                cut_at.insert(edge, draft.add_point_on([a, b], place));
                side_of.push(0);
            }
        }
        let stays = |side: i8| self.keep == 0 || side == 0 || side == self.keep;
        let side = |point: u32| side_of[point as usize];
        let of_piece = |piece: &[u32]| {
            let beside = piece.iter().map(|&point| side(point));
            beside.into_iter().find(|&side| side != 0).unwrap_or(0)
        };

        let mut changed = !cut_at.is_empty();
        let mut meant = vec![];
        let mut new_line = vec![];
        // Of every edge in the plane: the sides of the faces there and how those look.
        // `None` for a face that was not to be cut: what is open there is none of our business.
        let mut in_plane: HashMap<[u32; 2], Vec<Option<Side>>> = HashMap::new();
        for face in 0..mesh.face_count() as u32 {
            let is_meant = is_meant(face);
            let look = mesh.face_look(face as usize);
            let mut outline = vec![];
            for corner in topology.corners(face) {
                outline.push(topology.point(corner));
                outline.extend(cut_at.get(&topology.edge(corner)));
            }
            let pieces = match is_meant {
                true => split_by_side(outline, side, |point| exact(draft.point(point))),
                false => vec![outline],
            };
            changed |= pieces.len() > 1;
            for piece in pieces {
                let where_to = of_piece(&piece);
                if is_meant && !(stays(where_to) && (where_to != 0 || self.keeps(&draft, &piece))) {
                    changed = true;
                    continue;
                }
                for [a, b] in directed(&piece) {
                    if side(a) != 0 || side(b) != 0 {
                        continue;
                    }
                    if is_meant && where_to != 0 {
                        new_line.push([a, b]);
                    }
                    let here = in_plane.entry([a.min(b), a.max(b)]).or_default();
                    here.push(is_meant.then_some(([a, b], look)));
                }
                draft.push(&piece, look);
                meant.push(is_meant);
            }
        }
        for &[a, b] in mesh.loose_edges() {
            let cut = topology.edge_between(a, b);
            let cut = cut.and_then(|edge| cut_at.get(&edge));
            let middle = cut.copied().unwrap_or(b);
            for [a, b] in [[a, middle], [middle, b]] {
                let side = side(a) + side(b);
                if self.faces.is_some() || stays(side.signum()) {
                    draft.add_edge(a, b);
                } else {
                    changed = true;
                }
            }
        }
        if self.faces.is_none() {
            for point in 0..mesh.point_count() as u32 {
                if topology.edges_at(point).is_empty() && !stays(side(point)) {
                    draft.forget_point(point);
                    changed = true;
                }
            }
        }
        for &[a, b] in line {
            let cut = topology.edge_between(a, b);
            match cut.and_then(|edge| cut_at.get(&edge)) {
                Some(&middle) => new_line.extend([[a, middle], [middle, b]]),
                None => new_line.push([a, b]),
            }
        }

        if self.close && self.keep != 0 {
            let open: Vec<_> = in_plane
                .into_values()
                .filter_map(|sides| match sides[..] {
                    [side] => side,
                    _ => None,
                })
                .collect();
            let before = draft.face_count();
            close(&mut draft, open, self.cut.towards * -f64::from(self.keep));
            changed |= draft.face_count() > before;
            meant.extend((before..draft.face_count()).map(|_| true));
        }
        if u64::from(draft.face_count()) > MAX_FACES.max(mesh.face_count() as u64) {
            return Err(CoreError::TooManyFaces);
        }
        let finished = draft.finish()?;
        let new_line = {
            let topology = Topology::of(&finished.mesh);
            let number = |[a, b]: [u32; 2]| {
                let ends = [finished.point(a)?, finished.point(b)?];
                topology.edge_between(ends[0], ends[1]).map(|_| ends)
            };
            new_line.into_iter().filter_map(number).collect()
        };
        Ok(Sliced {
            mesh: finished.mesh,
            is_meant: meant,
            line: new_line,
            changed,
        })
    }

    /// Whether a face that lies in the plane stays.
    fn keeps(&self, draft: &Draft, piece: &[u32]) -> bool {
        if self.keep == 0 || self.keeps_flat {
            return true;
        }
        let places: Vec<_> = piece.iter().map(|&it| exact(draft.point(it))).collect();
        let faces = area_normal(&places).dot(self.cut.towards);
        faces * f64::from(self.keep) < 0.0
    }
}

fn directed(outline: &[u32]) -> impl Iterator<Item = [u32; 2]> + '_ {
    let next = outline.iter().cycle().skip(1);
    outline.iter().zip(next).map(|(&a, &b)| [a, b])
}

/// Closes every opening that these sides of faces surround. They all lie in one plane; `outside`
/// is the direction in which nothing is left.
pub(super) fn close(draft: &mut Draft, mut open: Vec<Side>, outside: DVec3) {
    let Some(outside) = outside.try_normalize() else {
        return;
    };
    // Nothing may depend on the order in which a hash map gives them out.
    open.sort_unstable();
    let (right, up) = outside.any_orthonormal_pair();
    // Seen from outside, counter-clockwise.
    let (right, up) = match right.cross(up).dot(outside) > 0.0 {
        true => (right, up),
        false => (up, right),
    };
    // Numbered anew without gaps and in the same order: looking up places is most of the work.
    let mut points: Vec<u32> = open.iter().flat_map(|(side, _)| *side).collect();
    points.sort_unstable();
    points.dedup();
    let flat = points.iter().map(|&point| {
        let place = exact(draft.point(point));
        DVec2::new(place.dot(right), place.dot(up))
    });
    let flat: Vec<_> = flat.collect();
    for (side, _) in &mut open {
        *side = side.map(|point| points.partition_point(|&it| it < point) as u32);
    }
    let place = |point: u32| flat.get(point as usize).copied().unwrap_or_default();

    let mut rings = rings(&open, &place);
    for ring in &mut rings {
        if area(ring, &place) < 0.0 {
            ring.reverse();
        }
    }
    let boxes: Vec<_> = rings
        .iter()
        .map(|ring| Flat::around(ring, &place))
        .collect();
    let inside = |ring: &[u32], other: &[u32]| {
        // Rings may touch each other in points, but not in the middle of a side.
        let middles = directed(ring).map(|[a, b]| place(a).midpoint(place(b)));
        let within = middles.filter(|&middle| surrounds(other, middle, &place));
        within.count() * 2 > ring.len()
    };
    let around: Vec<Vec<usize>> = (0..rings.len())
        .map(|ring| {
            let others = (0..rings.len()).filter(|&other| other != ring);
            others
                .filter(|&other| boxes[ring].distance_squared(&boxes[other]) == 0.0)
                .filter(|&other| inside(&rings[ring], &rings[other]))
                .collect()
        })
        .collect();
    let faces_like: HashMap<[u32; 2], FaceLook> = open.iter().copied().collect();
    for outer in 0..rings.len() {
        if around[outer].len() % 2 == 1 {
            continue;
        }
        let holes = (0..rings.len()).filter(|&hole| {
            around[hole].len() == around[outer].len() + 1 && around[hole].contains(&outer)
        });
        let holes: Vec<_> = holes
            .map(|hole| rings[hole].iter().rev().copied().collect::<Vec<_>>())
            .collect();
        // Neighbours run along the edge between them in opposite directions.
        let mut votes = 0_i64;
        let mut looks = vec![];
        for [a, b] in holes
            .iter()
            .chain([&rings[outer]])
            .flat_map(|it| directed(it))
        {
            if let Some(look) = faces_like.get(&[b, a]) {
                votes += 1;
                looks.push(*look);
            } else if let Some(look) = faces_like.get(&[a, b]) {
                votes -= 1;
                looks.push(*look);
            }
        }
        let look = FaceLook::instead_of(looks);
        let mut push = |mut face: Vec<u32>| {
            if votes < 0 {
                face.reverse();
            }
            for point in &mut face {
                *point = points[*point as usize];
            }
            draft.push(&face, look);
        };
        if holes.is_empty() {
            push(rings[outer].clone());
            continue;
        }
        let outline = cut_open(rings[outer].clone(), holes, &place);
        let places: Vec<_> = outline
            .iter()
            .map(|&point| {
                let place = place(point).as_vec2();
                [place.x, place.y, 0.0]
            })
            .collect();
        triangulate(&places, [0.0, 0.0, 1.0], |triangle| {
            let [a, b, c] = triangle.map(|corner| outline[corner as usize]);
            if a != b && b != c && c != a {
                push(vec![a, b, c]);
            }
        });
    }
}

/// Goes from side to side until it comes back. Every ring visits each of its points only once.
fn rings(open: &[Side], place: &impl Fn(u32) -> DVec2) -> Vec<Vec<u32>> {
    let mut at: HashMap<u32, Vec<usize>> = HashMap::new();
    for (number, ([a, b], _)) in open.iter().enumerate() {
        at.entry(*a).or_default().push(number);
        at.entry(*b).or_default().push(number);
    }
    let mut is_used = vec![false; open.len()];
    let mut rings = vec![];
    for start in 0..open.len() {
        if is_used[start] {
            continue;
        }
        is_used[start] = true;
        let [first, mut here] = open[start].0;
        let mut path = vec![first];
        let mut visits = HashMap::from([(first, 0)]);
        let mut before = first;
        loop {
            // What lies between the last visit to this point and now is a ring.
            if let Some(&visit) = visits.get(&here) {
                let ring: Vec<_> = path.drain(visit..).collect();
                for point in &ring {
                    visits.remove(point);
                }
                if ring.len() > 2 {
                    rings.push(ring);
                }
            }
            visits.insert(here, path.len());
            path.push(here);
            let back = place(before) - place(here);
            let on = at.get(&here).into_iter().flatten().copied();
            let on = on.filter(|&side| !is_used[side]).map(|side| {
                let [a, b] = open[side].0;
                let next = if a == here { b } else { a };
                // The first one around from where we come from: so rings never cross over.
                let turn = back.angle_to(place(next) - place(here));
                (turn.rem_euclid(TAU), side, next)
            });
            let Some((_, side, next)) = on.min_by(|a, b| a.0.total_cmp(&b.0)) else {
                break;
            };
            is_used[side] = true;
            (before, here) = (here, next);
        }
    }
    rings
}

/// Twice as large as it is, positive if it runs counter-clockwise.
fn area(ring: &[u32], place: &impl Fn(u32) -> DVec2) -> f64 {
    let origin = ring.first().map_or(DVec2::ZERO, |&point| place(point));
    let sides = directed(ring).map(|[a, b]| (place(a) - origin).perp_dot(place(b) - origin));
    sides.sum()
}

fn surrounds(ring: &[u32], here: DVec2, place: &impl Fn(u32) -> DVec2) -> bool {
    let crossed = directed(ring).filter(|&[a, b]| {
        let (a, b) = (place(a) - here, place(b) - here);
        (a.y > 0.0) != (b.y > 0.0) && (a.perp_dot(b) > 0.0) == (b.y > a.y)
    });
    crossed.count() % 2 == 1
}

/// So many ways between holes and their outline are compared at most.
const MAX_WAYS: usize = 1_000_000;

/// One outline out of one with holes: it goes to each hole, around it and back.
fn cut_open(
    mut outline: Vec<u32>,
    mut holes: Vec<Vec<u32>>,
    place: &impl Fn(u32) -> DVec2,
) -> Vec<u32> {
    let shortest = |outline: &[u32], hole: &[u32]| {
        let ways = ways_to(outline, 0, hole, place);
        let way = ways.min_by(|a, b| a.0.total_cmp(&b.0));
        way.map(|(away, _, from, to)| (away, from, to))
    };
    // Kept from hole to hole: to look at everything again takes minutes with a thousand of them.
    let mut nearest: Vec<_> = holes.iter().map(|it| shortest(&outline, it)).collect();
    let mut boxes: Vec<_> = holes.iter().map(|it| Flat::around(it, place)).collect();
    while !holes.is_empty() {
        let is_free = |&(_, number, from, to): &(f64, usize, usize, usize)| {
            let way = [outline[from], holes[number][to]];
            let mut all = holes.iter().chain([&outline]).flat_map(|it| directed(it));
            !all.any(|side| crosses(way.map(place), side.map(place)))
        };
        let mut ways: Vec<_> = (0..)
            .zip(&nearest)
            .filter_map(|(number, way)| way.map(|(away, from, to)| (away, number, from, to)))
            .collect();
        ways.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut found = ways.iter().copied().find(is_free);
        let count: usize = holes.iter().map(Vec::len).sum();
        if found.is_none() && count * outline.len() < MAX_WAYS {
            let mut all: Vec<_> = (0..holes.len())
                .flat_map(|number| ways_to(&outline, number, &holes[number], place))
                .collect();
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            found = all.into_iter().find(is_free);
        }
        let Some((_, number, from, to)) = found.or(ways.first().copied()) else {
            return outline;
        };
        let hole = holes.remove(number);
        let from = facing(&outline, from, &hole, to, place);
        nearest.remove(number);
        let own_box = boxes.remove(number);
        let around = hole.iter().cycle().skip(to).take(hole.len() + 1).copied();
        let way: Vec<_> = around.chain([outline[from]]).collect();
        // Only what is new in the outline can lie nearer to the others than anything before.
        for ((nearest, hole), its_box) in nearest.iter_mut().zip(&holes).zip(&boxes) {
            let Some((away, at, _)) = nearest else {
                continue;
            };
            if *at > from {
                *at += way.len();
            }
            if its_box.distance_squared(&own_box) < *away {
                let new = shortest(&way, hole).filter(|(new, ..)| new < away);
                if let Some((away, at, to)) = new {
                    *nearest = Some((away, from + 1 + at, to));
                }
            }
        }
        outline.splice(from + 1..from + 1, way);
    }
    outline
}

/// A point to which holes have been joined comes several times in the outline. The way to the next
/// one must leave between the sides that enclose it there; from any other visit it would cross
/// over to the outside, and triangles would lie on each other.
fn facing(
    outline: &[u32],
    from: usize,
    hole: &[u32],
    to: usize,
    place: &impl Fn(u32) -> DVec2,
) -> usize {
    let point = outline[from];
    let here = place(point);
    // A hole that touches the outline in this point has no way to it, but it goes on somewhere.
    let ahead = [to, (to + 1) % hole.len()].map(|at| place(hole[at]) - here);
    let Some(way) = ahead.into_iter().find(|way| *way != DVec2::ZERO) else {
        return from;
    };
    let count = outline.len();
    let encloses = |&at: &usize| {
        let to_neighbour = |step: usize| place(outline[(at + step) % count]) - here;
        let (next, before) = (to_neighbour(1), to_neighbour(count - 1));
        // Counter-clockwise from the side that leaves; the whole turn at the end of a line.
        let turn = |way: DVec2| (way.to_angle() - next.to_angle()).rem_euclid(TAU);
        let open = turn(before);
        turn(way) < if open > 0.0 { open } else { TAU }
    };
    let mut visits = (0..count).filter(|&at| outline[at] == point);
    visits.find(encloses).unwrap_or(from)
}

/// The box around a ring.
struct Flat {
    min: DVec2,
    max: DVec2,
}

impl Flat {
    fn around(ring: &[u32], place: &impl Fn(u32) -> DVec2) -> Self {
        let places = || ring.iter().map(|&point| place(point));
        Self {
            min: places().fold(DVec2::INFINITY, DVec2::min),
            max: places().fold(DVec2::NEG_INFINITY, DVec2::max),
        }
    }

    /// 0 if they touch.
    fn distance_squared(&self, other: &Self) -> f64 {
        let apart = (self.min - other.max).max(other.min - self.max);
        apart.max(DVec2::ZERO).length_squared()
    }
}

/// From every point of an outline to every point of a hole: how long (squared), the number of the
/// hole, and the two positions.
fn ways_to<'a>(
    outline: &'a [u32],
    number: usize,
    hole: &'a [u32],
    place: &'a impl Fn(u32) -> DVec2,
) -> impl Iterator<Item = (f64, usize, usize, usize)> + 'a {
    let to_hole = hole.iter().enumerate();
    to_hole.flat_map(move |(to, &there)| {
        let from = outline.iter().enumerate();
        from.map(move |(from, &here)| {
            let away = place(here).distance_squared(place(there));
            (away, number, from, to)
        })
    })
}

/// Whether two lines cross between their ends. Lines that only touch do not.
pub(super) fn crosses([a, b]: [DVec2; 2], [c, d]: [DVec2; 2]) -> bool {
    let side = |from: DVec2, to: DVec2, point: DVec2| (to - from).perp_dot(point - from);
    let apart = |one: f64, other: f64| one * other < 0.0;
    apart(side(a, b, c), side(a, b, d)) && apart(side(c, d, a), side(c, d, b))
}
