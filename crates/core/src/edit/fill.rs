use std::collections::HashSet;

use glam::DVec3;

use super::draft::Draft;
use super::grid_fill::fill_with_grid;
use super::merge::sorted;
use super::space::{area_normal, shows_front};
use super::{ElementKind, Outcome, Work};
use crate::error::CoreError;
use crate::mesh::FaceLook;

/// Lines of edges, each as the points along it.
pub(super) struct Lines {
    pub closed: Vec<Vec<u32>>,
    pub open: Vec<Vec<u32>>,
}

/// Makes faces between what is selected: one for every closed line of edges, one that closes an
/// open line or joins two of them, or one through single points. Two points get an edge. With
/// `grid` many faces with four corners take the place of each one.
pub(crate) fn fill(work: &Work, grid: bool) -> Result<Outcome, CoreError> {
    let topology = work.topology;
    if work.marks.point_list().is_empty() {
        return Err(CoreError::NoElements);
    }
    let mut draft = Draft::with_edges(topology);
    let mut seen = HashSet::new();
    for face in 0..topology.mesh.face_count() as u32 {
        seen.insert(sorted(topology.points(face)));
        draft.keep_face(face);
    }

    // What runs through the mirror is one gap, otherwise there is one on each side.
    let half = work.leading_half().filter(|_| !is_one_line(work));
    let halves = half.and_then(|half| gaps(&half));
    let gaps = halves.or_else(|| gaps(work)).ok_or(CoreError::CannotFill)?;
    let mut edges = vec![];
    let first_new = draft.face_count();
    for outline in gaps {
        let (outline, look) = match outline[..] {
            [_, _] => (outline, FaceLook::default()),
            _ => facing_like_neighbours(work, outline),
        };
        if work.is_uneven(&outline) {
            return Err(CoreError::NotWithMirror);
        }
        let image = work.image_of_outline(&outline);
        let mut outlines: Vec<_> = [outline].into_iter().chain(image).collect();
        outlines.retain(|outline| seen.insert(sorted(outline)));
        match outlines.first() {
            Some(first) if grid && first.len() > 2 => {
                fill_with_grid(work, &mut draft, &outlines, look, &mut seen)?;
                continue;
            }
            _ => {}
        }
        for outline in outlines {
            match outline[..] {
                [a, b] => {
                    draft.add_edge(a, b);
                    edges.push([a, b]);
                }
                _ => draft.push(&outline, look),
            }
        }
    }
    if !edges.is_empty() {
        return Ok(Outcome::with_edges(draft.finish()?, &edges, work.kind));
    }
    let new: Vec<_> = (first_new..draft.face_count()).collect();
    if new.is_empty() {
        return Err(CoreError::CannotFill);
    }
    Ok(Outcome::with_faces(draft.finish()?.mesh, new, work.kind))
}

/// What can be filled, as the points around it. Two points are missing an edge between them.
fn gaps(work: &Work) -> Option<Vec<Vec<u32>>> {
    let points = work.marks.point_list();
    let lines = lines(work, &|edge| work.marks.has_edge(edge));
    match (work.kind, lines) {
        (_, Some(lines)) if lines.closed.iter().map(Vec::len).sum::<usize>() == points.len() => {
            Some(lines.closed)
        }
        (ElementKind::Points, _) => match *points {
            [a, b] => {
                let is_missing = work.topology.edge_between(a, b).is_none();
                is_missing.then(|| vec![vec![a, b]])
            }
            [_, _, _, ..] => Some(vec![around(work, &points)]),
            _ => None,
        },
        (ElementKind::Edges, Some(lines)) => match (&lines.closed[..], &lines.open[..]) {
            ([], [line]) if line.len() > 2 => Some(vec![line.clone()]),
            ([], [first, second]) => Some(vec![joined(work, first, second)]),
            _ => None,
        },
        _ => None,
    }
}

fn is_one_line(work: &Work) -> bool {
    let lines = lines(work, &|edge| work.marks.has_edge(edge));
    lines.is_some_and(|lines| match (&lines.closed[..], &lines.open[..]) {
        ([line], []) | ([], [line]) => line.len() == work.marks.point_list().len(),
        _ => false,
    })
}

