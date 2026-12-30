use std::collections::HashMap;

use glam::DVec3;

use super::draft::Draft;
use super::space::{area_normal, exact};
use super::{ElementKind, Outcome, Work};
use crate::error::CoreError;
use crate::mesh::FaceLook;

pub(super) const MAX_CUTS: u32 = 100;
/// A corner in the middle of a straight side bends by rounding errors only, and not alike on both
/// sides of a mirror. As a part of the area of the face.
const STRAIGHT: f64 = 1e-5;
/// New faces of one command. More would only fill the memory.
pub(super) const MAX_FACES: u64 = 4_000_000;

/// Cuts every selected edge into `cuts + 1` equal parts and the selected faces into a grid that
/// fits. Faces next to them only get more corners.
pub(crate) fn subdivide(work: &Work, cuts: u32) -> Result<Outcome, CoreError> {
    let (topology, marks) = (work.topology, &work.marks);
    if !(1..=MAX_CUTS).contains(&cuts) {
        return Err(CoreError::CutsOutOfRange { max: MAX_CUTS });
    }
    let edges = marks.edge_list();
    if edges.is_empty() {
        return Err(CoreError::NeedsEdges);
    }
    let parts = u64::from(cuts + 1);
    let corners = marks.face_list().into_iter();
    let corners = corners.map(|face| topology.corners(face).len() as u64);
    if corners.sum::<u64>() * parts * parts / 3 > MAX_FACES {
        return Err(CoreError::TooManyFaces);
    }

    let mut cutter = Cutter {
        work,
        draft: Draft::new(topology),
        cuts: cuts as usize,
        points_on: HashMap::new(),
    };
    for &edge in &edges {
        cutter.cut(edge, cuts + 1);
    }

    let mut new_faces = vec![];
    let mut new_edges = vec![];
    for face in 0..topology.mesh.face_count() as u32 {
        let first = cutter.draft.face_count();
        cutter.cut_face(face);
        if marks.has_face(face) {
            new_faces.extend(first..cutter.draft.face_count());
        }
    }
    for &edge in &edges {
        let [a, b] = topology.ends(edge);
        let line: Vec<_> = std::iter::once(a)
            .chain(cutter.points_on[&edge].iter().copied())
            .chain([b])
            .collect();
        let pieces = line.windows(2).map(|pair| [pair[0], pair[1]]);
        new_edges.extend(pieces.clone());
        if topology.sides(edge).is_empty() {
            pieces.for_each(|[a, b]| cutter.draft.add_edge(a, b));
        }
    }
    for &[a, b] in topology.mesh.loose_edges() {
        let edge = topology.edge_between(a, b);
        if edge.is_some_and(|edge| !marks.has_edge(edge)) {
            cutter.draft.add_edge(a, b);
        }
    }
    let finished = cutter.draft.finish()?;
    if new_faces.is_empty() {
        return Ok(Outcome::with_edges(finished, &new_edges, work.kind));
    }
    if work.kind == ElementKind::Faces {
        return Ok(Outcome::with_faces(finished.mesh, new_faces, work.kind));
    }
    let mut whole = Outcome::with_faces(finished.mesh.clone(), new_faces, work.kind);
    let lines = Outcome::with_edges(finished, &new_edges, work.kind);
    whole.elements = whole
        .elements
        .combined(lines.elements, super::SelectHow::Add);
    Ok(whole)
}

pub(super) struct Cutter<'a> {
    pub work: &'a Work<'a>,
    pub draft: Draft<'a>,
    pub cuts: usize,
    /// From the lower end of the edge to the higher one.
    pub points_on: HashMap<u32, Vec<u32>>,
}

