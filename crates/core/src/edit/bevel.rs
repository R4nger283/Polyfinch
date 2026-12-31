//! Takes the sharpness off edges: a flat or a round strip of new faces in place of each one.
//!
//! Around every point the faces form a fan. Where a selected edge ends, the whole corner is cut
//! off: every other edge of the fan gets a new point a little way along it, every face between
//! two selected edges one inside it, and what is left open in the middle is closed with a patch.
//! All new points move in a straight line as the width grows. That makes the largest width that
//! fits easy to find.

use std::collections::HashMap;

use glam::{DMat3, DVec3, DVec4, Vec4Swizzles};

use super::draft::Draft;
use super::elements::{Elements, Marks};
use super::space::{area_normal, exact};
use super::subdivide::MAX_FACES;
use super::topology::Topology;
use super::{ElementKind, Outcome, Work};
use crate::document::Document;
use crate::error::CoreError;
use crate::mesh::{EdgeMark, FaceLook, MeshData};

pub(crate) const MAX_SEGMENTS: u32 = 32;

/// In metres.
const MIN_WIDTH: f64 = 1e-6;
/// What `f32` cannot tell apart any more, as a part of the distance from the origin.
const ROUNDING: f64 = 4.0 * f32::EPSILON as f64;

/// Sine of the angle up to which the rim may end on the neighbouring edge although that edge
/// leads away from the selected one. Beyond that it would end far from the corner.
const LEAST_LEAN: f64 = 0.4;

/// `width` is how far the rims of the strips lie from the old edges, `segments` how many faces
/// lie side by side in a strip.
pub(crate) fn bevel(work: &Work, width: f32, segments: u32) -> Result<Outcome, CoreError> {
    if !(1..=MAX_SEGMENTS).contains(&segments) {
        return Err(CoreError::SegmentsOutOfRange { max: MAX_SEGMENTS });
    }
    if !width.is_finite() {
        return Err(CoreError::ObjectOutOfRange);
    }
    let edges = edges_to_round(work)?;
    let parts = u64::from(segments);
    let ends = 2 * (parts / 2 + 1) * (parts / 2 + 1);
    if edges.len() as u64 * (parts + ends) > MAX_FACES {
        return Err(CoreError::TooManyFaces);
    }
    let plan = Plan::of(work, &edges, segments as usize);
    let (room, least) = (plan.room(), least_width(work, &edges, segments));
    // First what fits: the window never asks for more than that, and it says nothing about a
    // width with which nothing changes, because every drag begins with one.
    if room < least {
        return Err(CoreError::CannotBevel);
    }
    let width = f64::from(width);
    if width < least {
        return Err(CoreError::NothingChanges);
    }
    plan.build(width.min(room), &edges)
}

/// Rounds every edge of a mesh at which the surface bends by more than `angle`, in radians, as it
/// is seen in an object that is stretched by `scale`.
pub(crate) fn round_edges(
    mesh: &MeshData,
    scale: [f32; 3],
    width: f32,
    segments: u32,
    angle: f32,
) -> Result<MeshData, CoreError> {
    let topology = Topology::of(mesh);
    // What is new comes back as a list of faces.
    let mut work = Work::on_all(&topology, scale, &Elements::none(ElementKind::Edges));
    let normals = work.face_normals();
    let normals: Vec<_> = normals.iter().map(|it| it.normalize_or_zero()).collect();
    let most = f64::from(angle).cos();
    let bends = |edge: &u32| {
        let Some(sides) = topology.joined_sides(*edge) else {
            return false;
        };
        let [a, b] = sides.map(|side| normals[topology.face(side) as usize]);
        // One without an area has no side to which it looks.
        a != DVec3::ZERO && b != DVec3::ZERO && a.dot(b) < most - 1e-6
    };
    let edges = (0..topology.edge_count() as u32).filter(bends);
    let edges = edges.map(|edge| topology.ends(edge)).collect::<Vec<_>>();
    if edges.is_empty() {
        return Err(CoreError::CannotBevel);
    }
    work.marks = Marks::new(&Elements::Edges(edges), &topology);
    let Outcome { mesh, elements } = bevel(&work, width, segments)?;
    let (Elements::Faces(new), true) = (elements, segments > 1) else {
        return Ok(mesh);
    };
    // Round strips look round, also between flat faces.
    let mut smooth: Vec<_> = (0..mesh.face_count())
        .map(|it| mesh.is_smooth(it))
        .collect();
    for face in new {
        smooth[face as usize] = true;
    }
    Ok(mesh.with_smooth(smooth)?)
}

