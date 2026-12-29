//! Splitting faces into triangles, and joining triangles in pairs to faces with four corners.

use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, PI};

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use super::draft::Draft;
use super::find::checked_angle;
use super::merge::sorted;
use super::mirror::{Mirror, flipped};
use super::space::{area_normal, exact};
use super::subdivide::MAX_FACES;
use super::topology::Topology;
use super::{Elements, Outcome, Work};
use crate::error::CoreError;
use crate::mesh::{FaceLook, MeshData};
use crate::triangulate::triangulate as cut_ears;

/// How a face becomes triangles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum TriangleWay {
    /// Between its corners, without a new point.
    #[default]
    Corners,
    /// Around a new point in its middle.
    Center,
}

/// Lengths and angles that differ by less, as a part of them or in radians, count as equal.
const ALIKE: f64 = 1e-4;

/// `height` in metres is for `Center`: how far the new points stand out.
pub(crate) fn split_to_triangles(
    work: &Work,
    way: TriangleWay,
    height: f32,
) -> Result<Outcome, CoreError> {
    let topology = work.topology;
    let mesh = topology.mesh;
    let marked = work.marks.face_list();
    if marked.is_empty() {
        return Err(CoreError::NeedsFaces);
    }
    if !height.is_finite() {
        return Err(CoreError::ObjectOutOfRange);
    }
    let corners = marked
        .iter()
        .map(|&face| topology.points(face).len() as u64);
    if corners.sum::<u64>() > MAX_FACES {
        return Err(CoreError::TooManyFaces);
    }

    let mut draft = Draft::with_edges(topology);
    let mut split = vec![];
    let mut selected = vec![];
    for face in 0..mesh.face_count() as u32 {
        if work.marks.has_face(face) {
            let parts = match way {
                TriangleWay::Corners => triangles(work, face),
                TriangleWay::Center => around_middle(work, face, f64::from(height), &mut draft),
            };
            if let Some(parts) = parts {
                split.push((parts, mesh.face_look(face as usize)));
                continue;
            }
            selected.push(draft.face_count());
        }
        draft.keep_face(face);
    }
    if split.is_empty() {
        return Err(CoreError::NothingChanges);
    }
    // Also where two of them lie on each other, as on both sides of a fin: without one of them
    // there would be a hole.
    for (part, look) in split
        .iter()
        .flat_map(|(parts, look)| parts.iter().map(move |part| (part, *look)))
    {
        selected.push(draft.face_count());
        draft.push(part, look);
    }
    Ok(Outcome::with_faces(
        draft.finish()?.mesh,
        selected,
        work.kind,
    ))
}

/// Every face of a mesh, between its corners.
pub(crate) fn all_to_triangles(mesh: &MeshData, scale: [f32; 3]) -> Result<MeshData, CoreError> {
    let topology = Topology::of(mesh);
    let all = Elements::Faces((0..mesh.face_count() as u32).collect());
    let work = Work::on_all(&topology, scale, &all);
    Ok(split_to_triangles(&work, TriangleWay::Corners, 0.0)?.mesh)
}

/// `None` if it is one already.
fn triangles(work: &Work, face: u32) -> Option<Vec<[u32; 3]>> {
    let topology = work.topology;
    if let Some(leader) = leader(work, face) {
        // As the face on the other side, so that both come out alike.
        let parts = triangles(work, leader.face)?;
        return Some(parts.into_iter().map(|part| leader.image(part)).collect());
    }
    let points = topology.points(face);
    match *points {
        [_, _, _] => None,
        [a, b, c, d] => Some(match is_cut_from_first(work, [a, b, c, d]) {
            true => vec![[a, b, c], [a, c, d]],
            false => vec![[a, b, d], [b, c, d]],
        }),
        _ => {
            let places = points.iter();
            let places = places.map(|&point| topology.mesh.points()[point as usize]);
            let places: Vec<_> = places.collect();
            let exact: Vec<_> = places.iter().map(|&place| exact(place)).collect();
            let mut parts = Vec::with_capacity(points.len() - 2);
            cut_ears(&places, area_normal(&exact).to_array(), |part| {
                parts.push(part.map(|corner| points[corner as usize]));
            });
            Some(parts)
        }
    }
}

