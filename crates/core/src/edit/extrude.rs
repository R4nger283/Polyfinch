use std::collections::VecDeque;

use glam::DVec3;
use serde::{Deserialize, Serialize};

use super::draft::Draft;
use super::region::{Fan, Regions};
use super::topology::Sets;
use super::{Outcome, Work};
use crate::error::CoreError;
use crate::mesh::FaceLook;

/// How faces are pulled out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum ExtrudeWay {
    /// Neighbouring faces as one piece, in the direction that the piece faces as a whole.
    #[default]
    Together,
    /// Neighbouring faces stay joined, but each moves where it faces itself: gives even
    /// thickness.
    EvenThickness,
    /// Every face on its own.
    Each,
}

/// Pulls the selected faces out. If no whole face is selected it pulls edges out to faces, and if
/// no edge is selected points to edges.
pub(crate) fn extrude(
    work: &Work,
    distance: f32,
    way: ExtrudeWay,
    direction: Option<[f32; 3]>,
) -> Result<Outcome, CoreError> {
    let distance = f64::from(distance);
    let direction = match direction {
        Some(direction) => {
            let direction = super::space::exact(direction).try_normalize();
            Some(direction.ok_or(CoreError::NothingChanges)?)
        }
        None => None,
    };
    if !distance.is_finite() {
        return Err(CoreError::ObjectOutOfRange);
    }
    if distance == 0.0 {
        return Err(CoreError::NothingChanges);
    }
    if work.marks.faces.contains(&true) {
        extrude_faces(work, distance, way, direction)
    } else if work.marks.edges.contains(&true) {
        extrude_edges(work, distance, direction)
    } else if work.marks.points.contains(&true) {
        extrude_points(work, distance, direction)
    } else {
        Err(CoreError::NoElements)
    }
}

fn extrude_faces(
    work: &Work,
    distance: f64,
    way: ExtrudeWay,
    direction: Option<DVec3>,
) -> Result<Outcome, CoreError> {
    let regions = Regions::new(work, way == ExtrudeWay::Each);
    let ways = regions.ways(way == ExtrudeWay::EvenThickness, direction);
    let ways: Vec<_> = ways.iter().map(|way| Some(way * distance)).collect();
    regions.lift(&ways, true)
}

impl Regions<'_> {
    /// For every fan how it moves when its faces are pulled out by 1.
    pub(super) fn ways(&self, even: bool, direction: Option<DVec3>) -> Vec<DVec3> {
        if let Some(direction) = direction {
            let fans = self.fans.iter();
            return fans
                .map(|fan| self.work.way_at(fan.point, direction))
                .collect();
        }
        let mut ways = self.even_ways();
        let numbers = 0..self.normals.len() as u32;
        let directions: Vec<_> = numbers.map(|region| self.direction(region)).collect();
        for (way, fan) in ways.iter_mut().zip(&self.fans) {
            if !even {
                *way = directions[fan.region as usize].unwrap_or(*way);
            }
            if *way == DVec3::ZERO {
                *way = self.work.upwards(fan.point, false);
            }
            let faces = fan.corners.iter();
            let faces: Vec<_> = faces.map(|&it| self.work.topology.face(it)).collect();
            if self.work.stays_in_mirror(fan.point, &faces) {
                *way = self.work.way_at(fan.point, *way);
            }
        }
        ways
    }
}