fn edges_to_round(work: &Work) -> Result<Vec<u32>, CoreError> {
    let marked = work.marks.edge_list();
    if marked.is_empty() {
        return Err(CoreError::NeedsEdges);
    }
    // Only between two faces that agree on where outside is there something to round.
    let can_be_round = |edge: &u32| work.topology.joined_sides(*edge).is_some();
    let edges: Vec<u32> = marked.into_iter().filter(can_be_round).collect();
    match edges.is_empty() {
        true => Err(CoreError::CannotBevel),
        false => Ok(edges),
    }
}

/// With less the new points would lie on each other after rounding, and faces between them would
/// have no area. That happens to a millimetre a few kilometres away from the object's origin.
fn least_width(work: &Work, edges: &[u32], segments: u32) -> f64 {
    // Rounding happens in the object's own space.
    let factors = DVec3::AXES.map(|axis| work.space.shift_out(axis).length());
    let ends = edges.iter().flat_map(|&edge| work.topology.ends(edge));
    let far = ends.map(|point| {
        let place = exact(work.topology.mesh.points()[point as usize]);
        (place * DVec3::from_array(factors)).abs().max_element()
    });
    let far = far.fold(0.0, f64::max);
    MIN_WIDTH.max(far * ROUNDING * f64::from(segments))
}

impl Document {
    /// The largest width that fits when what is selected is rounded, in metres. `None` if there
    /// is nothing to round.
    pub fn bevel_room(&self) -> Result<Option<f32>, CoreError> {
        let edit = self.editing()?;
        let topology = Topology::of(self.mesh(self.object(edit.object)?.mesh)?);
        let work = self.work(edit, &topology)?;
        let Ok(edges) = edges_to_round(&work) else {
            return Ok(None);
        };
        // How many faces lie in a strip makes no difference to it. With many of them it can still
        // be too small for `f32`; then the command says so.
        let room = Plan::of(&work, &edges, 1).room();
        let fits = room.is_finite() && room >= least_width(&work, &edges, 1);
        Ok(fits.then_some(room as f32))
    }
}

/// The corners at one point that hang together through shared edges, counter-clockwise when seen
/// from outside.
struct Fan {
    corners: Vec<u32>,
    /// Goes all the way around.
    is_closed: bool,
}

impl Fan {
    fn around(topology: &Topology, start: u32) -> Self {
        let other = |side: u32| {
            let [a, b] = topology.joined_sides(topology.edge(side))?;
            Some(if a == side { b } else { a })
        };
        let clockwise = |corner: u32| other(corner).map(|side| topology.next(side));
        let onwards = |corner: u32| other(topology.previous(corner));
        let mut first = start;
        let mut is_closed = false;
        while let Some(corner) = clockwise(first) {
            first = corner;
            if first == start {
                is_closed = true;
                break;
            }
        }
        let mut corners = vec![first];
        let mut last = first;
        while let Some(corner) = onwards(last).filter(|&corner| corner != first) {
            corners.push(corner);
            last = corner;
        }
        Self { corners, is_closed }
    }
}

/// A point of the new mesh.
struct Spot {
    /// The point of the old mesh that it comes from.
    from: u32,
    /// Where it goes from there for every metre of width, in the world. `None`: it is the old
    /// point, which others still need.
    way: Option<DVec3>,
}

/// An edge that leads away from the point in the middle of a fan.
struct Spoke {
    edge: u32,
    along: DVec3,
    is_chosen: bool,
    /// Faces outside the fan use it too, so that nothing may move along it.
    is_fixed: bool,
}

struct Plan<'a> {
    work: &'a Work<'a>,
    chosen: Vec<bool>,
    /// Faces with a corner that changes; all others stay as they are.
    is_cut: Vec<bool>,
    segments: usize,
    spots: Vec<Spot>,
    /// What becomes of a corner, in the order of its face.
    corners: HashMap<u32, Vec<u32>>,
    /// The end of a strip by edge and point, counter-clockwise around the point.
    ends: HashMap<[u32; 2], Vec<u32>>,
    patches: Vec<(Vec<u32>, FaceLook)>,
}