/// Which of the two diagonals cuts a face with four corners: the one that stays inside, that is
/// no edge of other faces yet, and that is shorter.
fn is_cut_from_first(work: &Work, corners: [u32; 4]) -> bool {
    let topology = work.topology;
    let places = corners.map(|point| work.place(point));
    let normal = area_normal(&places);
    let [a, b, c, d] = places;
    let faces_front = |parts: [[DVec3; 3]; 2]| {
        let mut parts = parts.iter();
        parts.all(|&[a, b, c]| (b - a).cross(c - a).dot(normal) > 0.0)
    };
    let stays_inside = [
        faces_front([[a, b, c], [a, c, d]]),
        faces_front([[a, b, d], [b, c, d]]),
    ];
    if stays_inside[0] != stays_inside[1] {
        return stays_inside[0];
    }
    let is_edge = |one: usize, other: usize| {
        let edge = topology.edge_between(corners[one], corners[other]);
        edge.is_some()
    };
    let exists = [is_edge(0, 2), is_edge(1, 3)];
    if exists[0] != exists[1] {
        return exists[1];
    }
    let lengths = [a.distance(c), b.distance(d)];
    if (lengths[0] - lengths[1]).abs() > ALIKE * (lengths[0] + lengths[1]) {
        return lengths[0] < lengths[1];
    }
    // Both are the same: a sheet of squares gets the same pattern everywhere, whichever corner
    // of each comes first. No usual shape has edges that lie the same to this direction.
    // Without the way the object is turned, but as it is stretched.
    let own = corners.map(|point| exact(topology.mesh.points()[point as usize]));
    let own = own.map(|place| work.space.stretched(place));
    let lean = DVec3::new(0.62, 0.53, 0.58);
    let leans = [own[2] - own[0], own[3] - own[1]].map(|way| way.dot(lean).abs());
    leans[0] > leans[1]
}

/// A triangle for every side of the face. `None` if no point sees all of its sides.
fn around_middle(work: &Work, face: u32, height: f64, draft: &mut Draft) -> Option<Vec<[u32; 3]>> {
    let topology = work.topology;
    let place = |face| {
        let middle = middle_of(work, face)?;
        let front = work.face_normal(face).normalize_or_zero();
        Some(work.space.to_local_exact(middle + front * height))
    };
    let mut middle = match leader(work, face) {
        Some(leader) => flipped(place(leader.face)?),
        None => place(face)?,
    };
    if let Some(mirror) = &work.mirror
        && mirror.side_at(middle) == 0.0
    {
        middle.x = 0.0;
    }
    let middle = draft.add_point_in(face, middle.as_vec3().into());
    let side = |corner: u32| {
        let next = topology.next(corner);
        [topology.point(corner), topology.point(next), middle]
    };
    Some(topology.corners(face).map(side).collect())
}

/// The middle of the area of a face, in the world. If the outline bends inwards, that of the
/// part of it from which all sides can be seen; `None` if there is none.
fn middle_of(work: &Work, face: u32) -> Option<DVec3> {
    let points = work.topology.points(face);
    let average = work.middle(points);
    let places: Vec<_> = points.iter().map(|&point| work.place(point)).collect();
    let Some(front) = area_normal(&places).try_normalize() else {
        return Some(average);
    };
    // Flat, as seen from its front.
    let right = front.any_orthonormal_vector();
    let up = front.cross(right);
    let flat = places.iter().map(|&place| place - average);
    let flat: Vec<_> = flat
        .map(|it| DVec2::new(it.dot(right), it.dot(up)))
        .collect();
    let count = flat.len();
    let turns_left = |at: usize| {
        let [a, b, c] = [at, at + 1, at + 2].map(|corner| flat[corner % count]);
        (b - a).perp_dot(c - b) >= 0.0
    };
    let whole = area_and_middle(&flat);
    let (_, middle) = match (0..count).all(turns_left) {
        true => whole,
        false => {
            let mut seen = around(&flat);
            for at in 0..count {
                seen = left_of(&seen, flat[at], flat[(at + 1) % count]);
            }
            Some(area_and_middle(&seen)).filter(|(area, _)| *area > whole.0 * 1e-6)?
        }
    };
    Some(average + right * middle.x + up * middle.y)
}

/// The box around an outline.
fn around(outline: &[DVec2]) -> Vec<DVec2> {
    let low = outline.iter().copied().fold(DVec2::INFINITY, DVec2::min);
    let high = outline
        .iter()
        .copied()
        .fold(DVec2::NEG_INFINITY, DVec2::max);
    vec![
        low,
        DVec2::new(high.x, low.y),
        high,
        DVec2::new(low.x, high.y),
    ]
}