/// Where edges go when they are pulled out by 1, one way for every piece that hangs together. The
/// index is the point that `Sets` names the piece after.
fn edge_ways(work: &Work, edges: &[u32]) -> (Sets, Vec<DVec3>) {
    let topology = work.topology;
    let mut joined = Sets::new(topology.mesh.point_count());
    for &edge in edges {
        let [a, b] = topology.ends(edge);
        joined.join(a, b);
    }
    let mut sums = vec![(DVec3::ZERO, DVec3::ZERO, 0.0); topology.mesh.point_count()];
    for &edge in edges {
        let (outwards, normals, length) = &mut sums[joined.find(topology.ends(edge)[0]) as usize];
        for &side in topology.sides(edge) {
            let normal = work.face_normal(topology.face(side)).normalize_or_zero();
            *normals += normal;
            if topology.sides(edge).len() == 1 {
                let ends = [topology.next(side), side].map(|it| work.place(topology.point(it)));
                *outwards += (ends[0] - ends[1]).cross(normal);
                *length += ends[0].distance(ends[1]);
            }
        }
    }
    let mut is_own_image = vec![false; topology.mesh.point_count()];
    if let Some(mirror) = &work.mirror {
        for &edge in edges {
            let end = topology.ends(edge)[0];
            let piece = joined.find(end);
            if mirror
                .image(end)
                .is_some_and(|image| joined.find(image) == piece)
            {
                is_own_image[piece as usize] = true;
            }
        }
    }
    // An open edge goes on where its face ends; around a whole sheet that points nowhere.
    let way = |(point, (mut outwards, mut normals, length)): (u32, (DVec3, DVec3, f64))| {
        let is_own_image = is_own_image[point as usize];
        if is_own_image {
            (outwards, normals) = (work.along_mirror(outwards), work.along_mirror(normals));
        }
        let way = significant(outwards, length).or_else(|| significant(normals, 1.0));
        way.unwrap_or_else(|| match work.marks.has_point(point) {
            true => work.upwards(point, is_own_image),
            false => DVec3::ZERO,
        })
    };
    let ways = (0..).zip(sums).map(way).collect();
    (joined, ways)
}

/// Where a point goes: like the faces around it, straight on from the end of a line, or up.
fn point_way(work: &Work, point: u32) -> DVec3 {
    let topology = work.topology;
    let faces = topology.corners_at(point).iter();
    let normals: DVec3 = faces
        .map(|&corner| work.face_normal(topology.face(corner)).normalize_or_zero())
        .sum();
    let onwards = match *topology.edges_at(point) {
        [edge] => {
            let [a, b] = topology.ends(edge);
            let before = if a == point { b } else { a };
            work.place(point) - work.place(before)
        }
        _ => DVec3::ZERO,
    };
    let way = significant(normals, 1.0).or_else(|| significant(onwards, 0.0));
    way.unwrap_or_else(|| work.upwards(point, false))
}

/// The one direction in which [`extrude`] pulls everything together, if there is one. With a
/// mirror that of the side that the hand is on.
pub(super) fn pulling_way(work: &Work) -> Option<DVec3> {
    let ways: Vec<_> = if work.marks.faces.contains(&true) {
        let regions = Regions::new(work, false);
        let points = |fan: &&Fan| work.leads(&[fan.point]);
        let ways = regions.fans.iter().filter(points);
        let ways: Option<_> = ways.map(|fan| regions.direction(fan.region)).collect();
        ways?
    } else if work.marks.edges.contains(&true) {
        let edges = work.marks.edge_list();
        let (mut joined, ways) = edge_ways(work, &edges);
        let ends = edges.iter().map(|&edge| work.topology.ends(edge));
        ends.filter(|ends| work.leads(ends))
            .map(|[point, _]| ways[joined.find(point) as usize])
            .collect()
    } else {
        let points = work.marks.point_list().into_iter();
        points
            .filter(|&point| work.leads(&[point]))
            .map(|point| work.way_in_mirror(point, point_way(work, point)))
            .collect()
    };
    let first = *ways.first()?;
    let is_same = |way: &DVec3| way.dot(first) > 0.999;
    ways.iter().all(is_same).then_some(first)
}

