//! The effects that put copies of an object in a row or around a centre.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use glam::{DAffine3, DMat3, DVec3};

use crate::edit::{Sets, Topology};
use crate::error::CoreError;
use crate::mesh::{Bounds, EdgeMark, MeshData, sides};

/// Points of neighbouring copies that are nearer than this part of the size of the object become
/// one.
const PRECISION: f64 = 1e-5;
/// So many points in one place cannot be told apart, and comparing all of them would take forever.
const CROWD: usize = 32;

/// How one copy follows the other. The first one is the object itself.
#[derive(Clone, Copy)]
pub(crate) enum Way {
    Row {
        step: DVec3,
    },
    Round {
        center: DVec3,
        /// Of length 1.
        axis: DVec3,
        /// From one copy to the next.
        angle: f64,
        /// Along the axis, from one copy to the next.
        rise: f64,
        /// Whether the first copy follows the last one.
        is_closed: bool,
    },
}

impl Way {
    fn of_copy(self, copy: u32) -> DAffine3 {
        let times = f64::from(copy);
        match self {
            Self::Row { step } => DAffine3::from_translation(step * times),
            Self::Round {
                center,
                axis,
                angle,
                rise,
                ..
            } => {
                let turn = DMat3::from_axis_angle(axis, angle * times);
                // Half a turn leads to the other side, not nearly there.
                let clean = |it: f64| if it.abs() < 1e-14 { 0.0 } else { it };
                let turn = DMat3::from_cols_array(&turn.to_cols_array().map(clean));
                DAffine3 {
                    matrix3: turn,
                    translation: center - turn * center + axis * rise * times,
                }
            }
        }
    }

    fn is_closed(self) -> bool {
        matches!(self, Self::Round { is_closed, .. } if is_closed)
    }
}

/// `count` times the same, where `join` says whether copies that touch grow together: points in
/// the same place become one, and the walls between two bodies disappear.
pub(crate) fn copies(
    old: &MeshData,
    way: Way,
    count: u32,
    join: bool,
) -> Result<MeshData, CoreError> {
    let touching = match join {
        true => touching(old, way.of_copy(1)),
        false => vec![],
    };
    if way.is_closed()
        && let Some(new) = Joint::new(old, count, &touching, true).build(old, way)?
    {
        return Ok(new);
    }
    let new = Joint::new(old, count, &touching, false).build(old, way)?;
    new.ok_or(CoreError::ModifierFailed)
}

/// Pairs of a point of a copy and the point of the copy before it that lies in the same place.
/// None of them has two partners.
fn touching(old: &MeshData, next: DAffine3) -> Vec<(u32, u32)> {
    let Some(bounds) = old.bounds() else {
        return vec![];
    };
    let largest = |numbers: [f32; 3]| {
        numbers
            .map(|it| f64::from(it).abs())
            .into_iter()
            .fold(0.0, f64::max)
    };
    let far = largest(bounds.min).max(largest(bounds.max));
    // Far from the origin the numbers themselves are coarser.
    let near = (largest(bounds.size()) * PRECISION)
        .max(far * f64::from(f32::EPSILON) * 4.0)
        .max(1e-12);
    let exact = |point: &[f32; 3]| DVec3::from(point.map(f64::from));
    let images: Vec<_> = old
        .points()
        .iter()
        .map(|it| next.transform_point3(exact(it)))
        .collect();

    // Usually only one side of the object touches the next copy.
    let around = |low: DVec3, high: DVec3| {
        move |it: DVec3| it.cmpge(low - near).all() && it.cmple(high + near).all()
    };
    let is_at_object = around(exact(&bounds.min), exact(&bounds.max));
    let (low, high) = images.iter().fold(
        (DVec3::INFINITY, DVec3::NEG_INFINITY),
        |(low, high), &it| (low.min(it), high.max(it)),
    );
    let is_at_image = around(low, high);

    let width = 2.0 * near;
    let cell = |it: DVec3| (it / width).floor().to_array().map(|it| it as i64);
    let mut cells: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    for (lower, point) in old.points().iter().enumerate() {
        let point = exact(point);
        if is_at_image(point) {
            let crowd = cells.entry(cell(point)).or_default();
            if crowd.len() < CROWD {
                crowd.push(lower as u32);
            }
        }
    }
    let mut pairs = vec![];
    for (upper, &image) in images.iter().enumerate() {
        if !is_at_object(image) {
            continue;
        }
        let (from, to) = (cell(image - near), cell(image + near));
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    for &lower in cells.get(&[x, y, z]).into_iter().flatten() {
                        let away = exact(&old.points()[lower as usize]).distance(image);
                        if away <= near {
                            pairs.push((away, upper as u32, lower));
                        }
                    }
                }
            }
        }
    }
    pairs.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    let (mut uppers, mut lowers) = (HashSet::new(), HashSet::new());
    pairs.retain(|&(_, upper, lower)| {
        let is_free = !uppers.contains(&upper) && !lowers.contains(&lower);
        if is_free {
            uppers.insert(upper);
            lowers.insert(lower);
        }
        is_free
    });
    pairs
        .into_iter()
        .map(|(_, upper, lower)| (upper, lower))
        .collect()
}

