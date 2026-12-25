//! Tearing the surface open and pulling one side of the opening away: the side that lies in the
//! direction of the pull.

use std::collections::BTreeMap;

use glam::DVec3;

use super::draft::Draft;
use super::space::exact;
use super::split::{UPWARDS, banks, come_apart, loose_faces, parts_at};
use super::topology::Topology;
use super::{ElementKind, Outcome, Work};
use crate::error::CoreError;

/// Between two sides that lie equally far in the direction of the pull, the usual one decides.
const TIE: f64 = 1e-4;
/// Around a single point only faces that lie clearly in the direction of the pull go along.
const CLEARLY: f64 = 0.1;

/// Selected faces come off, selected edges open, and single points open towards the pull.
pub(crate) fn rip(work: &Work, offset: [f32; 3]) -> Result<Outcome, CoreError> {
    if work.mirror.is_some() {
        // As for `split`: mirror images are found by their place.
        return Err(CoreError::NotWithMirror);
    }
    let (topology, marks) = (work.topology, &work.marks);
    if !marks.points.contains(&true) {
        return Err(CoreError::NoElements);
    }
    let offset = exact(offset);
    let pull = offset.normalize_or_zero() + UPWARDS * TIE;
    let mut draft = Draft::with_edges(topology);
    let mut rims = marks.edge_list();
    let new = match work.kind {
        ElementKind::Faces => loose_faces(work, &mut draft),
        _ => {
            let mut new = vec![None; topology.mesh.corner_count()];
            let edges = lengthened(work);
            for (point, corners) in torn(work, &edges, pull) {
                rims.extend(unmarked_rims(work, &edges, &corners));
                let own = draft.add_copy(point, draft.point(point));
                for corner in corners {
                    new[corner as usize] = Some(own);
                }
            }
            new
        }
    };
    if new.iter().all(Option::is_none) {
        return Err(CoreError::CannotRip);
    }

    let mut moving: Vec<u32> = new.iter().copied().flatten().collect();
    if work.kind == ElementKind::Faces {
        // Of the points of the faces the inner ones, too.
        let is_whole = |&point: &u32| {
            let mut corners = topology.corners_at(point).iter();
            corners.all(|&corner| new[corner as usize].is_none())
        };
        moving.extend(marks.point_list().into_iter().filter(is_whole));
    }
    moving.sort_unstable();
    moving.dedup();
    for point in moving {
        draft.move_point(point, work.space.moved(draft.point(point), offset));
    }
    rims.sort_unstable();
    rims.dedup();
    come_apart(work, draft, &new, &rims)
}

/// The points that come apart, each with the corners that go along with the pull.
fn torn(work: &Work, edges: &[u32], pull: DVec3) -> Vec<(u32, Vec<u32>)> {
    let topology = work.topology;
    let height = |place: DVec3| work.space.to_world_exact(place).dot(pull);
    let banks = banks(work, edges, height).into_iter();
    let mut torn: Vec<_> = banks
        .filter_map(|(point, mut parts)| Some((point, parts.pop()?)))
        .collect();
    let is_alone = |&point: &u32| {
        let mut edges = topology.edges_at(point).iter();
        !edges.any(|&edge| work.marks.has_edge(edge))
    };
    let points = work.marks.point_list().into_iter().filter(is_alone);
    torn.extend(points.filter_map(|point| Some((point, towards(work, point, pull)?))));
    torn
}

/// Where the openings of other lines meet at a point, what goes along may lie between them, away
/// from its own line. Then their edges are the ones that show what was pulled.
fn unmarked_rims(work: &Work, edges: &[u32], corners: &[u32]) -> Vec<u32> {
    let topology = work.topology;
    let sides = corners.iter();
    let sides = sides.flat_map(|&corner| [corner, topology.previous(corner)]);
    let around: Vec<_> = sides.map(|side| topology.edge(side)).collect();
    if around.iter().any(|&edge| work.marks.has_edge(edge)) {
        return vec![];
    }
    let is_open = |edge: &u32| edges.binary_search(edge).is_ok();
    around.into_iter().filter(is_open).collect()
}

/// The selected edges. At an end inside the surface a line would stay closed; there it goes on
/// along the edge that leads most nearly straight ahead, so that the end opens as well.
fn lengthened(work: &Work) -> Vec<u32> {
    let (topology, marks) = (work.topology, &work.marks);
    let place = |point: u32| work.space.to_world(topology.mesh.points()[point as usize]);
    let is_cut = |edge: u32| marks.has_edge(edge) && topology.sides(edge).len() > 1;
    let mut edges = marks.edge_list();
    let mut ahead = vec![];
    for point in marks.point_list() {
        let (cut, others): (Vec<u32>, Vec<u32>) = topology
            .edges_at(point)
            .iter()
            .partition(|&&edge| is_cut(edge));
        let parts = parts_at(work, point, &is_cut);
        let [part] = &parts[..] else {
            continue;
        };
        // Not into something that only touches this point.
        let around = |edge: u32| {
            let mut sides = topology.sides(edge).iter();
            sides.any(|&side| part.contains(&side) || part.contains(&topology.next(side)))
        };
        let way = |&edge: &u32| {
            let [a, b] = topology.ends(edge);
            let end = if a == point { b } else { a };
            (place(end) - place(point)).normalize_or_zero()
        };
        let straight = -cut.iter().map(way).sum::<DVec3>();
        let likeness = |edge: &u32| way(edge).dot(straight + UPWARDS * TIE);
        let is_open = |edge: u32| topology.sides(edge).len() < 2;
        let others = others.into_iter();
        let others = others.filter(|&edge| around(edge) && !is_open(edge));
        ahead.extend(others.max_by(|a, b| likeness(a).total_cmp(&likeness(b))));
    }
    edges.extend(ahead);
    edges.sort_unstable();
    edges.dedup();
    edges
}