impl<'a> Plan<'a> {
    /// Everything about the new faces but how far they reach.
    fn of(work: &'a Work<'a>, edges: &[u32], segments: usize) -> Self {
        let topology = work.topology;
        let mut chosen = vec![false; topology.edge_count()];
        for &edge in edges {
            chosen[edge as usize] = true;
        }
        let mut plan = Self {
            work,
            chosen,
            is_cut: vec![false; topology.mesh.face_count()],
            segments,
            spots: vec![],
            corners: HashMap::new(),
            ends: HashMap::new(),
            patches: vec![],
        };
        let mut seen = vec![false; topology.mesh.corner_count()];
        for &edge in edges {
            for &corner in topology.sides(edge) {
                if !seen[corner as usize] {
                    let fan = Fan::around(topology, corner);
                    for &corner in &fan.corners {
                        seen[corner as usize] = true;
                    }
                    plan.cut_corner(&fan);
                }
            }
        }
        plan
    }

    fn add(&mut self, from: u32, way: DVec3) -> u32 {
        self.spots.push(Spot {
            from,
            way: Some(way),
        });
        self.spots.len() as u32 - 1
    }

    fn way(&self, spot: u32) -> DVec3 {
        self.spots[spot as usize].way.unwrap_or_default()
    }

    /// One more than the corners if the fan is open.
    fn spokes(&self, fan: &Fan) -> Vec<Spoke> {
        let topology = self.work.topology;
        let Some((&first, &last)) = fan.corners.first().zip(fan.corners.last()) else {
            return vec![];
        };
        let middle = self.work.place(topology.point(first));
        let spoke = |side: u32, far: u32, is_last: bool| {
            let edge = topology.edge(side);
            let is_end = !fan.is_closed && (is_last || side == first);
            Spoke {
                edge,
                along: (self.work.place(topology.point(far)) - middle).normalize_or_zero(),
                is_chosen: self.chosen[edge as usize],
                is_fixed: is_end && topology.sides(edge).len() > 1,
            }
        };
        let corners = fan.corners.iter();
        let mut spokes: Vec<_> = corners
            .map(|&corner| spoke(corner, topology.next(corner), false))
            .collect();
        if !fan.is_closed {
            let side = topology.previous(last);
            spokes.push(spoke(side, side, true));
        }
        spokes
    }

