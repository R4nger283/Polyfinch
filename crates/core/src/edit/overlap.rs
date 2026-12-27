//! Faces that have come to lie on each other because points became one. Two that look to opposite
//! sides enclose nothing any more: both go, and the surface goes on beside them, so that a closed
//! body stays closed. Where no other surface needs the place, as in a sheet that has been folded,
//! one of them stays. How the parts are numbered decides nothing here.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use glam::DVec3;

use super::draft::Draft;
use super::merge::sorted;
use super::space::{area_normal, exact};
use super::topology::{Sets, Topology};
use crate::mesh::FaceLook;

/// What is left of a face, or of a part of it. With two corners it is only an edge.
pub(super) struct Rest {
    pub face: u32,
    pub corners: Vec<u32>,
    pub look: FaceLook,
}

/// Faces with the same corners in the same order, seen from either side.
struct Stack {
    /// As the ones in front have it.
    outline: Vec<u32>,
    /// Which of the rests, and whether it is one of those in front.
    members: Vec<(usize, bool)>,
}

impl Stack {
    fn one_of(&self, is_front: bool) -> Option<usize> {
        let mut members = self.members.iter();
        let found = members.find(|member| member.1 == is_front);
        found.map(|&(rest, _)| rest)
    }
}

/// An edge of faces of which both may go.
#[derive(Default)]
struct Edge {
    /// The most faces that one of the edges had that have become this one.
    before: usize,
    /// How many other faces it has.
    others: usize,
    /// How many more of those run from its lower to its higher point than back.
    turn: i32,
    /// The stacks around it, and whether their front runs from the lower to the higher point.
    pairs: Vec<(usize, bool)>,
}

impl Edge {
    fn add(&mut self, is_rising: bool) {
        self.others += 1;
        self.turn += if is_rising { 1 } else { -1 };
    }
}

/// Takes out of `rests`, which stand in the order of their faces, what is there twice. The draft
/// knows where the points are now, and `target` what each of them has become.
pub(super) fn without_doubles(
    topology: &Topology,
    draft: &Draft,
    target: &[u32],
    mut rests: Vec<Rest>,
) -> Vec<Rest> {
    let stacks = stacks(topology, &rests);
    if stacks.is_empty() {
        return rests;
    }
    let mut is_out = vec![false; rests.len()];
    let mut pairs = vec![];
    for stack in stacks {
        let look = FaceLook::between(stack.members.iter().map(|&(rest, _)| rests[rest].look));
        for &(rest, _) in &stack.members {
            is_out[rest] = true;
            rests[rest].look = look;
        }
        let in_front = stack.members.iter().filter(|member| member.1).count();
        let behind = stack.members.len() - in_front;
        if in_front == behind {
            pairs.push(stack);
        } else if let Some(rest) = stack.one_of(in_front > behind) {
            is_out[rest] = false;
        }
    }

    let edges = edges(topology, target, &rests, &is_out, &pairs);
    // Two sheets lie on each other, each made of the fronts or the backs of stacks that hang
    // together: twice the number of the stack for its front, and one more for its back.
    let mut sheets = Sets::new(2 * pairs.len());
    for edge in edges.values().filter(|edge| edge.others == 0) {
        for two in edge.pairs.windows(2) {
            let [(a, a_rises), (b, b_rises)] = [two[0], two[1]];
            // Neighbours that agree run along their edge in opposite ways.
            let turned = usize::from(a_rises == b_rises);
            for side in 0..2 {
                sheets.join((2 * a + side) as u32, (2 * b + (side ^ turned)) as u32);
            }
        }
    }
    // Where the surface goes on beside them there is no room for one more.
    let mut goes = vec![false; 2 * pairs.len()];
    for edge in edges.values() {
        if edge.others + 1 > edge.before.max(2) {
            let sides = edge
                .pairs
                .iter()
                .flat_map(|&(pair, _)| [2 * pair, 2 * pair + 1]);
            sides.for_each(|side| goes[sheets.find(side as u32) as usize] = true);
        }
    }

    let has_stayed = |rest: usize| {
        let mut points = topology.points(rests[rest].face).iter();
        points.all(|&point| {
            draft.point(target[point as usize]) == topology.mesh.points()[point as usize]
        })
    };
    let mut worth = vec![Worth::default(); 2 * pairs.len()];
    for (pair, stack) in pairs.iter().enumerate() {
        let own = Worth::of(stack, &edges, draft, &has_stayed);
        for (side, sign) in [(2 * pair, 1.0), (2 * pair + 1, -1.0)] {
            worth[sheets.find(side as u32) as usize].add(&own, sign);
        }
    }
    let mut bare = BTreeSet::new();
    for (pair, stack) in pairs.iter().enumerate() {
        let sheet = sheets.find(2 * pair as u32) as usize;
        if goes[sheet] {
            bare.extend(ways(&stack.outline).map(rising));
        } else if let Some(rest) = stack.one_of(worth[sheet].is_better()) {
            is_out[rest] = false;
        }
    }
    let mut is_out = is_out.into_iter();
    rests.retain(|rest| {
        // Nor does an edge stay behind where they were.
        let is_bare =
            rest.corners.len() == 2 && ways(&rest.corners).any(|it| bare.contains(&rising(it)));
        !is_out.next().unwrap_or(false) && !is_bare
    });
    rests
}