/// The part of an outline without inward bends that lies to the left of a line. I. Sutherland
/// and G. Hodgman, "Reentrant Polygon Clipping" (1974).
fn left_of(outline: &[DVec2], from: DVec2, to: DVec2) -> Vec<DVec2> {
    let beside = |place: DVec2| (to - from).perp_dot(place - from);
    let mut left = vec![];
    for (at, &here) in outline.iter().enumerate() {
        let next = outline[(at + 1) % outline.len()];
        let (a, b) = (beside(here), beside(next));
        if a >= 0.0 {
            left.push(here);
        }
        if a * b < 0.0 {
            left.push(here.lerp(next, a / (a - b)));
        }
    }
    left
}

/// Twice the area, and the middle of it.
fn area_and_middle(outline: &[DVec2]) -> (f64, DVec2) {
    let Some(&first) = outline.first() else {
        return (0.0, DVec2::ZERO);
    };
    let (mut area, mut sum) = (0.0, DVec2::ZERO);
    for pair in outline.windows(2) {
        let part = (pair[0] - first).perp_dot(pair[1] - first);
        area += part;
        sum += (pair[0] - first + pair[1] - first) * part;
    }
    match area > 0.0 {
        true => (area, first + sum / (3.0 * area)),
        false => (0.0, first),
    }
}

/// The mirror image of a face on the side that follows.
pub(super) struct Leader<'a> {
    pub face: u32,
    mirror: &'a Mirror<'a>,
    /// Whether the image runs the other way round, as mirror images do.
    pub is_turned: bool,
}

impl Leader<'_> {
    /// The points of the following face in the order of the leading one.
    pub fn images(&self) -> Vec<u32> {
        let points = self.mirror.topology().points(self.face).iter();
        // All of them have one, or there would be no leader.
        points
            .map(|&point| self.mirror.image(point).unwrap_or(point))
            .collect()
    }

    /// From points of the leading face to those of the following one.
    fn image(&self, corners: [u32; 3]) -> [u32; 3] {
        // All of them have one, or there would be no leader.
        let [a, b, c] = corners.map(|point| self.mirror.image(point).unwrap_or(point));
        if self.is_turned { [a, c, b] } else { [a, b, c] }
    }
}

/// `None` without a mirror, on the leading side, and for a face that is its own image.
pub(super) fn leader<'a>(work: &'a Work, face: u32) -> Option<Leader<'a>> {
    let mirror = work.mirror.as_ref()?;
    let topology = work.topology;
    let side = |face: u32| {
        let points = topology.points(face);
        let places = points.iter();
        let places = places.map(|&point| exact(topology.mesh.points()[point as usize]));
        mirror.side_at(places.sum::<DVec3>() / points.len() as f64)
    };
    let own = side(face);
    if own > 0.0 {
        return None;
    }
    let leader = mirror.image_of_face(face)?;
    match (own, side(leader)) {
        (own, _) if own < 0.0 => {}
        // Two bodies that touch in the mirror have a face each in there. A leader has none itself.
        (0.0, 0.0) if leader < face && mirror.image_of_face(leader) == Some(face) => {}
        _ => return None,
    }
    Some(Leader {
        face: leader,
        mirror,
        is_turned: mirror.looks_alike(face, leader),
    })
}

/// The first face with exactly these corners, in whatever order. Looks around the point with the
/// fewest faces: at the tip of a cone there are as many as it has sides.
fn face_between(topology: &Topology, corners: &[u32]) -> Option<u32> {
    let wanted = sorted(corners);
    let around = corners.iter().map(|&point| topology.corners_at(point));
    let around = around.min_by_key(|around| around.len())?.iter();
    around.map(|&corner| topology.face(corner)).find(|&face| {
        let points = topology.points(face);
        points.len() == corners.len() && sorted(points) == wanted
    })
}

/// Two triangles that can become one face.
struct Pair {
    faces: [u32; 2],
    corners: [u32; 4],
    /// How far it is from flat and square, in radians.
    flaw: f64,
}

