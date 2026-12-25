//! Choosing along the surface: the shortest way between two parts, and every n-th of a row.

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, VecDeque};

use glam::DVec3;

use super::space::exact;
use super::{Elements, Work};
use crate::document::Document;
use crate::error::CoreError;

const MAX_STEP: u32 = 1000;

impl Document {
    /// Selects the shortest way over the surface between the two selected points, edges or faces.
    pub(crate) fn select_path(&mut self) -> Result<(), CoreError> {
        // Of a mirrored selection only the leading half: the images follow by themselves.
        self.choose(|work, elements| {
            let path = match elements {
                Elements::Points(list) => {
                    let [a, b] = only_two(list)?;
                    point_path(work, &[a], &[b]).map(Elements::Points)
                }
                Elements::Edges(list) => {
                    let [a, b] = only_two(list)?;
                    let points = point_path(work, &a, &b);
                    points.map(|points| {
                        let between = points.windows(2).map(|pair| [pair[0], pair[1]]);
                        Elements::Edges(between.chain([a, b]).collect())
                    })
                }
                Elements::Faces(list) => {
                    let [a, b] = only_two(list)?;
                    face_path(work, a, b).map(Elements::Faces)
                }
            };
            path.ok_or(CoreError::NotConnected)
        })
    }

    /// Of every row or patch that hangs together, keeps every `step`-th part. The first `first`
    /// ones are passed over.
    pub(crate) fn select_every(&mut self, step: u32, first: u32) -> Result<(), CoreError> {
        if !(2..=MAX_STEP).contains(&step) {
            let (min, max) = (2.0, MAX_STEP as f32);
            return Err(CoreError::ValueOutOfRange { min, max });
        }
        self.choose(|work, elements| {
            if elements.is_empty() {
                return Err(CoreError::NoElements);
            }
            let steps = steps_from_the_end(&neighbours(work, elements), &places(work, elements));
            let stays = |index: usize| steps[index] % step == first % step;
            Ok(match elements {
                Elements::Points(list) => Elements::Points(kept(list, stays)),
                Elements::Edges(list) => Elements::Edges(kept(list, stays)),
                Elements::Faces(list) => Elements::Faces(kept(list, stays)),
            })
        })
    }
}

fn only_two<T: Copy>(list: &[T]) -> Result<[T; 2], CoreError> {
    match *list {
        [a, b] => Ok([a, b]),
        _ => Err(CoreError::NeedsTwo),
    }
}

fn kept<T: Copy>(list: &[T], stays: impl Fn(usize) -> bool) -> Vec<T> {
    let list = list.iter().enumerate();
    list.filter(|&(index, _)| stays(index))
        .map(|(_, &item)| item)
        .collect()
}

/// Makes ways that lead away from the straight line between both ends a little longer. Among
/// many equally short ones, as on a grid, the one that looks the most direct is then found,
/// however the points are numbered.
struct Straight {
    from: DVec3,
    way: DVec3,
}

impl Straight {
    /// By how much, as a part of the length: far more than rounding, far less than anyone sees.
    const MOST: f64 = 1e-4;

    fn between(from: DVec3, to: DVec3) -> Self {
        let way = to - from;
        Self { from, way }
    }

    fn cost(&self, length: f64, middle: DVec3) -> f64 {
        let whole = self.way.length();
        if whole <= 0.0 {
            return length;
        }
        let beside = middle - self.from;
        let along = (beside.dot(self.way) / (whole * whole)).clamp(0.0, 1.0);
        let away = (beside - self.way * along).length() / whole;
        length * (1.0 + Self::MOST * away.min(1.0))
    }
}

fn point_path(work: &Work, from: &[u32], to: &[u32]) -> Option<Vec<u32>> {
    let topology = work.topology;
    let straight = Straight::between(work.middle(from), work.middle(to));
    shortest(topology.mesh.point_count(), from, to, |point, visit| {
        for &edge in topology.edges_at(point) {
            let ends = topology.ends(edge);
            let cost = straight.cost(work.edge_way(edge).length(), work.middle(&ends));
            visit(if ends[0] == point { ends[1] } else { ends[0] }, cost);
        }
    })
}

