//! Faces inside of a body, which nobody sees from outside.
//!
//! Around an edge the faces part the space like the pages of an open book. Two sides of faces that
//! look into the same gap between two pages look into the same room, and so on from edge to edge:
//! what hangs together like that is the whole skin of one room, or that of everything outside.
//! Seen from its room, a skin has a negative volume; the one that is seen from outside has as much
//! as all rooms together. A face is inside if neither of its sides belongs to the outside.
//!
//! Where the order around an edge cannot be told, all rooms there count as one. That way too little
//! may be found, but never a face that can be seen.

use glam::DVec3;

use super::Work;
use super::find::ROUNDING;
use super::topology::Sets;

/// The part of the front of a face in [`Sets`] of all sides, and the one of its back.
fn front(face: u32) -> u32 {
    2 * face
}
fn back(face: u32) -> u32 {
    2 * face + 1
}

pub(super) fn faces_inside(work: &Work) -> Vec<u32> {
    let topology = work.topology;
    let edges = 0..topology.edge_count() as u32;
    // A wall between two rooms meets their other walls at edges with three faces or more.
    if !edges.clone().any(|edge| topology.sides(edge).len() > 2) {
        return Vec::new();
    }
    let normals = work.face_normals();
    let mut rooms = Sets::new(2 * normals.len());
    // What hangs together by its edges; every body has an outside of its own.
    let mut bodies = Sets::new(normals.len());
    for edge in edges {
        let sides = topology.sides(edge);
        for pair in sides.windows(2) {
            bodies.join(topology.face(pair[0]), topology.face(pair[1]));
        }
        // Turning counter-clockwise around an edge that a face runs along, one comes from the
        // back of the face and goes on from its front.
        let runs_along = |side: u32| topology.point(side) == topology.ends(edge)[0];
        let sides_of = |side: u32| {
            let face = topology.face(side);
            match runs_along(side) {
                true => [back(face), front(face)],
                false => [front(face), back(face)],
            }
        };
        if let Some(fan) = fan(work, edge, &normals) {
            for (&side, &next) in fan.iter().zip(fan.iter().cycle().skip(1)) {
                rooms.join(sides_of(side)[1], sides_of(next)[0]);
            }
        } else {
            let first = sides_of(sides[0])[0];
            for side in sides.iter().flat_map(|&side| sides_of(side)) {
                rooms.join(first, side);
            }
        }
    }

    // Six times the volume of every skin; how much of that may be rounding, for every body.
    let mut volumes = vec![0.0; 2 * normals.len()];
    let mut roundings = vec![0.0; normals.len()];
    let origin = work.place(0);
    for (face, normal) in (0_u32..).zip(&normals) {
        let part = normal.dot(work.place(topology.points(face)[0]) - origin);
        volumes[rooms.find(front(face)) as usize] += part;
        volumes[rooms.find(back(face)) as usize] -= part;
        roundings[bodies.find(face) as usize] += part.abs() * 1e-9;
    }
    // Without any volume there is no room: an open sheet is seen from both sides.
    let mut has_rooms = vec![false; normals.len()];
    let faces = 0..normals.len() as u32;
    for face in faces.clone() {
        let body = bodies.find(face) as usize;
        for side in [front(face), back(face)] {
            has_rooms[body] |= volumes[rooms.find(side) as usize] > roundings[body];
        }
    }
    let is_inside = |&face: &u32| {
        let body = bodies.find(face) as usize;
        let mut sides = [front(face), back(face)].into_iter();
        // The gap between two faces in one place has no volume, but is not outside either.
        has_rooms[body] && sides.all(|side| volumes[rooms.find(side) as usize] <= roundings[body])
    };
    faces.filter(is_inside).collect()
}

/// More faces than this at one edge are no model but a broken file, and each is compared with all
/// others.
const MOST_PAGES: usize = 100;

/// A face at an edge.
struct Page {
    side: u32,
    angle: f64,
    /// The first one in the same place, and the order among those.
    leader: u32,
    rank: i32,
}

/// The sides at an edge in the order in which one meets their faces when turning around it
/// counter-clockwise. `None` if that cannot be told.
fn fan(work: &Work, edge: u32, normals: &[DVec3]) -> Option<Vec<u32>> {
    let topology = work.topology;
    let sides = topology.sides(edge);
    // One or two of them have only one order.
    if sides.len() < 3 {
        return Some(sides.to_vec());
    }
    if sides.len() > MOST_PAGES {
        return None;
    }
    let axis = work.edge_way(edge).normalize_or_zero();
    let runs_along = |side: u32| topology.point(side) == topology.ends(edge)[0];
    // From the edge into the face.
    let way = |side: u32| {
        let way = normals[topology.face(side) as usize].cross(axis);
        let way = if runs_along(side) { way } else { -way };
        way.normalize_or_zero()
    };
    let first = way(sides[0]);
    let beside = axis.cross(first);
    let outline = |side: u32| {
        let mut points = topology.points(topology.face(side)).to_vec();
        points.sort_unstable();
        points
    };

    let mut pages: Vec<Page> = Vec::with_capacity(sides.len());
    for (number, &side) in (1_i32..).zip(sides) {
        let way = way(side);
        if way == DVec3::ZERO {
            return None;
        }
        let angle = way.dot(beside).atan2(way.dot(first));
        let is_same = |page: &&Page| {
            page.leader == page.side
                && apart(page.angle, angle) < ROUNDING
                && outline(page.side) == outline(side)
        };
        // Of two faces in one place each has to be on the same side of the other all around. The
        // others go behind the first one, so that a body that looks outwards keeps its own face.
        let (leader, angle, rank) = match pages.iter().find(is_same) {
            Some(page) if runs_along(page.side) => (page.side, page.angle, -number),
            Some(page) => (page.side, page.angle, number),
            None => (side, angle, 0),
        };
        pages.push(Page {
            side,
            angle,
            rank,
            leader,
        });
    }
    pages.sort_by(|a, b| a.angle.total_cmp(&b.angle).then(a.rank.cmp(&b.rank)));
    let next = pages.iter().cycle().skip(1);
    let mut pairs = pages.iter().zip(next);
    let is_clear = pairs.all(|(page, next)| {
        page.leader == next.leader || apart(page.angle, next.angle) >= ROUNDING
    });
    is_clear.then(|| pages.iter().map(|page| page.side).collect())
}

/// How far two angles are apart, whichever way around.
fn apart(a: f64, b: f64) -> f64 {
    let apart = (a - b).abs();
    apart.min(std::f64::consts::TAU - apart)
}