impl Cutter<'_> {
    /// Into so many equal parts.
    pub fn cut(&mut self, edge: u32, parts: u32) {
        let ends = self.work.topology.ends(edge);
        let [a, b] = ends.map(|point| self.place(point));
        let points = (1..parts).map(|step| {
            let place = a.lerp(b, f64::from(step) / f64::from(parts));
            self.draft.add_point_on(ends, place.as_vec3().into())
        });
        let points = points.collect();
        self.points_on.insert(edge, points);
    }

    /// The points along the side that begins at this corner, with both ends.
    pub fn side(&self, corner: u32) -> Vec<u32> {
        let topology = self.work.topology;
        let edge = topology.edge(corner);
        let mut side = vec![topology.point(corner)];
        if let Some(points) = self.points_on.get(&edge) {
            match topology.ends(edge)[0] == side[0] {
                true => side.extend(points),
                false => side.extend(points.iter().rev()),
            }
        }
        side.push(topology.point(topology.next(corner)));
        side
    }

    fn cut_face(&mut self, face: u32) {
        let topology = self.work.topology;
        let is_cut = |corner| self.work.marks.has_edge(topology.edge(corner));
        if !topology.corners(face).any(is_cut) {
            self.draft.keep_face(face);
            return;
        }
        let look = self.look(face);
        let sides: Vec<_> = topology.corners(face).map(|c| self.side(c)).collect();
        let cut: Vec<_> = sides.iter().map(|side| side.len() > 2).collect();
        let bends_outwards = self.bends_outwards(face);
        let (marked, is_whole) = (self.work.marks.has_face(face), !cut.contains(&false));
        match &sides[..] {
            [a, b, c, d] if marked && is_whole && bends_outwards => {
                self.grid([a, b, c, d], face);
            }
            [a, b, c] if marked && is_whole => self.triangle([a, b, c], face),
            _ if marked && is_whole && bends_outwards => self.star(&sides, face),
            // Straight across, but not where only the neighbours were meant.
            [a, b, c, d] if self.work.kind != ElementKind::Faces && bends_outwards => match cut[..]
            {
                [true, false, true, false] => self.strips(a, c, look),
                [false, true, false, true] => self.strips(b, d, look),
                _ => self.outline(&sides, look),
            },
            _ => self.outline(&sides, look),
        }
    }

    /// The same face with more corners.
    pub fn outline(&mut self, sides: &[Vec<u32>], look: FaceLook) {
        let corners = sides.iter().flat_map(|side| &side[..side.len() - 1]);
        let corners: Vec<_> = corners.copied().collect();
        self.draft.push(&corners, look);
    }

    /// Between two opposite sides of a quad.
    fn strips(&mut self, first: &[u32], second: &[u32], look: FaceLook) {
        let across: Vec<_> = second.iter().rev().copied().collect();
        for (a, b) in first.windows(2).zip(across.windows(2)) {
            self.draft.push(&[a[0], a[1], b[1], b[0]], look);
        }
    }

    pub fn place(&self, point: u32) -> DVec3 {
        exact(self.draft.point(point))
    }

    pub fn look(&self, face: u32) -> FaceLook {
        self.work.topology.mesh.face_look(face as usize)
    }

    /// Opposite sides have as many points.
    pub fn grid(&mut self, [a, b, c, d]: [&[u32]; 4], face: u32) {
        let look = self.look(face);
        let (count, rows) = (a.len() - 1, b.len() - 1);
        let corners = [a[0], a[count], c[0], c[count]].map(|point| self.place(point));
        let mut before = a.to_vec();
        for row in 1..=rows {
            let along = row as f64 / rows as f64;
            let line: Vec<_> = if row == rows {
                c.iter().rev().copied().collect()
            } else {
                let left = corners[0].lerp(corners[3], along);
                let right = corners[1].lerp(corners[2], along);
                let inside = (1..count).map(|column| {
                    let place = left.lerp(right, column as f64 / count as f64);
                    self.draft.add_point_in(face, place.as_vec3().into())
                });
                let inside: Vec<_> = inside.collect();
                let ends = (d[rows - row], b[row]);
                [&[ends.0], &inside[..], &[ends.1]].concat()
            };
            for (low, high) in before.windows(2).zip(line.windows(2)) {
                self.draft.push(&[low[0], low[1], high[1], high[0]], look);
            }
            before = line;
        }
    }

    /// All sides have as many points.
    pub fn triangle(&mut self, [a, b, c]: [&[u32]; 3], face: u32) {
        let look = self.look(face);
        let count = a.len() - 1;
        let corners = [a[0], b[0], c[0]].map(|point| self.place(point));
        let mut before = a.to_vec();
        for row in 1..=count {
            let along = row as f64 / count as f64;
            let left = corners[0].lerp(corners[2], along);
            let right = corners[1].lerp(corners[2], along);
            let cells = count - row;
            let line: Vec<_> = (0..=cells)
                .map(|column| {
                    if column == 0 {
                        c[count - row]
                    } else if column == cells {
                        b[row]
                    } else {
                        let place = left.lerp(right, column as f64 / cells as f64);
                        self.draft.add_point_in(face, place.as_vec3().into())
                    }
                })
                .collect();
            for column in 0..before.len() - 1 {
                let (low, next) = (before[column], before[column + 1]);
                self.draft.push(&[low, next, line[column]], look);
                if let Some(&beyond) = line.get(column + 1) {
                    self.draft.push(&[next, beyond, line[column]], look);
                }
            }
            before = line;
        }
    }

    /// A face with more than four corners, from a point in its middle: a grid at every corner if
    /// the sides have a middle point, otherwise a triangle at every side.
    fn star(&mut self, sides: &[Vec<u32>], face: u32) {
        let corners = sides.iter().map(|side| self.place(side[0]));
        let middle = corners.sum::<DVec3>() / sides.len() as f64;
        let centre = self.draft.add_point_in(face, middle.as_vec3().into());
        let half = self.cuts.div_ceil(2);
        let is_halved = self.cuts % 2 == 1;
        let spokes: Vec<Vec<u32>> = sides
            .iter()
            .map(|side| {
                let (start, count) = match is_halved {
                    true => (side[half], half),
                    false => (side[0], self.cuts + 1),
                };
                let from = self.place(start);
                let inside = (1..count).map(|step| {
                    let place = from.lerp(middle, step as f64 / count as f64);
                    self.draft.add_point_in(face, place.as_vec3().into())
                });
                let inside: Vec<_> = inside.collect();
                [&[start], &inside[..], &[centre]].concat()
            })
            .collect();
        let back = |line: &[u32]| line.iter().rev().copied().collect::<Vec<_>>();
        for (number, side) in sides.iter().enumerate() {
            if is_halved {
                let before = (number + sides.len() - 1) % sides.len();
                let arrives = &sides[before][half..];
                self.grid(
                    [
                        arrives,
                        &side[..=half],
                        &spokes[number],
                        &back(&spokes[before]),
                    ],
                    face,
                );
            } else {
                let next = (number + 1) % sides.len();
                self.triangle([side, &spokes[next], &back(&spokes[number])], face);
            }
        }
    }

    fn bends_outwards(&self, face: u32) -> bool {
        let corners = self.work.topology.points(face).iter();
        bends_outwards(&corners.map(|&point| self.place(point)).collect::<Vec<_>>())
    }
}

/// Whether no corner of a face bends inwards; only then does everything stay inside the outline.
pub(super) fn bends_outwards(corners: &[DVec3]) -> bool {
    let normal = area_normal(corners);
    let next = corners.iter().cycle().skip(1);
    let previous = corners.iter().cycle().skip(corners.len().saturating_sub(1));
    let around = corners.iter().zip(next).zip(previous);
    let mut bends = around.map(|((here, next), previous)| (*here - previous).cross(next - *here));
    bends.all(|bend| bend.dot(normal) >= -STRAIGHT * normal.length_squared())
}