fn extrude_edges(
    work: &Work,
    distance: f64,
    direction: Option<DVec3>,
) -> Result<Outcome, CoreError> {
    let topology = work.topology;
    let edges = work.marks.edge_list();
    let (mut joined, ways) = edge_ways(work, &edges);
    let mut draft = Draft::with_edges(topology);
    for face in 0..topology.mesh.face_count() as u32 {
        draft.keep_face(face);
    }
    let mut copies = vec![None; topology.mesh.point_count()];
    for point in work.marks.point_list() {
        let way = match direction {
            Some(direction) => work.way_at(point, direction),
            None => work.way_in_mirror(point, ways[joined.find(point) as usize]),
        };
        let place = work.space.moved(draft.point(point), way * distance);
        copies[point as usize] = Some(draft.add_copy(point, place));
    }
    let copy = |point: u32| copies[point as usize].unwrap_or(point);
    let mut new_edges = Vec::with_capacity(edges.len());
    for (edge, [a, b]) in edges.iter().zip(oriented(work, &edges)) {
        // Seen from the face next to it, the edge runs the other way.
        let sides = topology.sides(*edge);
        let faces = sides.iter().map(|&side| topology.face(side) as usize);
        let look = FaceLook::between(faces.map(|face| topology.mesh.face_look(face)));
        draft.push(&[a, b, copy(b), copy(a)], look);
        new_edges.push([copy(a), copy(b)]);
    }
    Ok(Outcome::with_edges(draft.finish()?, &new_edges, work.kind))
}

/// The direction of a sum, unless its parts have cancelled each other out but for rounding
/// errors. `whole` is how long it might have been.
fn significant(way: DVec3, whole: f64) -> Option<DVec3> {
    (way.length() > (whole * 1e-5).max(1e-9)).then(|| way.normalize())
}

/// The ends of every edge, so that the new faces agree with the face next to them and with each
/// other. The edges in ascending order.
pub(super) fn oriented(work: &Work, edges: &[u32]) -> Vec<[u32; 2]> {
    let topology = work.topology;
    let mut found = vec![None; topology.edge_count()];
    let mut queue = VecDeque::new();
    let starts = work.starts(edges).into_iter();
    let starts = starts.filter_map(|([a, b], is_image)| {
        // A face runs the other way around in a mirror.
        let ends = if is_image { [b, a] } else { [a, b] };
        Some((topology.edge_between(a, b)?, ends))
    });
    let starts: Vec<_> = starts.collect();
    for &(edge, _) in &starts {
        if let [side] = *topology.sides(edge) {
            let (a, b) = (topology.point(side), topology.point(topology.next(side)));
            found[edge as usize] = Some([b, a]);
            queue.push_back(edge);
        }
    }
    // First from the open edges onwards, then from any that this has not reached.
    for start in std::iter::once(None).chain(starts.into_iter().map(Some)) {
        if let Some((edge, ends)) = start
            && found[edge as usize].is_none()
        {
            found[edge as usize] = Some(ends);
            queue.push_back(edge);
        }
        while let Some(edge) = queue.pop_front() {
            let Some([a, b]) = found[edge as usize] else {
                continue;
            };
            for (point, arrives) in [(a, false), (b, true)] {
                let here = topology.edges_at(point).iter().copied();
                let mut others = here.filter(|e| *e != edge && edges.binary_search(e).is_ok());
                let (Some(other), None) = (others.next(), others.next()) else {
                    continue;
                };
                if found[other as usize].is_none() {
                    let [low, high] = topology.ends(other);
                    let far = if low == point { high } else { low };
                    let ends = if arrives { [point, far] } else { [far, point] };
                    found[other as usize] = Some(ends);
                    queue.push_back(other);
                }
            }
        }
    }
    let ends = edges.iter().map(|&edge| {
        let found = found[edge as usize];
        found.unwrap_or_else(|| topology.ends(edge))
    });
    ends.collect()
}

fn extrude_points(
    work: &Work,
    distance: f64,
    direction: Option<DVec3>,
) -> Result<Outcome, CoreError> {
    let topology = work.topology;
    let mut draft = Draft::with_edges(topology);
    for face in 0..topology.mesh.face_count() as u32 {
        draft.keep_face(face);
    }
    let mut new_points = vec![];
    for point in work.marks.point_list() {
        let way = match direction {
            Some(direction) => work.way_at(point, direction),
            None => work.way_in_mirror(point, point_way(work, point)),
        };
        let place = work.space.moved(draft.point(point), way * distance);
        let new = draft.add_point(place);
        draft.add_edge(point, new);
        new_points.push(new);
    }
    let finished = draft.finish()?;
    let numbers = new_points.iter().filter_map(|&new| finished.point(new));
    Ok(Outcome {
        elements: super::Elements::Points(numbers.collect()),
        mesh: finished.mesh,
    })
}