    /// Finds the new points around one point and the faces that close the gap between them.
    fn cut_corner(&mut self, fan: &Fan) {
        let topology = self.work.topology;
        let Some(&first) = fan.corners.first() else {
            return;
        };
        let point = topology.point(first);
        let spokes = self.spokes(fan);
        let count = fan.corners.len();
        let after = |index: usize| (index + 1) % spokes.len();
        let normals: Vec<DVec3> = fan
            .corners
            .iter()
            .map(|&corner| {
                let normal = self.work.face_normal(topology.face(corner));
                normal.normalize_or_zero()
            })
            .collect();

        // How far the edges that stay carry the new points; an edge between two selected ones is
        // asked from both sides.
        let mut reach: Vec<Vec<f64>> = spokes.iter().map(|_| vec![]).collect();
        let mut inner: Vec<Option<DVec3>> = vec![None; count];
        // Two faces with two edges: without a point in each face the strip would have no width.
        let is_thin = fan.is_closed && count == 2;
        for (index, &normal) in normals.iter().enumerate() {
            let (a, b) = (&spokes[index], &spokes[after(index)]);
            let (from_a, from_b) = (normal.cross(a.along), b.along.cross(normal));
            let (edge, other, inwards, place) = match (a.is_chosen, b.is_chosen) {
                (true, true) => {
                    // At a very sharp corner the exact point lies far inside.
                    let lean = (1.0 + from_a.dot(from_b)).max(0.1);
                    inner[index] = Some((from_a + from_b) / lean);
                    continue;
                }
                (true, false) => (a, b, from_a, after(index)),
                (false, true) => (b, a, from_b, index),
                (false, false) => continue,
            };
            let lean = other.along.dot(inwards);
            let is_sharp = edge.along.dot(other.along) > 0.0;
            // In a flat face `lean` is the sine of the corner. Where a face folds it is much less,
            // because the face has one normal for both sides of the fold; and at a straight corner
            // the two edges cancel each other out. Then only rounding would say where between lies.
            let both = edge.along + other.along;
            let sine = edge.along.cross(other.along).length();
            let is_clear = lean.abs() > sine / 2.0 && both.length() > 1e-3;
            let is_inside = lean > 0.0 && is_clear;
            if !is_thin && !other.is_fixed && (lean >= LEAST_LEAN || (is_sharp && is_inside)) {
                reach[place].push(1.0 / lean.max(0.05));
                continue;
            }
            inner[index] = Some(if is_inside {
                // Between the two, so that it lies on neither.
                let half = both.normalize_or_zero();
                half / half.dot(inwards).max(0.05)
            } else {
                inwards
            });
            if is_sharp && lean < 0.0 && is_clear {
                // A notch so narrow that a point on its other side would lie beyond the strip.
                reach[place].push(0.0);
            }
        }

        let mut stays = None;
        let mut on_spoke: Vec<u32> = Vec::with_capacity(spokes.len());
        for (spoke, reach) in spokes.iter().zip(&reach) {
            on_spoke.push(if spoke.is_chosen {
                u32::MAX
            } else if spoke.is_fixed {
                *stays.get_or_insert_with(|| {
                    self.spots.push(Spot {
                        from: point,
                        way: None,
                    });
                    self.spots.len() as u32 - 1
                })
            } else {
                let far = match reach.len() {
                    0 => 1.0,
                    asked => reach.iter().sum::<f64>() / asked as f64,
                };
                self.add(point, spoke.along * far)
            });
        }
        let mut cuts: Vec<Vec<u32>> = Vec::with_capacity(count);
        for (index, inner) in inner.into_iter().enumerate() {
            let mut cut = vec![];
            if !spokes[index].is_chosen {
                cut.push(on_spoke[index]);
            }
            if let Some(way) = inner {
                cut.push(self.add(point, way));
            }
            if !spokes[after(index)].is_chosen {
                cut.push(on_spoke[after(index)]);
            }
            cuts.push(cut);
        }

        // Once around the gap. A side is the end of a strip or a straight line.
        let mut knots: Vec<u32> = vec![];
        let mut sides: Vec<Option<usize>> = vec![];
        for (index, cut) in cuts.iter().enumerate() {
            let mut by = spokes[index].is_chosen.then_some(index);
            for &spot in cut {
                if knots.last() != Some(&spot) {
                    if !knots.is_empty() {
                        sides.push(by);
                    }
                    knots.push(spot);
                }
                by = None;
            }
        }
        if knots.len() > 1 && knots.first() == knots.last() {
            knots.pop();
        } else {
            sides.push((fan.is_closed && spokes[0].is_chosen).then_some(0));
        }

        let bend = |index: usize| {
            let before = normals[(index + count - 1) % count];
            match before == DVec3::ZERO || normals[index] == DVec3::ZERO {
                true => 0.0,
                false => before.angle_between(normals[index]),
            }
        };
        let bends: Vec<_> = sides.iter().map(|side| side.map(bend)).collect();
        let strips = bends.iter().flatten().count();
        let joint = knots.len() == 2 && strips == 2;
        let mean = bends.iter().flatten().sum::<f64>() / strips.max(1) as f64;
        let mut arcs: Vec<Option<(Arc, Vec<u32>)>> = vec![];
        for (index, (&side, &angle)) in sides.iter().zip(&bends).enumerate() {
            let (start, end) = (knots[index], knots[(index + 1) % knots.len()]);
            let Some((spoke, angle)) = side.zip(angle) else {
                arcs.push(None);
                continue;
            };
            let line = match (&arcs[..], joint) {
                // Two strips that go over into each other share the points between them.
                ([Some((arc, line))], true) => (arc.turned(), line.iter().rev().copied().collect()),
                _ => {
                    let (from, to) = (self.way(start), self.way(end));
                    let along = spokes[spoke].along;
                    let foot = f64::midpoint(from.dot(along), to.dot(along));
                    let arc = Arc {
                        from,
                        to,
                        // Several strips end around a corner, each cut off straight. One or two
                        // are cut at a slant if need be, through the old point.
                        tip: if strips > 1 && !joint {
                            along * foot
                        } else {
                            DVec3::ZERO
                        },
                        angle: if joint { mean } else { angle },
                    };
                    let mut line = vec![start];
                    for step in 1..self.segments {
                        let way = arc.at(step as f64 / self.segments as f64);
                        line.push(self.add(point, way));
                    }
                    line.push(end);
                    (arc, line)
                }
            };
            self.ends
                .insert([spokes[spoke].edge, point], line.1.clone());
            arcs.push(Some(line));
        }

        if let ([a, b], true, 1) = (&arcs[..], fan.is_closed, strips) {
            // One face lies across the end of the strip and takes over its outline.
            let straight = usize::from(a.is_some());
            let start = knots[straight];
            let line = a.as_ref().or(b.as_ref()).map(|(_, line)| line);
            let cut = cuts.iter_mut().find(|cut| cut.len() > 1 && cut[0] == start);
            if let Some((line, cut)) = line.zip(cut) {
                *cut = line.iter().rev().copied().collect();
            }
        } else if knots.len() > 2 {
            let faces = topology_faces(topology, &fan.corners);
            let look = FaceLook::between(faces.map(|face| topology.mesh.face_look(face as usize)));
            self.close(point, &knots, arcs, look);
        }
        for (&corner, mut cut) in fan.corners.iter().zip(cuts) {
            // Faces run clockwise around their corners.
            cut.reverse();
            self.corners.insert(corner, cut);
            self.is_cut[topology.face(corner) as usize] = true;
        }
    }

