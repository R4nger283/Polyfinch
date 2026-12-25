//! Slides lines of edges over the surface: every point runs along the edges beside the line, so
//! that the shape around it stays the same.

use std::collections::{BTreeMap, HashMap};

use glam::DVec3;
use serde::{Deserialize, Serialize};

use super::elements::Marks;
use super::mirror::{Mirror, flipped};
use super::space::exact;
use super::topology::{Sets, Topology};
use super::{Outcome, Work};
use crate::document::Document;
use crate::error::CoreError;

/// How one point can slide, for the drag in the window. All in the world.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SlideRail {
    pub from: [f64; 3],
    /// Where it arrives with 1; the same place as `from` if it cannot go that way.
    pub forward: [f64; 3],
    /// Where it arrives with −1.
    pub back: [f64; 3],
}

/// Where a point can go, in the space of the object: with 1 and with −1.
#[derive(Clone, Copy, Default)]
struct Rail([Option<DVec3>; 2]);

/// `amount` 1 or −1 goes all the way to the next line.
pub(crate) fn slide(work: &Work, amount: f32) -> Result<Outcome, CoreError> {
    if !(-1.0..=1.0).contains(&amount) {
        return Err(CoreError::SlideOutOfRange);
    }
    let mesh = work.topology.mesh;
    let mut points = mesh.points().to_vec();
    let (way, share) = (usize::from(amount < 0.0), f64::from(amount.abs()));
    for (point, Rail(ends)) in rails_of(work)? {
        if let Some(end) = ends[way] {
            let place = &mut points[point as usize];
            *place = exact(*place).lerp(end, share).as_vec3().into();
        }
    }
    // Also when a line in the mirror would have to leave it.
    if points == mesh.points() {
        return Err(CoreError::NothingChanges);
    }
    Ok(Outcome {
        mesh: mesh.with_points(points)?,
        elements: work.marks.elements(work.kind, work.topology),
    })
}

/// For every selected point, on both sides of a mirror, in rising order.
fn rails_of(work: &Work) -> Result<BTreeMap<u32, Rail>, CoreError> {
    let mut found = rails(work.topology, &work.marks)?;
    if let Some(mirror) = &work.mirror {
        for (&point, Rail(ends)) in &mut found {
            let place = exact(work.topology.mesh.points()[point as usize]);
            for end in ends.iter_mut().flatten() {
                // Along an edge through the mirror both halves of the line meet in there.
                if mirror.side_at(place) * mirror.side_at(*end) < 0.0 {
                    let share = place.x / (place.x - end.x);
                    *end = DVec3 {
                        x: 0.0,
                        ..place.lerp(*end, share)
                    };
                }
            }
        }
        let own = found.clone();
        for (&point, rail) in &mut found {
            *rail = mirrored(mirror, point, &own).unwrap_or(*rail);
        }
    }
    Ok(found)
}

/// On the side that follows, the mirror image of what happens on the leading one. In the mirror
/// nothing may leave it.
fn mirrored(mirror: &Mirror, point: u32, rails: &BTreeMap<u32, Rail>) -> Option<Rail> {
    let place = exact(mirror.topology().mesh.points()[point as usize]);
    match mirror.side_at(place) {
        0.0 => {
            // Two bodies that touch in the mirror have a point each at one place. They stay
            // together, whichever way each of them would go by itself.
            let one = mirror.image(point).map_or(point, |image| image.min(point));
            let Rail(ends) = rails.get(&one)?;
            Some(Rail(ends.map(|end| end.map(|end| DVec3 { x: 0.0, ..end }))))
        }
        1.0 => None,
        _ => {
            let Rail(ends) = rails.get(&mirror.image(point)?)?;
            Some(Rail(ends.map(|end| end.map(flipped))))
        }
    }
}

impl Document {
    /// How the selected point nearest to a place in the world can slide. `None` if nothing is
    /// selected that can.
    pub fn slide_rail(&self, near: [f64; 3]) -> Result<Option<SlideRail>, CoreError> {
        let edit = self.editing()?;
        let mesh = self.mesh(self.object(edit.object)?.mesh)?;
        let topology = Topology::of(mesh);
        let work = self.work(edit, &topology)?;
        let rails = match rails_of(&work) {
            Err(CoreError::NeedsEdges | CoreError::CannotSlide) => return Ok(None),
            rails => rails?,
        };
        let world = |place: DVec3| work.space.to_world_exact(place);
        let near = DVec3::from(near);
        let away = |rail: &SlideRail| near.distance_squared(rail.from.into());
        let rails = rails.into_iter().filter_map(|(point, Rail(ends))| {
            let from = exact(mesh.points()[point as usize]);
            let ends = ends.map(|end| end.unwrap_or(from));
            let [forward, back] = ends.map(|end| world(end).into());
            (ends != [from; 2]).then(|| SlideRail {
                from: world(from).into(),
                forward,
                back,
            })
        });
        Ok(rails.min_by(|a, b| away(a).total_cmp(&away(b))))
    }
}