/// The corners at a single point that lie in the direction of the pull, side by side, so that
/// only one gap opens. `None` if the point cannot come apart.
fn towards(work: &Work, point: u32, pull: DVec3) -> Option<Vec<u32>> {
    let topology = work.topology;
    let place = |point: u32| work.space.to_world(topology.mesh.points()[point as usize]);
    let worth = |&corner: &u32| {
        let face = topology.points(topology.face(corner)).iter();
        let count = face.len() as f64;
        let middle = face.map(|&point| place(point)).sum::<DVec3>() / count;
        (middle - place(point)).normalize_or_zero().dot(pull) - CLEARLY
    };
    let mut fans = fans_at(topology, point)?;
    if fans.len() > 1 {
        // Parts that only touch each other here: one of them comes off as a whole.
        let average = |fan: &Fan| {
            let sum: f64 = fan.corners.iter().map(worth).sum();
            sum / fan.corners.len() as f64
        };
        let best = fans
            .into_iter()
            .max_by(|a, b| average(a).total_cmp(&average(b)));
        return best.map(|fan| fan.corners);
    }
    let Fan { corners, is_closed } = fans.pop()?;
    let worths: Vec<_> = corners.iter().map(worth).collect();
    let (start, count) = best_run(&worths, is_closed)?;
    let around = corners.iter().cycle().skip(start).take(count);
    Some(around.copied().collect())
}

/// Corners at a point that follow each other from edge to edge.
struct Fan {
    corners: Vec<u32>,
    /// All around the point; otherwise it begins and ends at a rim.
    is_closed: bool,
}

/// `None` where more than two faces meet at an edge.
fn fans_at(topology: &Topology, point: u32) -> Option<Vec<Fan>> {
    let corners = topology.corners_at(point);
    let edges = |corner: u32| [corner, topology.previous(corner)].map(|side| topology.edge(side));
    let mut at_edge: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &corner in corners {
        for edge in edges(corner) {
            at_edge.entry(edge).or_default().push(corner);
        }
    }
    if at_edge.values().any(|corners| corners.len() > 2) {
        return None;
    }
    // From one corner to the next, until there is none or it is the first one again.
    let walk = |start: u32, mut edge: u32| {
        let mut path = vec![];
        let mut last = start;
        loop {
            let beyond = at_edge.get(&edge).into_iter().flatten();
            match beyond.copied().find(|&corner| corner != last) {
                None => return (path, false),
                Some(corner) if corner == start => return (path, true),
                Some(corner) => {
                    path.push(corner);
                    let [a, b] = edges(corner);
                    edge = if a == edge { b } else { a };
                    last = corner;
                }
            }
        }
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut fans = vec![];
    for &corner in corners {
        if seen.contains(&corner) {
            continue;
        }
        let [ahead, behind] = edges(corner);
        let (path, is_closed) = walk(corner, ahead);
        let mut corners = match is_closed {
            true => vec![],
            false => walk(corner, behind).0,
        };
        corners.reverse();
        corners.push(corner);
        corners.extend(path);
        seen.extend(corners.iter().copied());
        fans.push(Fan { corners, is_closed });
    }
    Some(fans)
}

/// Where the neighbours begin that are worth the most together, and how many they are: at least
/// one, and not all. If they are not a ring, they include the first or the last.
fn best_run(worths: &[f64], is_ring: bool) -> Option<(usize, usize)> {
    let count = worths.len();
    if count < 2 {
        return None;
    }
    let total: f64 = worths.iter().sum();
    if !is_ring {
        let mut sum = 0.0;
        let mut best = (f64::NEG_INFINITY, 0, 0);
        for (length, worth) in (1..count).zip(worths) {
            sum += worth;
            for run in [(sum, 0, length), (total - sum, length, count - length)] {
                if run.0 > best.0 {
                    best = run;
                }
            }
        }
        return Some((best.1, best.2));
    }
    // The best without a break, and all but the worst without a break.
    let best = |sign: f64| {
        let mut best = (f64::NEG_INFINITY, 0, 0);
        let (mut sum, mut start) = (0.0, 0);
        for (at, worth) in worths.iter().enumerate() {
            if sum <= 0.0 {
                (sum, start) = (0.0, at);
            }
            sum += worth * sign;
            if sum > best.0 {
                best = (sum, start, at + 1 - start);
            }
        }
        best
    };
    let (inner, start, length) = best(1.0);
    let (loss, from, left_out) = best(-1.0);
    let outer = total + loss;
    if length < count && (inner >= outer || left_out == count) {
        return Some((start, length));
    }
    Some(((from + left_out) % count, count - left_out)).filter(|(_, length)| *length > 0)
}