    /// Closes the gap that is left around a point.
    fn close(
        &mut self,
        point: u32,
        knots: &[u32],
        arcs: Vec<Option<(Arc, Vec<u32>)>>,
        look: FaceLook,
    ) {
        let strips = arcs.iter().flatten().count();
        if strips == knots.len() {
            let (arcs, lines): (Vec<_>, Vec<_>) = arcs.into_iter().flatten().unzip();
            self.dome(point, &Dome::over(arcs), &lines, look);
            return;
        }
        let mut outline = vec![];
        for (index, &knot) in knots.iter().enumerate() {
            match &arcs[index] {
                Some((_, line)) => outline.extend_from_slice(&line[..line.len() - 1]),
                None => outline.push(knot),
            }
        }
        if self.segments == 1 || self.is_flat(&outline) {
            self.patches.push((outline, look));
            return;
        }
        // Not flat: triangles around the point across from the only strip, or around the middle.
        let across = arcs.iter().position(Option::is_some);
        let hub = match across {
            Some(strip) if strips == 1 && knots.len() == 3 => knots[(strip + 2) % 3],
            _ => {
                let halves = arcs.iter().flatten().map(|(arc, _)| arc.at(0.5));
                let ways = knots.iter().map(|&knot| self.way(knot)).chain(halves);
                let (sum, count) =
                    ways.fold((DVec3::ZERO, 0.0), |(sum, n), way| (sum + way, n + 1.0));
                self.add(point, sum / count)
            }
        };
        for (index, &spot) in outline.iter().enumerate() {
            let next = outline[(index + 1) % outline.len()];
            if spot != hub && next != hub {
                self.patches.push((vec![hub, spot, next], look));
            }
        }
    }

    fn is_flat(&self, outline: &[u32]) -> bool {
        let ways: Vec<_> = outline.iter().map(|&spot| self.way(spot)).collect();
        let normal = area_normal(&ways).normalize_or_zero();
        let is_near = |way: &DVec3| (*way - ways[0]).dot(normal).abs() < 1e-4;
        ways.iter().all(is_near)
    }

