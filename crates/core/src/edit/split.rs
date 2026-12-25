//! Opening the surface: selected faces come loose from the others, or it opens along selected
//! edges. Nothing moves; the points along the opening are there twice from then on.

use std::collections::BTreeMap;

use glam::DVec3;

use super::draft::Draft;
use super::space::exact;
use super::topology::Sets;
use super::{ElementKind, Elements, Outcome, Work};
use crate::error::CoreError;

pub(crate) fn split(work: &Work) -> Result<Outcome, CoreError> {
    if work.mirror.is_some() {
        // Mirror images are found by their place, and here two points get the same one.
        return Err(CoreError::NotWithMirror);
    }
    if !work.marks.points.contains(&true) {
        return Err(CoreError::NoElements);
    }
    let mut draft = Draft::with_edges(work.topology);
    let new = match work.kind {
        ElementKind::Faces => loose_faces(work, &mut draft),
        _ => open_edges(work, &mut draft),
    };
    if new.iter().all(Option::is_none) {
        return Err(CoreError::CannotSplit);
    }
    come_apart(work, draft, &new, &work.marks.edge_list())
}

/// Writes all faces, with the new point at every corner that has one, and selects the side with
/// the new points. Edges are selected only if they are among `rims`, which are sorted.
pub(super) fn come_apart(
    work: &Work,
    mut draft: Draft,
    new: &[Option<u32>],
    rims: &[u32],
) -> Result<Outcome, CoreError> {
    let topology = work.topology;
    let at = |corner: u32| new[corner as usize].unwrap_or_else(|| topology.point(corner));
    for face in 0..topology.mesh.face_count() as u32 {
        let corners: Vec<_> = topology.corners(face).map(at).collect();
        draft.push(&corners, topology.mesh.is_smooth(face as usize));
    }
    // Faces keep their numbers, and all old points are still in use.
    let finished = draft.finish()?;
    Ok(match work.kind {
        ElementKind::Faces => Outcome::with_faces(finished.mesh, work.marks.face_list(), work.kind),
        ElementKind::Points => {
            let points = new.iter().flatten();
            let points = points.filter_map(|&point| finished.point(point));
            Outcome {
                elements: Elements::Points(points.collect()).tidied(),
                mesh: finished.mesh,
            }
        }
        ElementKind::Edges => {
            let is_new = |corner: u32| new[corner as usize].is_some();
            let corners = 0..topology.mesh.corner_count() as u32;
            let sides = corners.map(|corner| (corner, topology.next(corner)));
            let sides = sides.filter(|&(corner, next)| {
                (is_new(corner) || is_new(next))
                    && rims.binary_search(&topology.edge(corner)).is_ok()
            });
            let edges: Vec<_> = sides.map(|(a, b)| [at(a), at(b)]).collect();
            Outcome::with_edges(finished, &edges, work.kind)
        }
    })
}

/// For every corner its new point, if it gets one: where a selected face shares a point with
/// something that is not selected.
pub(super) fn loose_faces(work: &Work, draft: &mut Draft) -> Vec<Option<u32>> {
    let topology = work.topology;
    let is_loose = |corner: &u32| work.marks.has_face(topology.face(*corner));
    let mut new = vec![None; topology.mesh.corner_count()];
    for point in 0..topology.mesh.point_count() as u32 {
        let corners = topology.corners_at(point);
        let mut edges = topology.edges_at(point).iter();
        let has_wire = edges.any(|&edge| topology.sides(edge).is_empty());
        if corners.iter().any(is_loose) && (has_wire || !corners.iter().all(is_loose)) {
            let own = draft.add_copy(point, draft.point(point));
            for &corner in corners.iter().filter(|corner| is_loose(corner)) {
                new[corner as usize] = Some(own);
            }
        }
    }
    new
}

/// The same for selected edges. Around each point the faces between two of them stay together;
/// where that makes several parts, all but one get a point of their own.
fn open_edges(work: &Work, draft: &mut Draft) -> Vec<Option<u32>> {
    // The one that lies lowest and most to the left keeps the old points. By place, so that the
    // numbers do not matter.
    let banks = banks(work, &work.marks.edge_list(), |place| place.dot(UPWARDS));
    let mut new = vec![None; work.topology.mesh.corner_count()];
    for (point, parts) in banks {
        for part in parts.into_iter().skip(1) {
            let own = draft.add_copy(point, draft.point(point));
            for corner in part {
                new[corner as usize] = Some(own);
            }
        }
    }
    new
}

