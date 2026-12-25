//! How a row of edges goes on: end to end around a body (a loop), or side by side from quad to
//! quad like the rungs of a ladder (a ring).

use std::collections::HashSet;

use super::elements::Marks;
use super::sight::{ElementHit, Sight};
use super::topology::Topology;
use super::{ElementKind, Elements};
use crate::document::Document;
use crate::error::CoreError;
use crate::picking::Ray;

/// Edges that lie opposite each other in a row of quads.
pub(super) struct Ring {
    /// In order. All point to the same side of the row, except that a twisted ring (a Möbius
    /// strip) comes back the other way round.
    pub rungs: Vec<[u32; 2]>,
    /// The quads between them, in order. A row that crosses itself has one of them twice.
    pub faces: Vec<u32>,
    /// Whether the last quad leads back to the first rung.
    pub is_closed: bool,
}

impl Ring {
    /// Through an edge that exists. It has no faces if no quad is next to the edge, or if more
    /// than two faces meet there and nobody can say where the row goes on.
    pub fn through(topology: &Topology, start: [u32; 2]) -> Self {
        let mut ring = Self {
            rungs: vec![start],
            faces: vec![],
            is_closed: false,
        };
        let Some(first) = topology.edge_between(start[0], start[1]) else {
            return ring;
        };
        let sides = topology.sides(first);
        if sides.len() > 2 {
            return ring;
        }
        let mut before = vec![];
        for (way, &side) in sides.iter().enumerate() {
            let (mut side, mut ends) = (side, start);
            while let Some((across, next)) = opposite(topology, side, ends) {
                let face = topology.face(side);
                let edge = topology.edge(across);
                if way == 0 {
                    ring.faces.push(face);
                }
                if edge == first {
                    ring.is_closed = true;
                    return ring;
                }
                match way {
                    0 => ring.rungs.push(next),
                    _ => before.push((face, next)),
                }
                let [a, b] = *topology.sides(edge) else {
                    break;
                };
                (side, ends) = (if a == across { b } else { a }, next);
            }
        }
        before.reverse();
        let (faces, rungs): (Vec<_>, Vec<_>) = before.into_iter().unzip();
        ring.faces.splice(0..0, faces);
        ring.rungs.splice(0..0, rungs);
        ring
    }
}

/// The side opposite to one side of a quad, and which of its ends belong to `[a, b]`.
fn opposite(topology: &Topology, side: u32, [a, _]: [u32; 2]) -> Option<(u32, [u32; 2])> {
    if topology.corners(topology.face(side)).len() != 4 {
        return None;
    }
    let other = topology.next(topology.next(side));
    let ends = [other, topology.next(other)].map(|corner| topology.point(corner));
    let [near_second, near_first] = ends;
    Some(match topology.point(side) == a {
        true => (other, [near_first, near_second]),
        false => (other, [near_second, near_first]),
    })
}

/// All edges of the line that runs straight on through this one.
fn line_through(topology: &Topology, edge: u32) -> Vec<u32> {
    let mut seen = HashSet::from([edge]);
    let mut line = vec![edge];
    for end in topology.ends(edge) {
        let (mut edge, mut end) = (edge, end);
        while let Some(next) = straight_on(topology, edge, end)
            && seen.insert(next)
        {
            line.push(next);
            let [a, b] = topology.ends(next);
            (edge, end) = (next, if a == end { b } else { a });
        }
    }
    line
}

/// The edge that continues a line at one of its ends, if there is exactly one that does.
fn straight_on(topology: &Topology, edge: u32, end: u32) -> Option<u32> {
    let around = topology.edges_at(end);
    let only = |is_next: &dyn Fn(u32) -> bool| {
        let around = around.iter().copied();
        let mut found = around.filter(|&next| next != edge && is_next(next));
        let next = found.next()?;
        found.next().is_none().then_some(next)
    };
    let sides = topology.sides(edge);
    let count = sides.len();
    if count < 2 {
        // Along a rim, or along a wire.
        return only(&|next| topology.sides(next).len() == count);
    }
    if count > 2 || !around.iter().all(|&it| topology.sides(it).len() == 2) {
        return None;
    }
    let faces = [sides[0], sides[1]].map(|side| topology.face(side));
    let has_face = |next: u32, face: u32| {
        let mut sides = topology.sides(next).iter();
        sides.any(|&side| topology.face(side) == face)
    };
    match around.len() {
        // Straight across a crossing.
        4 => only(&|next| !faces.iter().any(|&face| has_face(next, face))),
        // Around the end of a round body: along the face that is no quad.
        3 => {
            let is_quad = |face: &u32| topology.corners(*face).len() == 4;
            let hub = match faces.each_ref().map(is_quad) {
                [true, false] => faces[1],
                [false, true] => faces[0],
                _ => return None,
            };
            only(&|next| has_face(next, hub))
        }
        _ => None,
    }
}