    /// A patch between the ends of three or more strips, out of faces with four corners. Every
    /// knot has a square grid; with an odd number of segments there are rows between the grids
    /// and one face in the middle.
    fn dome(&mut self, point: u32, dome: &Dome, lines: &[Vec<u32>], look: FaceLook) {
        let (count, all) = (lines.len(), self.segments);
        let half = all / 2;
        let is_even = all.is_multiple_of(2);
        let before = |index: usize| (index + count - 1) % count;
        let share = |step: usize| 2.0 * step as f64 / all as f64;
        // From the middle of each strip to the middle of the patch.
        let middle = is_even.then(|| self.add(point, dome.at(0, 1.0, 1.0)));
        let ribs: Vec<Vec<u32>> = (0..count)
            .map(|index| {
                let steps = 1..if is_even { half } else { 0 };
                let new: Vec<_> = steps
                    .map(|step| self.add(point, dome.at(index, 1.0, share(step))))
                    .collect();
                [vec![lines[index][half]], new, middle.into_iter().collect()].concat()
            })
            .collect();
        let mut grids: Vec<Vec<Vec<u32>>> = Vec::with_capacity(count);
        for index in 0..count {
            let mut grid = vec![vec![0; half + 1]; half + 1];
            for (a, row) in grid.iter_mut().enumerate() {
                for (b, place) in row.iter_mut().enumerate() {
                    *place = if b == 0 {
                        lines[index][a]
                    } else if a == 0 {
                        lines[before(index)][all - b]
                    } else if is_even && a == half {
                        ribs[index][b]
                    } else if is_even && b == half {
                        ribs[before(index)][a]
                    } else {
                        self.add(point, dome.at(index, share(a), share(b)))
                    };
                }
            }
            grids.push(grid);
        }
        for (index, grid) in grids.iter().enumerate() {
            for a in 0..half {
                for b in 0..half {
                    let face = [
                        grid[a][b],
                        grid[a + 1][b],
                        grid[a + 1][b + 1],
                        grid[a][b + 1],
                    ];
                    self.patches.push((face.to_vec(), look));
                }
            }
            if !is_even {
                let next = &grids[(index + 1) % count];
                for step in 0..half {
                    let face = [
                        grid[half][step],
                        next[step][half],
                        next[step + 1][half],
                        grid[half][step + 1],
                    ];
                    self.patches.push((face.to_vec(), look));
                }
            }
        }
        if !is_even {
            let face = grids.iter().map(|grid| grid[half][half]).collect();
            self.patches.push((face, look));
        }
    }

    /// The first and the last way at a corner, in the order of its face.
    fn ways_at(&self, corner: u32) -> [DVec3; 2] {
        let cut = self.corners.get(&corner);
        let ends = cut.and_then(|cut| Some([*cut.first()?, *cut.last()?]));
        ends.map_or([DVec3::ZERO; 2], |ends| ends.map(|spot| self.way(spot)))
    }

    /// The width at which a side has no length left or a strip arrives at a point across its
    /// face.
    fn room(&self) -> f64 {
        let topology = self.work.topology;
        let place = |corner: u32| self.work.place(topology.point(corner));
        let mut room = f64::INFINITY;
        for (face, _) in (0..).zip(&self.is_cut).filter(|(_, is_cut)| **is_cut) {
            let corners = topology.corners(face);
            let normal = self.work.face_normal(face).normalize_or_zero();
            for corner in corners.clone() {
                let next = topology.next(corner);
                let from = place(corner);
                let side = place(next) - from;
                let (length, along) = (side.length(), side.normalize_or_zero());
                let ([_, start], [end, _]) = (self.ways_at(corner), self.ways_at(next));
                let shrinks = (start - end).dot(along);
                if shrinks > 1e-9 && length > 0.0 {
                    room = room.min(length / shrinks);
                }
                if !self.chosen[topology.edge(corner) as usize] {
                    continue;
                }
                let inwards = normal.cross(along);
                let speed = start.dot(inwards).max(end.dot(inwards));
                for other in corners.clone().filter(|&it| it != corner && it != next) {
                    let way = place(other) - from;
                    let (height, beside) = (way.dot(inwards), way.dot(along));
                    if height < 1e-5 * length || !(0.0..=length).contains(&beside) {
                        continue;
                    }
                    let flees = self.ways_at(other).map(|way| way.dot(inwards));
                    let closes = speed - flees[0].min(flees[1]);
                    if closes > 1e-9 {
                        room = room.min(height / closes);
                    }
                }
            }
        }
        // Not all the way, so that no two points come to lie on each other.
        room * 0.999
    }