/// The faces that have come to lie on each other. Those that did so before are left as they are.
fn stacks(topology: &Topology, rests: &[Rest]) -> Vec<Stack> {
    let mut found: HashMap<Vec<u32>, Vec<(usize, bool)>> = HashMap::new();
    for (number, rest) in rests.iter().enumerate() {
        if rest.corners.len() > 2 {
            let (outline, is_front) = outline(&rest.corners);
            found.entry(outline).or_default().push((number, is_front));
        }
    }
    let was_so = |members: &[(usize, bool)]| {
        let old = |member: &(usize, bool)| rests[member.0].face;
        let points = |face: u32| sorted(topology.points(face));
        members.windows(2).all(|two| {
            let (a, b) = (old(&two[0]), old(&two[1]));
            a != b && points(a) == points(b)
        })
    };
    let mut stacks: Vec<_> = found
        .into_iter()
        .filter(|(_, members)| members.len() > 1 && !was_so(members))
        .map(|(outline, members)| Stack { outline, members })
        .collect();
    stacks.sort_unstable_by(|a, b| a.members.cmp(&b.members));
    stacks
}

/// The corners from the lowest one on, in the direction of its lower neighbour, and whether that
/// is the way they run.
pub(super) fn outline(corners: &[u32]) -> (Vec<u32>, bool) {
    let first = (0..corners.len()).min_by_key(|&at| corners[at]);
    let mut there = corners.to_vec();
    there.rotate_left(first.unwrap_or(0));
    let mut back = there.clone();
    if let Some(others) = back.get_mut(1..) {
        others.reverse();
    }
    let is_front = there <= back;
    (if is_front { there } else { back }, is_front)
}

/// Its sides, each from its first to its second point.
fn ways(outline: &[u32]) -> impl Iterator<Item = [u32; 2]> + '_ {
    let next = outline.iter().cycle().skip(1);
    outline.iter().zip(next).map(|(&a, &b)| [a, b])
}

fn rising([a, b]: [u32; 2]) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

fn edges(
    topology: &Topology,
    target: &[u32],
    rests: &[Rest],
    is_out: &[bool],
    pairs: &[Stack],
) -> BTreeMap<[u32; 2], Edge> {
    let mut edges: BTreeMap<_, Edge> = BTreeMap::new();
    for (pair, stack) in pairs.iter().enumerate() {
        for [a, b] in ways(&stack.outline) {
            let edge = edges.entry(rising([a, b])).or_default();
            edge.pairs.push((pair, a < b));
        }
    }
    if edges.is_empty() {
        return edges;
    }
    let mut is_rest = vec![false; topology.mesh.face_count()];
    for rest in rests {
        is_rest[rest.face as usize] = true;
    }
    for old in 0..topology.edge_count() as u32 {
        let ends = topology.ends(old).map(|point| target[point as usize]);
        let Some(edge) = edges.get_mut(&rising(ends)) else {
            continue;
        };
        let sides = topology.sides(old);
        edge.before = edge.before.max(sides.len());
        // A face that is no rest has the points that it had.
        let whole = sides
            .iter()
            .filter(|&&side| !is_rest[topology.face(side) as usize]);
        for &side in whole {
            edge.add(topology.point(side) < topology.point(topology.next(side)));
        }
    }
    let staying = rests.iter().zip(is_out).filter(|(_, is_out)| !**is_out);
    for (rest, _) in staying.filter(|(rest, _)| rest.corners.len() > 2) {
        for [a, b] in ways(&rest.corners) {
            if let Some(edge) = edges.get_mut(&rising([a, b])) {
                edge.add(a < b);
            }
        }
    }
    edges
}

/// How much speaks for one of two sheets and against the other one: what comes first counts, and
/// the next only where that is even. With each value goes the size of what it is made of.
#[derive(Clone, Default)]
struct Worth([[f64; 2]; 6]);

impl Worth {
    fn of(
        stack: &Stack,
        edges: &BTreeMap<[u32; 2], Edge>,
        draft: &Draft,
        has_stayed: &dyn Fn(usize) -> bool,
    ) -> Self {
        // It looks to the same side as its neighbours,
        let agreeing = ways(&stack.outline).filter_map(|[a, b]| {
            let turn = edges.get(&rising([a, b]))?.turn;
            Some(if a < b { -turn } else { turn })
        });
        // it is where it was,
        let staying = stack.members.iter().map(|&(rest, is_front)| {
            let sign = if is_front { 1 } else { -1 };
            i32::from(has_stayed(rest)) * sign
        });
        // and what goes for every surface (`shows_front`): it faces up or to the front, otherwise
        // outwards, which is the same on both sides of a mirror.
        let places = stack.outline.iter().map(|&point| exact(draft.point(point)));
        let places: Vec<_> = places.collect();
        let middle = places.iter().sum::<DVec3>() / places.len() as f64;
        let normal = area_normal(&places);
        let area = normal.length();
        Self([
            [f64::from(agreeing.sum::<i32>()), 1.0],
            [f64::from(staying.sum::<i32>()), 1.0],
            [normal.z, area],
            [-normal.y, area],
            [middle.dot(normal), middle.length() * area],
            [normal.x, area],
        ])
    }

    fn add(&mut self, other: &Self, sign: f64) {
        for (own, other) in self.0.iter_mut().zip(other.0) {
            own[0] += sign * other[0];
            own[1] += other[1];
        }
    }

    fn is_better(&self) -> bool {
        let mut values = self.0.iter();
        let first = values.find(|[value, size]| value.abs() > 1e-6 * size);
        first.is_none_or(|[value, _]| *value > 0.0)
    }
}