/// All points of all copies, numbered one copy after the other, and which of them are one.
struct Joint {
    count: u32,
    /// Points of one copy.
    size: u32,
    /// The first point in the same place.
    first: Vec<u32>,
    /// Whether another copy has a point there.
    is_shared: Vec<bool>,
}

/// A face of one copy.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Place {
    copy: u32,
    face: usize,
}

impl Joint {
    fn new(old: &MeshData, count: u32, touching: &[(u32, u32)], is_closed: bool) -> Self {
        let size = old.point_count() as u32;
        let all = size as usize * count as usize;
        let mut sets = Sets::new(all);
        let mut is_shared = vec![false; all];
        let mut join = |upper: u32, lower: u32| {
            sets.join(upper, lower);
            is_shared[upper as usize] = true;
            is_shared[lower as usize] = true;
        };
        for copy in 1..count {
            for &(upper, lower) in touching {
                join(copy * size + upper, (copy - 1) * size + lower);
            }
        }
        if is_closed {
            for &(upper, lower) in touching {
                join(upper, (count - 1) * size + lower);
            }
        }
        let first = (0..all as u32).map(|point| sets.find(point)).collect();
        Self {
            count,
            size,
            first,
            is_shared,
        }
    }

    fn point(&self, copy: u32, point: u32) -> u32 {
        self.first[(copy * self.size + point) as usize]
    }

    fn is_shared(&self, copy: u32, point: u32) -> bool {
        self.is_shared[(copy * self.size + point) as usize]
    }

    /// `None` if two points of the same face have become one, which only happens where the last
    /// copy meets the first one and the points are nearer to each other than numbers are exact.
    fn build(&self, old: &MeshData, way: Way) -> Result<Option<MeshData>, CoreError> {
        let copies = 0..self.count;
        let faces: Vec<&[u32]> = old.faces().collect();
        let Some(walls) = self.walls(old, &faces) else {
            return Ok(None);
        };
        let is_kept =
            |copy: u32, face: usize| walls.is_empty() || !walls.contains(&Place { copy, face });

        // Edges between shared points: some of them have lost all their faces, and a loose edge
        // may lie where another copy has a face.
        let mut seams: HashSet<[u32; 2]> = HashSet::new();
        let mut is_used = vec![false; self.first.len()];
        for copy in copies.clone() {
            for (index, face) in faces.iter().enumerate() {
                if !is_kept(copy, index) {
                    continue;
                }
                for &point in *face {
                    is_used[self.point(copy, point) as usize] = true;
                }
                for [a, b] in sides(face) {
                    if self.is_shared(copy, a) && self.is_shared(copy, b) {
                        seams.insert(sorted([a, b].map(|it| self.point(copy, it))));
                    }
                }
            }
        }
        let is_seam = |copy: u32, [a, b]: [u32; 2], edge: &[u32; 2]| {
            (self.is_shared(copy, a) && self.is_shared(copy, b)).then(|| seams.contains(edge))
        };
        let mut edges = BTreeSet::new();
        for copy in copies.clone() {
            for &ends in old.loose_edges() {
                let edge = sorted(ends.map(|it| self.point(copy, it)));
                if edge[0] != edge[1] && is_seam(copy, ends, &edge) != Some(true) {
                    edges.insert(edge);
                }
            }
        }
        for &point in edges.iter().flatten() {
            is_used[point as usize] = true;
        }
        let mut marks: BTreeMap<_, EdgeMark> = BTreeMap::new();
        for copy in copies.clone() {
            for &(ends, mark) in old.edge_marks() {
                let edge = sorted(ends.map(|it| self.point(copy, it)));
                let has_faces = is_seam(copy, ends, &edge).unwrap_or(true);
                if has_faces {
                    let known = marks.entry(edge).or_default();
                    *known = known.or(mark);
                }
            }
        }
        for copy in copies.clone() {
            for point in lonely(old) {
                is_used[self.point(copy, point) as usize] = true;
            }
        }

        let mut number = vec![0; self.first.len()];
        let (mut points, mut coats) = (vec![], vec![]);
        for copy in copies.clone() {
            let place = way.of_copy(copy);
            for (index, &point) in old.points().iter().enumerate() {
                let id = (copy * self.size) as usize + index;
                if !is_used[id] {
                    continue;
                }
                number[id] = points.len() as u32;
                coats.push(old.coat(index));
                points.push(match copy {
                    0 => point,
                    _ => {
                        let place = place.transform_point3(DVec3::from(point.map(f64::from)));
                        place.to_array().map(|it| it as f32)
                    }
                });
            }
        }
        let (mut starts, mut corners, mut face_looks) = (vec![0], vec![], vec![]);
        let mut uvs = vec![];
        for copy in copies {
            for (index, face) in faces.iter().enumerate() {
                if is_kept(copy, index) {
                    let points = face.iter().map(|&it| number[self.point(copy, it) as usize]);
                    corners.extend(points);
                    starts.push(corners.len() as u32);
                    face_looks.push(old.face_look(index));
                    uvs.extend_from_slice(old.uvs_of(index));
                }
            }
        }
        // The numbers follow the order of the points, so what was sorted stays so.
        let new = |edge: [u32; 2]| edge.map(|end| number[end as usize]);
        let mesh = MeshData::new(points, starts, corners)?
            .with_loose_edges(edges.into_iter().map(new).collect())?
            .with_face_looks(face_looks)?
            .with_edge_marks(
                marks
                    .into_iter()
                    .map(|(edge, mark)| (new(edge), mark))
                    .collect(),
            )?
            .with_uvs_laid(uvs, old.laid())?
            .with_coats(coats)?;
        Ok(Some(mesh))
    }