    fn build(self, width: f64, edges: &[u32]) -> Result<Outcome, CoreError> {
        let Work {
            topology, space, ..
        } = *self.work;
        let mesh = topology.mesh;
        let mut draft = Draft::with_edges(topology);
        let points: Vec<u32> = self
            .spots
            .iter()
            .map(|spot| match spot.way {
                Some(way) => {
                    let from = mesh.points()[spot.from as usize];
                    draft.add_copy(spot.from, space.moved(from, way * width))
                }
                None => spot.from,
            })
            .collect();
        let point = |spot: &u32| points[*spot as usize];
        let is_seam = |corner: u32| {
            let [a, b] = topology.ends(topology.edge(corner));
            mesh.edge_mark(a, b).is_seam
        };
        // An edge that becomes round is no sharp one any more.
        for &edge in edges {
            draft.forget_mark(topology.ends(edge));
        }
        for (face, &is_cut) in (0..).zip(&self.is_cut) {
            if !is_cut {
                draft.keep_face(face);
                continue;
            }
            let mut outline = vec![];
            let around = topology.corners(face);
            let mut last = around.end - 1;
            for corner in around {
                let before = std::mem::replace(&mut last, corner);
                match self.corners.get(&corner) {
                    Some(cut) => {
                        // A seam that goes around this corner goes on along the end of the strip.
                        if cut.len() > 1 && is_seam(before) && is_seam(corner) {
                            for pair in cut.windows(2) {
                                let [a, b] = [&pair[0], &pair[1]].map(point);
                                draft.mark_new(a, b, EdgeMark::SEAM);
                            }
                        }
                        outline.extend(cut.iter().map(point));
                    }
                    None => outline.push(topology.point(corner)),
                }
            }
            draft.push(&outline, mesh.face_look(face as usize));
        }
        let first_new = draft.face_count();
        for &edge in edges {
            let Some(sides) = topology.joined_sides(edge) else {
                continue;
            };
            let look =
                FaceLook::between(sides.map(|side| mesh.face_look(topology.face(side) as usize)));
            let ends = sides.map(|side| self.ends.get(&[edge, topology.point(side)]));
            let [Some(near), Some(far)] = ends else {
                continue;
            };
            // A seam runs on both sides of the strip, so what it kept apart stays apart.
            let [a, b] = topology.ends(edge);
            if mesh.edge_mark(a, b).is_seam {
                for (near, far) in [(near.first(), far.last()), (near.last(), far.first())] {
                    if let (Some(near), Some(far)) = (near, far) {
                        draft.mark_new(point(near), point(far), EdgeMark::SEAM);
                    }
                }
            }
            for (near, far) in near.windows(2).zip(far.windows(2).rev()) {
                let face = [&near[1], &near[0], &far[1], &far[0]].map(point);
                draft.push(&face, look);
            }
        }
        for (outline, look) in &self.patches {
            let outline: Vec<_> = outline.iter().map(point).collect();
            draft.push(&outline, *look);
        }
        let new = (first_new..draft.face_count()).collect();
        Ok(Outcome::with_faces(
            draft.finish()?.mesh,
            new,
            self.work.kind,
        ))
    }
}

fn topology_faces<'a>(
    topology: &'a Topology,
    corners: &'a [u32],
) -> impl Iterator<Item = u32> + 'a {
    corners.iter().map(|&corner| topology.face(corner))
}

/// The end of a strip: a part of a circle that touches both faces, seen at a slant if the strip
/// is cut off at one. All relative to the old point, for one metre of width.
#[derive(Clone, Copy)]
struct Arc {
    from: DVec3,
    to: DVec3,
    /// Where the lines meet that the arc touches at its ends.
    tip: DVec3,
    /// How much the surface turns at the old edge.
    angle: f64,
}

impl Arc {
    fn turned(self) -> Self {
        Self {
            from: self.to,
            to: self.from,
            ..self
        }
    }

    /// `share` 0 to 1.
    fn at(&self, share: f64) -> DVec3 {
        let (a, b) = arc_shares(self.angle, share);
        self.tip + (self.from - self.tip) * a + (self.to - self.tip) * b
    }
}

/// A point on the circle that touches two lines of length 1 at their ends, as multiples of both
/// lines. Slanting and stretching the lines does not change these numbers.
fn arc_shares(angle: f64, share: f64) -> (f64, f64) {
    let rest = 1.0 - share;
    // Without a bend it is a straight line, whatever the radius.
    if angle < 1e-3 {
        return (rest * rest, share * share);
    }
    // Faces folded flat onto each other have no such circle.
    let angle = angle.min(0.95 * std::f64::consts::PI);
    let ends = [rest, share].map(|part| (part * angle).sin() / angle.sin());
    let middle = (1.0 - ends[0] - ends[1]) / (1.0 - angle.cos());
    (middle + ends[0], middle + ends[1])
}

/// The shape of the patch where three or more strips meet: a part of a ball if the strips allow
/// it, otherwise a surface that is stretched between their ends (Coons patches).
struct Dome {
    arcs: Vec<Arc>,
    ball: Option<DVec3>,
    /// As in [`Dome::lifted`]. Kept, because hundreds of strips can meet at the tip of a cone.
    middle: DVec4,
}