/// The lines that the edges of which `is_meant` holds make up. `None` if more than two of them
/// meet in a point: there is no telling where the line goes on.
pub(super) fn lines(work: &Work, is_meant: &dyn Fn(u32) -> bool) -> Option<Lines> {
    let topology = work.topology;
    let marked_at = |point: u32| {
        let edges = topology.edges_at(point).iter().copied();
        edges.filter(|&edge| is_meant(edge)).collect::<Vec<_>>()
    };
    let mut is_used = vec![false; topology.edge_count()];
    let mut lines = Lines {
        closed: vec![],
        open: vec![],
    };
    let mut follow = |start: u32| {
        let mut line = vec![start];
        let mut point = start;
        loop {
            let mut edges = marked_at(point).into_iter();
            let Some(edge) = edges.find(|&edge| !is_used[edge as usize]) else {
                return line;
            };
            is_used[edge as usize] = true;
            let [a, b] = topology.ends(edge);
            point = if a == point { b } else { a };
            line.push(point);
        }
    };
    let points = work.marks.point_list();
    if points.iter().any(|&point| marked_at(point).len() > 2) {
        return None;
    }
    // Open lines from their ends first; what is left afterwards is closed.
    for &point in points.iter().filter(|&&point| marked_at(point).len() == 1) {
        let line = follow(point);
        if line.len() > 1 {
            lines.open.push(line);
        }
    }
    for &point in &points {
        let mut line = follow(point);
        if line.len() > 3 {
            line.pop();
            lines.closed.push(line);
        }
    }
    Some(lines)
}

/// One line on from the end of another, the way round that does not cross over.
fn joined(work: &Work, first: &[u32], second: &[u32]) -> Vec<u32> {
    let ends = |line: &[u32]| {
        let ends = [line.first(), line.last()];
        ends.map(|end| end.map_or(DVec3::ZERO, |&point| work.place(point)))
    };
    let ([a, b], [c, d]) = (ends(first), ends(second));
    let mut second = second.to_vec();
    if b.distance(d) + a.distance(c) < b.distance(c) + a.distance(d) {
        second.reverse();
    }
    [first, &second].concat()
}

/// Single points in the order in which they lie around their middle.
fn around(work: &Work, points: &[u32]) -> Vec<u32> {
    let places: Vec<_> = points.iter().map(|&point| work.place(point)).collect();
    let middle = places.iter().sum::<DVec3>() / places.len() as f64;
    // The plane in which they lie best: through the farthest point and the one that spans most.
    let from_middle = places.iter().map(|place| *place - middle);
    let longest = |a: DVec3, b: DVec3| if b.length() > a.length() { b } else { a };
    let right = from_middle.clone().fold(DVec3::ZERO, longest);
    let spans = from_middle.clone().map(|way| right.cross(way));
    let normal = spans.fold(DVec3::ZERO, longest);
    let up = normal.cross(right).normalize_or_zero();
    let right = right.normalize_or_zero();
    let mut order: Vec<_> = from_middle
        .map(|way| way.dot(up).atan2(way.dot(right)))
        .zip(points.iter().copied())
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    order.into_iter().map(|(_, point)| point).collect()
}

/// Turned so that its front continues that of the faces around it.
fn facing_like_neighbours(work: &Work, mut outline: Vec<u32>) -> (Vec<u32>, FaceLook) {
    let topology = work.topology;
    let next = outline.iter().cycle().skip(1);
    let (mut votes, mut looks) = (0_i64, vec![]);
    for (&a, &b) in outline.iter().zip(next) {
        let edge = topology.edge_between(a, b);
        if let Some([side]) = edge.map(|edge| topology.sides(edge)) {
            // Neighbours run along the edge between them in opposite directions.
            votes += if topology.point(*side) == a { -1 } else { 1 };
            looks.push(topology.mesh.face_look(topology.face(*side) as usize));
        }
    }
    if votes == 0 {
        let places: Vec<_> = outline.iter().map(|&point| work.place(point)).collect();
        votes = if shows_front(area_normal(&places)) {
            1
        } else {
            -1
        };
    }
    if votes < 0 {
        outline.reverse();
    }
    (outline, FaceLook::between(looks))
}