/// Over the edges, from middle to middle.
fn face_path(work: &Work, from: u32, to: u32) -> Option<Vec<u32>> {
    let topology = work.topology;
    let count = topology.mesh.face_count();
    let middles = (0..count as u32).map(|face| work.middle(topology.points(face)));
    let middles: Vec<_> = middles.collect();
    let straight = Straight::between(middles[from as usize], middles[to as usize]);
    shortest(count, &[from], &[to], |face, visit| {
        for corner in topology.corners(face) {
            let edge = topology.edge(corner);
            let gate = work.middle(&topology.ends(edge));
            for &side in topology.sides(edge) {
                let next = topology.face(side);
                if next != face {
                    let length = middles[face as usize].distance(gate)
                        + gate.distance(middles[next as usize]);
                    visit(next, straight.cost(length, gate));
                }
            }
        }
    })
}

/// E. W. Dijkstra's algorithm (1959). `each_next` tells for a place where it leads to, and how
/// far that is.
fn shortest(
    count: usize,
    from: &[u32],
    to: &[u32],
    each_next: impl Fn(u32, &mut dyn FnMut(u32, f64)),
) -> Option<Vec<u32>> {
    let mut costs = vec![f64::INFINITY; count];
    let mut before = vec![None; count];
    // The bits of numbers that are not negative have the same order as the numbers.
    let mut open = BinaryHeap::new();
    for &start in from {
        costs[start as usize] = 0.0;
        open.push(Reverse((0.0_f64.to_bits(), start)));
    }
    while let Some(Reverse((cost, at))) = open.pop() {
        if to.contains(&at) {
            let path = std::iter::successors(Some(at), |&at| before[at as usize]);
            return Some(path.collect());
        }
        let cost = f64::from_bits(cost);
        if cost > costs[at as usize] {
            continue;
        }
        each_next(at, &mut |next, length| {
            let cost = cost + length;
            if cost < costs[next as usize] {
                costs[next as usize] = cost;
                before[next as usize] = Some(at);
                open.push(Reverse((cost.to_bits(), next)));
            }
        });
    }
    None
}

/// Which of some elements are next to each other, by their place in the list. As groups in which
/// everyone is next to everyone else: where thousands of edges meet in a point, there would be
/// millions of pairs.
struct Near {
    groups: Vec<Vec<usize>>,
    /// The groups of each element.
    of: Vec<Vec<usize>>,
    /// How many others are next to each.
    counts: Vec<usize>,
}

impl Near {
    fn new(count: usize, groups: impl Iterator<Item = Vec<usize>>) -> Self {
        let groups: Vec<_> = groups.filter(|group| group.len() > 1).collect();
        let (mut of, mut counts) = (vec![vec![]; count], vec![0; count]);
        for (number, group) in groups.iter().enumerate() {
            for &item in group {
                of[item].push(number);
                counts[item] += group.len() - 1;
            }
        }
        Self { groups, of, counts }
    }

    fn others(&self, item: usize) -> impl Iterator<Item = usize> + '_ {
        let groups = self.of[item].iter();
        let all = groups.flat_map(|&group| self.groups[group].iter().copied());
        all.filter(move |&other| other != item)
    }

    /// Calls `visit` with everyone in the groups of an element that were not `open`ed before.
    fn open(&self, item: usize, open: &mut [bool], mut visit: impl FnMut(usize)) {
        for &group in &self.of[item] {
            if !std::mem::replace(&mut open[group], true) {
                self.groups[group].iter().for_each(|&other| visit(other));
            }
        }
    }
}