    /// Faces that disappear because another copy has one in the same place: both, if they are the
    /// walls of two closed bodies that touch. Otherwise one stays for each side from which it can
    /// be seen. `None` like [`Self::build`].
    fn walls(&self, old: &MeshData, faces: &[&[u32]]) -> Option<HashSet<Place>> {
        // The same corners in the same order, and which way round they are.
        let mut groups: BTreeMap<Vec<u32>, Vec<(Place, bool)>> = BTreeMap::new();
        for copy in 0..self.count {
            for (index, face) in faces.iter().enumerate() {
                let shared = face.iter().filter(|&&it| self.is_shared(copy, it)).count();
                if shared < 2 {
                    continue;
                }
                let points: Vec<_> = face.iter().map(|&it| self.point(copy, it)).collect();
                if has_twice(&points) {
                    return None;
                }
                if shared == face.len() {
                    let (round, is_turned) = in_order(points);
                    let place = Place { copy, face: index };
                    groups.entry(round).or_default().push((place, is_turned));
                }
            }
        }
        groups.retain(|_, group| group.len() > 1);
        let is_body = match groups.is_empty() {
            true => vec![],
            false => in_closed_bodies(old),
        };
        let mut gone = HashSet::new();
        for group in groups.into_values() {
            // They come in the order of the copies.
            let first = group[0].0.copy;
            let is_double = group
                .windows(2)
                .any(|pair| pair[0].0.copy == pair[1].0.copy);
            let turned = group.iter().filter(|(_, is_turned)| *is_turned).count();
            let rest = group.len() - turned;
            let is_wall = group.iter().all(|(place, _)| is_body[place.face]);
            let stays = |place: Place, is_turned: bool| {
                let first_of_these = group.iter().find(|(_, other)| *other == is_turned);
                let is_more = if is_turned {
                    turned > rest
                } else {
                    rest > turned
                };
                match is_double {
                    true => place.copy == first,
                    false => {
                        (is_more || !is_wall)
                            && first_of_these.is_some_and(|(other, _)| *other == place)
                    }
                }
            };
            let lost = group
                .iter()
                .filter(|&&(place, is_turned)| !stays(place, is_turned));
            gone.extend(lost.map(|(place, _)| *place));
        }
        Some(gone)
    }
}

/// For every face whether it belongs to a body without openings.
fn in_closed_bodies(mesh: &MeshData) -> Vec<bool> {
    let topology = Topology::of(mesh);
    let mut bodies = Sets::new(mesh.face_count());
    let edges = 0..topology.edge_count() as u32;
    for edge in edges.clone() {
        for pair in topology.sides(edge).windows(2) {
            bodies.join(topology.face(pair[0]), topology.face(pair[1]));
        }
    }
    let mut is_open = vec![false; mesh.face_count()];
    for edge in edges.filter(|&edge| topology.sides(edge).len() == 1) {
        is_open[bodies.find(topology.face(topology.sides(edge)[0])) as usize] = true;
    }
    let faces = 0..mesh.face_count() as u32;
    faces
        .map(|face| !is_open[bodies.find(face) as usize])
        .collect()
}

/// Points that no face and no edge uses.
fn lonely(old: &MeshData) -> Vec<u32> {
    let mut is_used = vec![false; old.point_count()];
    for &point in old
        .corners()
        .iter()
        .chain(old.loose_edges().iter().flatten())
    {
        is_used[point as usize] = true;
    }
    (0..old.point_count() as u32)
        .filter(|&it| !is_used[it as usize])
        .collect()
}

fn sorted([a, b]: [u32; 2]) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

fn has_twice(points: &[u32]) -> bool {
    let mut points = points.to_vec();
    points.sort_unstable();
    points.windows(2).any(|pair| pair[0] == pair[1])
}

/// Beginning with the lowest point and going on with the lower one of its neighbours, and whether
/// that is the other way round.
fn in_order(mut points: Vec<u32>) -> (Vec<u32>, bool) {
    let lowest = (0..points.len()).min_by_key(|&it| points[it]).unwrap_or(0);
    points.rotate_left(lowest);
    let is_turned = points.last() < points.get(1);
    if is_turned {
        points[1..].reverse();
    }
    (points, is_turned)
}

/// The size of a box along its three axes.
pub(crate) fn size_of(bounds: Bounds) -> DVec3 {
    DVec3::from(bounds.max.map(f64::from)) - DVec3::from(bounds.min.map(f64::from))
}