/// Up, to the right and to the back, but not equally: no two sides of a tidy model are the same.
pub(super) const UPWARDS: DVec3 = DVec3::new(0.53, 0.58, 0.62);

/// Every selected point where the surface comes apart along these edges, with the corners on each
/// side of the opening. The side comes last that is highest all along the opening. Lines that run
/// around a body can have the same side on both of theirs; then what lies at the point decides.
pub(super) fn banks(
    work: &Work,
    edges: &[u32],
    height: impl Fn(DVec3) -> f64,
) -> Vec<(u32, Vec<Vec<u32>>)> {
    let topology = work.topology;
    let mut cuts = vec![false; topology.edge_count()];
    for &edge in edges {
        cuts[edge as usize] = topology.sides(edge).len() > 1;
    }
    let is_cut = |edge: u32| cuts[edge as usize];
    // At each point that comes apart, the corners of every part.
    let mut points: Vec<(u32, Vec<Vec<u32>>)> = vec![];
    for point in work.marks.point_list() {
        let parts = parts_at(work, point, &is_cut);
        if parts.len() > 1 {
            points.push((point, parts));
        }
    }

    // What lies on the same side of the opening, all along it.
    let mut banks = Sets::new(topology.mesh.corner_count());
    let mut comes_apart = vec![false; topology.mesh.point_count()];
    for (point, parts) in &points {
        comes_apart[*point as usize] = true;
        for pair in parts.iter().flat_map(|part| part.windows(2)) {
            banks.join(pair[0], pair[1]);
        }
    }
    for &edge in edges {
        let ends = topology.ends(edge);
        if is_cut(edge) && ends.iter().all(|&end| comes_apart[end as usize]) {
            for &side in topology.sides(edge) {
                banks.join(side, topology.next(side));
            }
        }
    }
    let middle = |corner: u32| {
        let face = topology.points(topology.face(corner)).iter();
        let count = face.len() as f64;
        let face = face.map(|&point| exact(topology.mesh.points()[point as usize]));
        face.sum::<DVec3>() / count
    };
    let mut places: BTreeMap<u32, (DVec3, f64)> = BTreeMap::new();
    for &corner in points.iter().flat_map(|(_, parts)| parts.iter().flatten()) {
        let bank = places.entry(banks.find(corner)).or_default();
        bank.0 += middle(corner);
        bank.1 += 1.0;
    }
    let mut heights_of = |part: &[u32]| {
        let bank = part
            .first()
            .and_then(|&corner| places.get(&banks.find(corner)));
        let bank = bank.map_or(DVec3::ZERO, |(sum, count)| *sum / *count);
        let here = part.iter().map(|&corner| middle(corner)).sum::<DVec3>();
        [bank, here / part.len() as f64].map(&height)
    };
    for (_, parts) in &mut points {
        let mut ranked: Vec<_> = std::mem::take(parts)
            .into_iter()
            .map(|part| (heights_of(&part), part))
            .collect();
        ranked.sort_by(|([a, near_a], _), ([b, near_b], _)| {
            a.total_cmp(b).then(near_a.total_cmp(near_b))
        });
        *parts = ranked.into_iter().map(|(_, part)| part).collect();
    }
    points
}

/// The corners at a point, in parts that hang together through edges that are not cut. Without
/// parts that no cut reaches: they only touch the others here.
pub(super) fn parts_at(work: &Work, point: u32, is_cut: &dyn Fn(u32) -> bool) -> Vec<Vec<u32>> {
    let topology = work.topology;
    let corners = topology.corners_at(point);
    let edges = |corner: u32| [corner, topology.previous(corner)].map(|side| topology.edge(side));
    let mut sets = Sets::new(corners.len());
    let mut first_at: BTreeMap<u32, u32> = BTreeMap::new();
    for (&corner, own) in corners.iter().zip(0..) {
        for edge in edges(corner).into_iter().filter(|&edge| !is_cut(edge)) {
            sets.join(*first_at.entry(edge).or_insert(own), own);
        }
    }
    let mut parts: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (&corner, own) in corners.iter().zip(0..) {
        parts.entry(sets.find(own)).or_default().push(corner);
    }
    let is_reached = |part: &Vec<u32>| {
        let mut edges = part.iter().flat_map(|&corner| edges(corner));
        edges.any(is_cut)
    };
    parts.into_values().filter(is_reached).collect()
}