impl Dome {
    fn over(arcs: Vec<Arc>) -> Self {
        let mut dome = Self {
            ball: ball_in(&arcs),
            arcs,
            middle: DVec4::ZERO,
        };
        let mean = |sum: DVec4| sum / dome.arcs.len() as f64;
        let halves = mean(dome.arcs.iter().map(|arc| dome.lifted(arc.at(0.5))).sum());
        dome.middle = match dome.ball {
            Some(_) => halves,
            None => halves * 2.0 - mean(dome.arcs.iter().map(|arc| dome.lifted(arc.from)).sum()),
        };
        dome
    }

    /// With how far it is from the middle of the ball.
    fn lifted(&self, way: DVec3) -> DVec4 {
        way.extend(self.ball.map_or(0.0, |ball| way.distance(ball)))
    }

    /// `u` runs along the arc that begins at this knot, `v` back along the one that ends there;
    /// 1 is the middle of the arc.
    fn at(&self, knot: usize, u: f64, v: f64) -> DVec3 {
        let far = |way: DVec3| self.lifted(way);
        let place = match &self.arcs[..] {
            [bottom, right, top, left] => {
                let (u, v) = (u / 2.0, v / 2.0);
                let (s, t) = match knot {
                    0 => (u, v),
                    1 => (1.0 - v, u),
                    2 => (1.0 - u, 1.0 - v),
                    _ => (v, 1.0 - u),
                };
                let ends = [bottom, right, top, left].map(|arc| far(arc.from));
                let flat = ends[0].lerp(ends[1], s).lerp(ends[3].lerp(ends[2], s), t);
                let across = far(bottom.at(s)).lerp(far(top.at(1.0 - s)), t);
                across + far(left.at(1.0 - t)).lerp(far(right.at(t)), s) - flat
            }
            arcs => {
                let count = arcs.len();
                let (next, last) = (&arcs[knot], &arcs[(knot + count - 1) % count]);
                let half = |arc: &Arc| far(arc.at(0.5));
                let (a, b, middle) = (half(next), half(last), self.middle);
                let across = far(next.at(u / 2.0)).lerp(b.lerp(middle, u), v);
                let back = far(last.at(1.0 - v / 2.0)).lerp(a.lerp(middle, v), u);
                across + back - far(next.from).lerp(a, u).lerp(b.lerp(middle, u), v)
            }
        };
        match self.ball {
            Some(ball) => ball + (place.xyz() - ball).normalize_or_zero() * place.w,
            None => place.xyz(),
        }
    }
}

/// The middle of the ball that the arcs lie on, as well as they allow. `None` if they bend in
/// different directions or not at all.
fn ball_in(arcs: &[Arc]) -> Option<DVec3> {
    let mut circles = vec![];
    for arc in arcs {
        let half = arc.at(0.5);
        let (a, b) = (arc.from - half, arc.to - half);
        let normal = a.cross(b);
        if normal.length() > 1e-3 * a.length() * b.length() {
            let middle = (b * a.length_squared() - a * b.length_squared()).cross(normal);
            let middle = half + middle / (2.0 * normal.length_squared());
            circles.push((middle, normal.normalize(), arc));
        }
    }
    if circles.is_empty() {
        return None;
    }
    // The place nearest to the axes of all circles; a small pull towards their middles decides
    // where the axes leave it open.
    let mean = circles.iter().map(|(middle, ..)| *middle).sum::<DVec3>() / circles.len() as f64;
    let mut pull = DMat3::IDENTITY * 1e-3;
    let mut sum = mean * 1e-3;
    for &(middle, axis, _) in &circles {
        let across =
            DMat3::IDENTITY - DMat3::from_cols(axis * axis.x, axis * axis.y, axis * axis.z);
        pull += across;
        sum += across * middle;
    }
    let ball = pull.inverse() * sum;
    let bends_out = circles.iter().all(|(_, _, arc)| {
        let chord = (arc.from + arc.to) / 2.0;
        (arc.at(0.5) - chord).dot(chord - ball) > 0.0
    });
    let looks: Vec<_> = arcs
        .iter()
        .flat_map(|arc| [arc.from, arc.at(0.5)])
        .map(|way| (way - ball).normalize_or_zero())
        .collect();
    let front = looks.iter().sum::<DVec3>().normalize_or_zero();
    let is_one_side = looks.iter().all(|look| look.dot(front) > 0.02);
    (ball.is_finite() && bends_out && is_one_side).then_some(ball)
}