/// Joins selected triangles in pairs, the flattest and squarest pairs first. `bend` is how much
/// two may bend against each other, `slant` how much a corner may differ from a right angle;
/// both in radians.
pub(crate) fn join_triangles(work: &Work, bend: f32, slant: f32) -> Result<Outcome, CoreError> {
    let (topology, mesh) = (work.topology, work.topology.mesh);
    let (bend, slant) = (checked_angle(bend)?, checked_angle(slant)?);
    if !work.marks.faces.contains(&true) {
        return Err(CoreError::NeedsFaces);
    }
    let pairs = (0..topology.edge_count() as u32)
        .filter_map(|edge| Some((edge, pair_at(work, edge, bend, slant)?)));
    let pairs: BTreeMap<u32, Pair> = pairs.collect();
    let image = |edge: u32| {
        let [a, b] = work.mirror.as_ref()?.image_of_edge(topology.ends(edge))?;
        let image = topology.edge_between(a, b)?;
        (image != edge && pairs.contains_key(&image)).then_some(image)
    };
    // Equally good ones by place, so that the numbers do not matter.
    let rank = |edge: u32, pair: &Pair| {
        let [a, b] = topology.ends(edge);
        let [a, b] = [a, b].map(|end| exact(mesh.points()[end as usize]));
        ((pair.flaw / ALIKE).round() as i64, a.midpoint(b))
    };
    let mut order: Vec<_> = pairs
        .iter()
        .filter(|&(&edge, _)| work.leads(&topology.ends(edge)) || image(edge).is_none())
        .map(|(&edge, pair)| (rank(edge, pair), edge))
        .collect();
    order.sort_by(|((flaw, a), _), ((other, b), _)| {
        flaw.cmp(other)
            .then(a.z.total_cmp(&b.z))
            .then(a.y.total_cmp(&b.y))
            .then(a.x.total_cmp(&b.x))
    });

    let mut is_taken = vec![false; mesh.face_count()];
    let mut joined = vec![];
    for (_, edge) in order {
        // Along with its mirror image, or not at all.
        let edges = std::iter::once(edge).chain(image(edge));
        let both: Vec<_> = edges.filter_map(|edge| pairs.get(&edge)).collect();
        let mut faces: Vec<_> = both.iter().flat_map(|pair| pair.faces).collect();
        faces.sort_unstable();
        faces.dedup();
        if faces.len() == 2 * both.len() && !faces.iter().any(|&face| is_taken[face as usize]) {
            for face in faces {
                is_taken[face as usize] = true;
            }
            joined.extend(both);
        }
    }
    if joined.is_empty() {
        return Err(CoreError::NothingChanges);
    }
    let mut draft = Draft::with_edges(topology);
    let mut selected = vec![];
    for face in (0..mesh.face_count() as u32).filter(|&face| !is_taken[face as usize]) {
        if work.marks.has_face(face) {
            selected.push(draft.face_count());
        }
        draft.keep_face(face);
    }
    for pair in joined {
        selected.push(draft.face_count());
        let looks = pair.faces.iter().map(|&face| mesh.face_look(face as usize));
        draft.push(&pair.corners, FaceLook::instead_of(looks));
    }
    Ok(Outcome::with_faces(
        draft.finish()?.mesh,
        selected,
        work.kind,
    ))
}

fn pair_at(work: &Work, edge: u32, most_bend: f64, most_slant: f64) -> Option<Pair> {
    let topology = work.topology;
    let sides = topology.joined_sides(edge)?;
    let faces = sides.map(|side| topology.face(side));
    let is_meant = |&face: &u32| work.marks.has_face(face) && topology.corners(face).len() == 3;
    // Two materials meet in an edge that is meant to be there.
    let [one, other] = faces.map(|face| topology.mesh.slot(face as usize));
    if !faces.iter().all(is_meant) || one != other {
        return None;
    }
    let [c, d] = sides.map(|side| topology.point(topology.previous(side)));
    let [a, b] = [
        topology.point(sides[0]),
        topology.point(topology.next(sides[0])),
    ];
    let corners = [a, d, b, c];
    // Not where another face lies already, or an edge would run across the new one.
    if c == d || topology.edge_between(c, d).is_some() || face_between(topology, &corners).is_some()
    {
        return None;
    }
    let bend = work.bend(edge).filter(|&bend| bend <= most_bend + ALIKE)?;
    let angle = |at: u32, one: u32, other: u32| {
        let here = work.place(at);
        (work.place(one) - here).angle_between(work.place(other) - here)
    };
    let angles = [
        angle(a, b, c) + angle(a, b, d),
        angle(b, a, c) + angle(b, a, d),
        angle(c, a, b),
        angle(d, a, b),
    ];
    let slants = angles.iter().map(|angle| (angle - FRAC_PI_2).abs());
    let slant = slants.fold(0.0, f64::max);
    // A corner of half a turn is none.
    let has_corners = angles.iter().all(|&angle| angle < PI - 0.001);
    (has_corners && slant <= most_slant + ALIKE).then_some(Pair {
        faces,
        corners,
        flaw: bend + slant,
    })
}

/// 40 degrees: how far two joined triangles may be from flat and square if nobody says it.
pub(crate) fn usual_flaw() -> f32 {
    40.0 * std::f32::consts::PI / 180.0
}