/// Points are next to each other along edges and faces across edges. Edges end to end, or side by
/// side across a quad if they do not touch.
fn neighbours(work: &Work, elements: &Elements) -> Near {
    let topology = work.topology;
    let once = |mut numbers: Vec<u32>| {
        numbers.sort_unstable();
        numbers.dedup();
        numbers.into_iter()
    };
    match elements {
        Elements::Points(list) => {
            let place = |point: u32| list.binary_search(&point).ok();
            let edges = list.iter().flat_map(|&point| topology.edges_at(point));
            let pairs = once(edges.copied().collect()).map(|edge| {
                let ends = topology.ends(edge).into_iter();
                ends.filter_map(place).collect()
            });
            Near::new(list.len(), pairs)
        }
        Elements::Faces(list) => {
            let corners = list.iter().flat_map(|&face| topology.corners(face));
            let edges = once(corners.map(|corner| topology.edge(corner)).collect());
            let groups = edges.map(|edge| {
                let faces = topology.sides(edge).iter().map(|&side| topology.face(side));
                let faces = once(faces.collect());
                faces
                    .filter_map(|face| list.binary_search(&face).ok())
                    .collect()
            });
            let mut near = Near::new(list.len(), groups);
            // Two faces can have several edges in common.
            for item in 0..list.len() {
                if near.of[item].len() > 1 {
                    near.counts[item] = near.others(item).collect::<BTreeSet<_>>().len();
                }
            }
            near
        }
        Elements::Edges(list) => {
            let place = |edge: u32| list.binary_search(&topology.ends(edge)).ok();
            let at = |point: u32| {
                let edges = topology.edges_at(point).iter();
                edges.filter_map(|&edge| place(edge)).collect::<Vec<_>>()
            };
            let touching = || once(list.as_flattened().to_vec()).map(at);
            let near = Near::new(list.len(), touching());
            let is_alone: Vec<_> = near.counts.iter().map(|&count| count == 0).collect();
            let across = list.iter().enumerate().flat_map(|(own, &[a, b])| {
                let edge = topology.edge_between(a, b).filter(|_| is_alone[own]);
                let sides = edge.map_or(&[][..], |edge| topology.sides(edge)).iter();
                let quads = sides.filter(|&&side| topology.corners(topology.face(side)).len() == 4);
                let across = quads
                    .map(|&side| topology.edge(topology.next(topology.next(side))))
                    .filter_map(place);
                // Each pair once.
                let across = across.filter(|&other| is_alone[other] && own < other);
                across.map(|other| vec![own, other]).collect::<Vec<_>>()
            });
            Near::new(list.len(), touching().chain(across))
        }
    }
}

/// The middle of each, in the object's own space.
fn places(work: &Work, elements: &Elements) -> Vec<DVec3> {
    let topology = work.topology;
    let middle = |points: &[u32]| {
        let places = points.iter();
        let places = places.map(|&point| exact(topology.mesh.points()[point as usize]));
        places.sum::<DVec3>() / points.len() as f64
    };
    match elements {
        Elements::Points(list) => list.iter().map(|&point| middle(&[point])).collect(),
        Elements::Edges(list) => list.iter().map(|ends| middle(ends)).collect(),
        Elements::Faces(list) => {
            let faces = list.iter();
            faces.map(|&face| middle(topology.points(face))).collect()
        }
    }
}

/// How many steps each is away from where its row begins: at an end, and among equals at the
/// lowest place. In a closed row and in a patch the steps are counted all ways at once, which
/// gives a patch the pattern of a chessboard.
fn steps_from_the_end(near: &Near, places: &[DVec3]) -> Vec<u32> {
    let mut steps = vec![0; places.len()];
    let mut is_seen = vec![false; places.len()];
    let mut is_counted = vec![false; places.len()];
    let [mut seen_groups, mut counted_groups] = [
        vec![false; near.groups.len()],
        vec![false; near.groups.len()],
    ];
    for any in 0..places.len() {
        if is_seen[any] {
            continue;
        }
        is_seen[any] = true;
        let mut piece = vec![any];
        let mut done = 0;
        while let Some(&item) = piece.get(done) {
            done += 1;
            near.open(item, &mut seen_groups, |next| {
                if !std::mem::replace(&mut is_seen[next], true) {
                    piece.push(next);
                }
            });
        }
        let is_before = |a: &usize, b: &usize| {
            let [one, other] = [a, b].map(|&it| [places[it].z, places[it].y, places[it].x]);
            let ends = near.counts[*a].cmp(&near.counts[*b]);
            let axes = one.iter().zip(&other);
            axes.fold(ends, |order, (one, other)| order.then(one.total_cmp(other)))
        };
        let start = piece.into_iter().min_by(is_before).unwrap_or(any);
        is_counted[start] = true;
        let mut open = VecDeque::from([start]);
        while let Some(item) = open.pop_front() {
            near.open(item, &mut counted_groups, |next| {
                if !std::mem::replace(&mut is_counted[next], true) {
                    steps[next] = steps[item] + 1;
                    open.push_back(next);
                }
            });
        }
    }
    steps
}

impl Work<'_> {
    /// Of these points, in the world.
    pub(super) fn middle(&self, points: &[u32]) -> DVec3 {
        let sum: DVec3 = points.iter().map(|&point| self.place(point)).sum();
        sum / points.len() as f64
    }
}