/// The selection with the lines that go on from its edges. For faces: the row of quads through
/// two selected neighbours.
pub(super) fn with_loops(
    marks: &Marks,
    kind: ElementKind,
    topology: &Topology,
) -> Result<Elements, CoreError> {
    if kind == ElementKind::Faces {
        return with_rings(marks, kind, topology);
    }
    let mut edges = HashSet::new();
    for edge in marks.edge_list() {
        if !edges.contains(&edge) {
            edges.extend(line_through(topology, edge));
        }
    }
    if edges.is_empty() {
        return Err(CoreError::NoLoop);
    }
    Ok(edges_as(kind, edges.into_iter(), topology))
}

/// The selection with the edges that lie side by side with its edges.
pub(super) fn with_rings(
    marks: &Marks,
    kind: ElementKind,
    topology: &Topology,
) -> Result<Elements, CoreError> {
    // Of faces, the edge between two selected neighbours says which way the row runs.
    let is_start = |&edge: &u32| match *topology.sides(edge) {
        _ if kind != ElementKind::Faces => true,
        [a, b] => [a, b]
            .iter()
            .all(|&side| marks.has_face(topology.face(side))),
        _ => false,
    };
    let starts = marks.edge_list().into_iter().filter(is_start);
    let (mut edges, mut faces) = (HashSet::new(), HashSet::new());
    for edge in starts {
        if edges.contains(&edge) {
            continue;
        }
        let ring = Ring::through(topology, topology.ends(edge));
        let rungs = ring.rungs.iter();
        edges.extend(rungs.filter_map(|&[a, b]| topology.edge_between(a, b)));
        faces.extend(ring.faces);
    }
    if edges.is_empty() {
        return Err(CoreError::NoLoop);
    }
    if kind != ElementKind::Faces {
        return Ok(edges_as(kind, edges.into_iter(), topology));
    }
    // The selected faces stay, also those that are no quads.
    faces.extend(marks.face_list());
    Ok(Elements::Faces(faces.into_iter().collect()).tidied())
}

/// Edges, or their ends.
fn edges_as(kind: ElementKind, edges: impl Iterator<Item = u32>, topology: &Topology) -> Elements {
    let ends = edges.map(|edge| topology.ends(edge));
    match kind {
        ElementKind::Points => Elements::Points(ends.flatten().collect()).tidied(),
        _ => Elements::Edges(ends.collect()).tidied(),
    }
}

impl Document {
    /// What a double click chooses: the line of edges or points that runs through the edge there,
    /// or the row of quads that crosses the edge nearest to it. The arguments are those of
    /// `element_query`.
    pub fn loop_query(
        &self,
        ray: Ray,
        kind: ElementKind,
        reach: f64,
        sight: Sight,
    ) -> Result<Option<ElementHit>, CoreError> {
        let meant = match kind {
            ElementKind::Faces => self.edge_meant(ray, reach, sight)?,
            _ => self.edge_within_reach(ray, reach, sight)?,
        };
        let Some(([a, b], place)) = meant else {
            return Ok(None);
        };
        let edit = self.editing()?;
        let mesh = self.mesh(self.object(edit.object)?.mesh)?;
        let topology = Topology::of(mesh);
        let elements = if kind == ElementKind::Faces {
            let mut faces = Ring::through(&topology, [a, b]).faces;
            if faces.is_empty() {
                let edge = topology.edge_between(a, b);
                let sides = edge.map_or(&[][..], |edge| topology.sides(edge));
                faces.extend(sides.iter().map(|&side| topology.face(side)));
            }
            Elements::Faces(faces).tidied()
        } else {
            let edge = topology.edge_between(a, b);
            let line = edge.map_or(vec![], |edge| line_through(&topology, edge));
            edges_as(kind, line.into_iter(), &topology)
        };
        Ok((!elements.is_empty()).then(|| ElementHit {
            selected: self.all_marked(edit, &topology).has_all(&elements),
            leads: edit.elements.has_all(&elements),
            elements,
            place,
        }))
    }
}