/// For every point of the selected edges, in rising order.
fn rails(topology: &Topology, marks: &Marks) -> Result<BTreeMap<u32, Rail>, CoreError> {
    let edges = marks.edge_list();
    if edges.is_empty() {
        return Err(CoreError::NeedsEdges);
    }
    let marked_at = |point: u32| {
        let around = topology.edges_at(point).iter();
        around.filter(|&&edge| marks.has_edge(edge)).count()
    };
    // At a crossing there are more than two sides to slide to.
    let is_line = |&edge: &u32| {
        let ends = topology.ends(edge);
        topology.sides(edge).len() <= 2 && ends.iter().all(|&end| marked_at(end) <= 2)
    };
    if !edges.iter().all(is_line) {
        return Err(CoreError::CannotSlide);
    }

    // Every side of a selected edge is a corner. Those that meet beside the line belong together.
    let mut together = Sets::new(topology.mesh.corner_count());
    let mut ways: Vec<(u32, u32, DVec3)> = vec![];
    for &edge in &edges {
        for &side in topology.sides(edge) {
            for at_end in [false, true] {
                let turn = Turn::around(topology, marks, side, at_end);
                if let Some(next) = turn.next_side {
                    together.join(side, next);
                }
                ways.push((side, turn.point, turn.target));
            }
        }
    }

    // Both sides of an edge go opposite ways; that fixes the sides of the whole line.
    let mut lines = Sets::new(topology.mesh.corner_count());
    for &edge in &edges {
        if let [a, b] = *topology.sides(edge) {
            lines.join(together.find(a), together.find(b));
        }
    }
    let mut forward: HashMap<u32, bool> = HashMap::new();
    let mut waiting: Vec<u32> = edges.clone();
    waiting.reverse();
    let mut near: HashMap<u32, Vec<u32>> = HashMap::new();
    for &edge in &edges {
        for &side in topology.sides(edge) {
            near.entry(together.find(side)).or_default().push(edge);
        }
    }
    while let Some(edge) = waiting.pop() {
        let sides = topology.sides(edge).iter();
        let sides: Vec<_> = sides.map(|&side| together.find(side)).collect();
        let known = sides.iter().position(|side| forward.contains_key(side));
        let new: Vec<_> = match (&sides[..], known) {
            ([one], None) => vec![(*one, true)],
            ([a, b], None) => vec![(*a, true), (*b, false)],
            ([a, b], Some(known)) => {
                let (known, other) = if known == 0 { (a, b) } else { (b, a) };
                vec![(*other, !forward[known])]
            }
            _ => vec![],
        };
        for (side, is_forward) in new {
            if let std::collections::hash_map::Entry::Vacant(place) = forward.entry(side) {
                place.insert(is_forward);
                waiting.extend(near.get(&side).into_iter().flatten());
            }
        }
    }

    let place = |point: u32| exact(topology.mesh.points()[point as usize]);
    // Several lines go the same way, as far as one can say that.
    let mut leads: BTreeMap<u32, DVec3> = BTreeMap::new();
    for &(side, point, target) in &ways {
        let group = together.find(side);
        let way = target - place(point);
        let way = if forward.get(&group) == Some(&true) {
            way
        } else {
            -way
        };
        *leads.entry(lines.find(group)).or_default() += way;
    }
    let first = leads.values().next().copied().unwrap_or_default();
    let mut found: BTreeMap<u32, [(DVec3, f64); 2]> = BTreeMap::new();
    for (side, point, target) in ways {
        let group = together.find(side);
        let turned = leads[&lines.find(group)].dot(first) < 0.0;
        let is_forward = (forward.get(&group) == Some(&true)) != turned;
        let sum = &mut found.entry(point).or_default()[usize::from(!is_forward)];
        *sum = (sum.0 + target, sum.1 + 1.0);
    }
    let rail =
        |sums: [(DVec3, f64); 2]| Rail(sums.map(|(sum, count)| (count > 0.0).then(|| sum / count)));
    let rails = found.into_iter().map(|(point, sums)| (point, rail(sums)));
    Ok(rails.collect())
}

/// What lies beside a line at one of its points, on one side of the line.
struct Turn {
    point: u32,
    /// Where the point slides to on this side.
    target: DVec3,
    /// The same side of the next selected edge.
    next_side: Option<u32>,
}

impl Turn {
    /// From one side of a selected edge around the end or the beginning of it, face by face.
    fn around(topology: &Topology, marks: &Marks, side: u32, at_end: bool) -> Self {
        // The corner of a face at the point, the side that leads on around the point, and the
        // corner on the other end of that side.
        let place = |point: u32| exact(topology.mesh.points()[point as usize]);
        let beside = |side: u32| match at_end {
            true => topology.next(side),
            false => topology.previous(side),
        };
        let far = |side: u32| match at_end {
            true => topology.point(topology.next(side)),
            false => topology.point(side),
        };
        let start = topology.edge(side);
        let point = match at_end {
            true => topology.point(topology.next(side)),
            false => topology.point(side),
        };
        let mut across = vec![];
        let mut next_side = None;
        let mut current = beside(side);
        loop {
            let edge = topology.edge(current);
            if marks.has_edge(edge) {
                next_side = (edge != start).then_some(current);
                break;
            }
            across.push(place(far(current)));
            let Some([a, b]) = topology.joined_sides(edge) else {
                break;
            };
            current = beside(if a == current { b } else { a });
        }
        let target = if across.is_empty() {
            inside(topology, marks, topology.face(side), point)
        } else if next_side.is_some() {
            across.iter().sum::<DVec3>() / across.len() as f64
        } else {
            // The line ends here, or the surface does: along the nearest edge.
            across[0]
        };
        Self {
            point,
            target,
            next_side,
        }
    }
}

/// Where a corner of a face goes if both of its sides move inwards.
fn inside(topology: &Topology, marks: &Marks, face: u32, point: u32) -> DVec3 {
    let around = topology.points(face);
    let place = |&point: &u32| exact(topology.mesh.points()[point as usize]);
    let sides = topology.corners(face);
    let marked = sides.filter(|&side| marks.has_edge(topology.edge(side)));
    if let ([a, b, c, d], 2) = (around, marked.count()) {
        let opposite = match point {
            it if it == *a => c,
            it if it == *b => d,
            it if it == *c => a,
            _ => b,
        };
        return place(opposite);
    }
    around.iter().map(place).sum::<DVec3>() / around.len() as f64
}
