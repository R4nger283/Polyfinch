//! Which faces stay together. Small patches that hardly bend are joined step by step, the longest
//! common border first, as long as the result can still be laid flat.
//!
//! Whether it can is known without trying: what cannot be flattened is the curvature inside of a
//! piece (the part of the full turn that is missing around its points; Gauss). The wall of a
//! cylinder has none and becomes one strip, a ball has a lot of it and becomes several pieces.
//!
//! None of this counts where somebody has marked seams that open the surface: then it is cut there
//! and nowhere else. Only a sleeve is opened from one end to the other later on (`rings`).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};
use std::f64::consts::TAU;

use glam::DVec3;

use super::rings;
use crate::edit::{Sets, Topology};

/// A sharper bend is always a border: the cosine of 50 degrees. A wheel with eight sides is still
/// round, a box is not.
const SHARPEST: f64 = 0.642_787_61;
/// How far the faces of a first patch may look away from its middle: the cosine of 22 degrees.
const PATCH: f64 = 0.927_183_85;
/// How much curvature one piece may have. A sixth of a ball has 2.1; its scale differs by a fifth
/// between the middle and the border then.
const MOST_CURVATURE: f64 = 2.2;
/// Crumbs may go around sharper bends than others: the cosine of 80 degrees.
const SHARPEST_OF_CRUMBS: f64 = 0.173_648_18;
/// A piece with less than this part of the surface is a crumb: it goes to a neighbour, even if that
/// one is stretched a little by it.
const CRUMB: f64 = 0.005;
/// How often faces at a border may change sides.
const ROUNDS: usize = 8;
/// A point like the tip of a cone is never inside of a piece.
const TIP: f64 = 0.7;

/// How the surface is cut.
pub(super) struct Cut {
    /// The piece of each face. The numbers have gaps.
    pub island_of: Vec<u32>,
    /// For each edge whether the surface goes on across it in the picture. There may be a border
    /// within one piece, as along the wall of a cylinder.
    pub is_joined: Vec<bool>,
    /// For each face whether its piece stays as it is, even if it does not lie flat well.
    pub is_final: Vec<bool>,
}

struct Piece {
    /// How much curvature its patches have, whichever way each is bent.
    curvature: f64,
    area: f64,
    /// The length of its border.
    border: f64,
    /// Grows with every change; tells old proposals from new ones.
    version: u32,
}

/// To join two pieces. The best is the one with the largest part of a border.
struct Proposal {
    share: f64,
    pieces: [u32; 2],
    versions: [u32; 2],
}

impl PartialEq for Proposal {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Proposal {}
impl PartialOrd for Proposal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Proposal {
    fn cmp(&self, other: &Self) -> Ordering {
        // Among equals the first ones, so that the same mesh is always cut in the same way.
        let by_share = self.share.total_cmp(&other.share);
        by_share.then_with(|| other.pieces.cmp(&self.pieces))
    }
}

struct Cutter<'a> {
    topology: &'a Topology<'a>,
    /// The cosine of the angle at each edge; nothing where the surface must be cut.
    bends: Vec<Option<f64>>,
    lengths: Vec<f64>,
    areas: Vec<f64>,
    /// What is a crumb: an area.
    crumb: f64,
    /// Whether it is the turn of the crumbs.
    joins_crumbs: bool,
    /// What is missing for a full turn around each point.
    missing: Vec<f64>,
    is_joined: Vec<bool>,
    /// The first patch of each face.
    patch_of: Vec<u32>,
    /// The curvature inside of each patch taken together: the many small bumps of a rough surface
    /// even out, and only what is left matters.
    curvature: Vec<f64>,
    /// Which patches are in one piece by now. The lowest one gives it its number.
    joined: Sets,
    pieces: Vec<Option<Piece>>,
    /// The edges between two pieces where they may be joined, by both numbers, the lower first.
    between: BTreeMap<[u32; 2], Vec<u32>>,
    neighbours: Vec<Vec<u32>>,
}

pub(super) fn cut(topology: &Topology) -> Cut {
    match topology.mesh.seams().next() {
        Some(_) => at_seams(topology),
        None => by_shape(topology, |_| false),
    }
}

/// Whoever has marked seams sees exactly those. Only a body that they do not open, like a ball
/// beside the marked one, has no way to lie flat; it is cut by its shape as well.
fn at_seams(topology: &Topology) -> Cut {
    let edges = 0..topology.edge_count() as u32;
    let mut is_seam = vec![false; topology.edge_count()];
    for [a, b] in topology.mesh.seams() {
        if let Some(edge) = topology.edge_between(a, b) {
            is_seam[edge as usize] = true;
        }
    }
    let goes_on = |edge: u32| !is_seam[edge as usize] && topology.joined_sides(edge).is_some();
    let mut is_joined: Vec<bool> = edges.clone().map(goes_on).collect();
    let count = topology.mesh.face_count() as u32;
    let mut pieces = Sets::new(count as usize);
    for edge in edges.clone().filter(|&edge| is_joined[edge as usize]) {
        if let Some(sides) = topology.joined_sides(edge) {
            let [a, b] = sides.map(|side| topology.face(side));
            pieces.join(a, b);
        }
    }
    let is_open = open_pieces(topology, &is_joined, &mut pieces);
    let mut island_of: Vec<u32> = (0..count).map(|face| pieces.find(face)).collect();
    let is_final = island_of.iter().map(|&piece| is_open[piece as usize]);
    let is_final: Vec<bool> = is_final.collect();
    if is_final.contains(&false) {
        let other = by_shape(topology, |edge| is_seam[edge as usize]);
        for (face, piece) in island_of.iter_mut().enumerate() {
            if !is_final[face] {
                // None of these numbers is taken.
                *piece = count + other.island_of[face];
            }
        }
        for edge in edges {
            let mut faces = topology.sides(edge).iter().map(|&it| topology.face(it));
            if faces.any(|face| !is_final[face as usize]) {
                is_joined[edge as usize] = other.is_joined[edge as usize];
            }
        }
    }
    Cut {
        island_of,
        is_joined,
        is_final,
    }
}

/// For each piece whether it can lie flat at all. A single edge in the middle of a surface does not
/// open it: its two sides have the same ends, so they lie on each other wherever these are. And
/// something with a handle, like a mug, needs a cut through that as well.
fn open_pieces(topology: &Topology, is_joined: &[bool], pieces: &mut Sets) -> Vec<bool> {
    let edges = 0..topology.edge_count() as u32;
    // Corners that are at one place in the picture.
    let mut places = Sets::new(topology.mesh.corner_count());
    let mut border = vec![];
    for edge in edges.clone().filter(|&edge| is_joined[edge as usize]) {
        if let Some([a, b]) = topology.joined_sides(edge) {
            places.join(a, topology.next(b));
            places.join(topology.next(a), b);
        }
    }
    for edge in edges.filter(|&edge| !is_joined[edge as usize]) {
        for &side in topology.sides(edge) {
            let [from, to] = [side, topology.next(side)].map(|it| places.find(it));
            let way = if from < to { 1 } else { -1 };
            border.push(([from.min(to), from.max(to)], way, topology.face(side)));
        }
    }
    border.sort_unstable();
    let mut is_open = vec![false; topology.mesh.face_count()];
    for sides in border.chunk_by(|a, b| a.0 == b.0) {
        let ([from, to], _, face) = sides[0];
        // As often there as back is nowhere.
        if from != to && sides.iter().map(|side| side.1).sum::<i32>() != 0 {
            is_open[pieces.find(face) as usize] = true;
        }
    }
    let faces: Vec<u32> = (0..topology.mesh.face_count() as u32).collect();
    let corners = 0..topology.mesh.corner_count() as u32;
    let place_of: Vec<u32> = corners.clone().map(|corner| places.find(corner)).collect();
    let borders = rings::Piece {
        topology,
        faces: &faces,
        is_joined,
        place_of: |corner| place_of[corner as usize],
        place_count: place_of.len(),
    }
    .borders();
    // Euler: places - edges + faces + borders are two, and two less for every handle.
    let mut sums = vec![0_i32; faces.len()];
    for corner in corners {
        let face = topology.face(corner);
        let sum = &mut sums[pieces.find(face) as usize];
        *sum += i32::from(place_of[corner as usize] == corner);
        let edge = topology.edge(corner);
        let is_second = is_joined[edge as usize]
            && topology.sides(edge).first().is_some_and(|&it| it != corner);
        *sum -= i32::from(!is_second);
        *sum += i32::from(topology.corners(face).start == corner);
    }
    for border in &borders {
        if let Some(&side) = border.first() {
            sums[pieces.find(topology.face(side)) as usize] += 1;
        }
    }
    for (is_open, &sum) in is_open.iter_mut().zip(&sums) {
        *is_open &= sum >= 2;
    }
    is_open
}

/// `is_seam` says of an edge whether the surface must be cut there in any case.
fn by_shape(topology: &Topology, is_seam: impl Fn(u32) -> bool) -> Cut {
    let shape = Shape::of(topology);
    let edges = 0..topology.edge_count() as u32;
    let bend = |edge: u32| {
        let [a, b] = topology.joined_sides(edge).filter(|_| !is_seam(edge))?;
        let [a, b] = [a, b].map(|side| topology.face(side) as usize);
        // A face without any area looks nowhere, and is in nobody's way.
        let is_empty = shape.areas[a] <= 0.0 || shape.areas[b] <= 0.0;
        Some(if is_empty {
            1.0
        } else {
            shape.normals[a].dot(shape.normals[b])
        })
    };
    let bends: Vec<_> = edges.clone().map(bend).collect();
    let can_join = |edge: u32| bends[edge as usize].is_some_and(|bend| bend > SHARPEST);
    let place = |point: u32| DVec3::from(topology.mesh.points()[point as usize].map(f64::from));
    let lengths: Vec<_> = edges
        .map(|edge| {
            let [a, b] = topology.ends(edge).map(place);
            a.distance(b)
        })
        .collect();

    let patch_of = patches(topology, can_join, &shape);
    let is_joined = (0..topology.edge_count() as u32).map(|edge| {
        let sides = topology.joined_sides(edge);
        let is_inside = sides.is_some_and(|sides| {
            let [a, b] = sides.map(|side| patch_of[topology.face(side) as usize]);
            a == b
        });
        can_join(edge) && is_inside
    });
    let is_joined = is_joined.collect();
    let mut cutter = Cutter {
        topology,
        is_joined,
        joins_crumbs: false,
        curvature: vec![],
        crumb: CRUMB * shape.areas.iter().sum::<f64>(),
        areas: shape.areas,
        joined: Sets::new(patch_of.iter().max().map_or(0, |&last| last as usize + 1)),
        pieces: vec![],
        between: BTreeMap::new(),
        neighbours: vec![],
        missing: shape.missing,
        bends,
        lengths,
        patch_of,
    };
    cutter.begin();
    cutter.join_all();
    cutter.joins_crumbs = true;
    cutter.join_all();
    let Cutter {
        mut joined,
        patch_of,
        is_joined,
        bends,
        lengths,
        missing,
        ..
    } = cutter;
    let mut cut = Cut {
        island_of: patch_of.iter().map(|&patch| joined.find(patch)).collect(),
        is_joined,
        is_final: vec![false; topology.mesh.face_count()],
    };
    cut.straighten(topology, &bends, &lengths, &missing);
    cut
}

/// What is known of the faces and points from the start.
struct Shape {
    normals: Vec<DVec3>,
    areas: Vec<f64>,
    missing: Vec<f64>,
}

impl Shape {
    fn of(topology: &Topology) -> Self {
        let mesh = topology.mesh;
        let place = |point: u32| DVec3::from(mesh.points()[point as usize].map(f64::from));
        let mut normals = Vec::with_capacity(mesh.face_count());
        let mut areas = Vec::with_capacity(mesh.face_count());
        let mut missing = vec![TAU; mesh.point_count()];
        for face in mesh.faces() {
            let origin = place(face[0]);
            let around = |index: usize| place(face[index % face.len()]) - origin;
            let sum = (0..face.len()).map(|index| around(index).cross(around(index + 1)));
            let sum: DVec3 = sum.sum::<DVec3>() / 2.0;
            normals.push(sum.normalize_or_zero());
            areas.push(sum.length());
            for (index, &point) in face.iter().enumerate() {
                let here = around(index);
                let before = around(index + face.len() - 1) - here;
                let after = around(index + 1) - here;
                // Zero sides have no angle.
                if before.length_squared() > 0.0 && after.length_squared() > 0.0 {
                    let angle = before.cross(after).length().atan2(before.dot(after));
                    // Where the outline of a face bends inwards it is more than half a turn.
                    let bends_in = after.cross(before).dot(sum) < 0.0;
                    missing[point as usize] -= if bends_in { TAU - angle } else { angle };
                }
            }
        }
        Self {
            normals,
            areas,
            missing,
        }
    }
}

/// The first patches: faces that look nearly the same way, around one after the other.
fn patches(topology: &Topology, can_join: impl Fn(u32) -> bool, shape: &Shape) -> Vec<u32> {
    const NONE: u32 = u32::MAX;
    let mut patch_of = vec![NONE; topology.mesh.face_count()];
    let mut count = 0;
    let mut waiting = std::collections::VecDeque::new();
    for start in 0..patch_of.len() as u32 {
        if patch_of[start as usize] != NONE {
            continue;
        }
        patch_of[start as usize] = count;
        let mut sum = shape.normals[start as usize] * shape.areas[start as usize];
        waiting.push_back(start);
        while let Some(face) = waiting.pop_front() {
            for corner in topology.corners(face) {
                let edge = topology.edge(corner);
                if !can_join(edge) {
                    continue;
                }
                for &side in topology.sides(edge) {
                    let next = topology.face(side) as usize;
                    if patch_of[next] != NONE {
                        continue;
                    }
                    let (normal, area) = (shape.normals[next], shape.areas[next]);
                    let middle = sum.normalize_or_zero();
                    if area > 0.0 && middle != DVec3::ZERO && normal.dot(middle) < PATCH {
                        continue;
                    }
                    patch_of[next] = count;
                    sum += normal * area;
                    waiting.push_back(next as u32);
                }
            }
        }
        count += 1;
    }
    patch_of
}

impl Cutter<'_> {
    fn begin(&mut self) {
        let count = self.patch_of.iter().max().map_or(0, |&last| last + 1);
        let piece = || {
            Some(Piece {
                curvature: 0.0,
                area: 0.0,
                border: 0.0,
                version: 0,
            })
        };
        self.pieces = (0..count).map(|_| piece()).collect();
        self.neighbours = vec![vec![]; count as usize];
        self.curvature = vec![0.0; count as usize];
        for (&patch, &area) in self.patch_of.iter().zip(&self.areas) {
            if let Some(piece) = &mut self.pieces[patch as usize] {
                piece.area += area;
            }
        }
        for edge in 0..self.topology.edge_count() as u32 {
            if self.is_joined[edge as usize] {
                continue;
            }
            let sides = self.topology.sides(edge).iter();
            let mut around: Vec<_> = sides
                .map(|&side| self.patch_of[self.topology.face(side) as usize])
                .collect();
            for &piece in &around {
                if let Some(piece) = &mut self.pieces[piece as usize] {
                    piece.border += self.lengths[edge as usize];
                }
            }
            around.sort_unstable();
            if let [a, b] = around[..]
                && a != b
                && self.bends[edge as usize].is_some_and(|bend| bend > SHARPEST_OF_CRUMBS)
            {
                self.between.entry([a, b]).or_default().push(edge);
            }
        }
        for &[a, b] in self.between.keys() {
            self.neighbours[a as usize].push(b);
            self.neighbours[b as usize].push(a);
        }
        for point in 0..self.topology.mesh.point_count() as u32 {
            if self.is_inside(point)
                && let Some(&corner) = self.topology.corners_at(point).first()
            {
                let patch = self.patch_of[self.topology.face(corner) as usize];
                self.curvature[patch as usize] += self.missing[point as usize];
            }
        }
        for (piece, curvature) in self.pieces.iter_mut().flatten().zip(&self.curvature) {
            piece.curvature = curvature.abs();
        }
    }

    /// Whether the surface goes on all around a point.
    fn is_inside(&self, point: u32) -> bool {
        let edges = self.topology.edges_at(point);
        !edges.is_empty() && edges.iter().all(|&edge| self.is_joined[edge as usize])
    }

    fn join_all(&mut self) {
        let mut heap = BinaryHeap::new();
        let pairs: Vec<_> = self.between.keys().copied().collect();
        for pair in pairs {
            heap.extend(self.proposal(pair));
        }
        while let Some(proposal) = heap.pop() {
            let current = proposal.pieces.map(|it| self.version(it));
            if current != proposal.versions.map(Some) || !self.join(proposal.pieces) {
                continue;
            }
            let [joined, _] = proposal.pieces;
            for neighbour in self.neighbours[joined as usize].clone() {
                heap.extend(self.proposal([joined.min(neighbour), joined.max(neighbour)]));
            }
        }
    }

    fn version(&self, piece: u32) -> Option<u32> {
        let piece = self.pieces.get(piece as usize)?.as_ref()?;
        Some(piece.version)
    }

    fn proposal(&self, pieces: [u32; 2]) -> Option<Proposal> {
        let seam = self.seam(pieces);
        let length: f64 = seam.iter().map(|&edge| self.lengths[edge as usize]).sum();
        let borders = pieces.map(|it| self.pieces[it as usize].as_ref().map(|it| it.border));
        let [Some(a), Some(b)] = borders else {
            return None;
        };
        let [Some(first), Some(second)] = pieces.map(|it| self.version(it)) else {
            return None;
        };
        if self.joins_crumbs {
            let areas =
                pieces.map(|it| self.pieces[it as usize].as_ref().map_or(0.0, |it| it.area));
            if areas.iter().all(|&area| area > self.crumb) {
                return None;
            }
        }
        (length > 0.0).then(|| Proposal {
            share: length / a.min(b).max(f64::MIN_POSITIVE),
            pieces,
            versions: [first, second],
        })
    }

    /// The longest line along which the two touch. Along two of them at once they would become a
    /// ring, which cannot be laid flat.
    fn seam(&self, pieces: [u32; 2]) -> Vec<u32> {
        let least = if self.joins_crumbs {
            SHARPEST_OF_CRUMBS
        } else {
            SHARPEST
        };
        let is_open = |edge: &&u32| self.bends[**edge as usize].is_some_and(|bend| bend > least);
        let edges = self.between.get(&pieces).into_iter().flatten();
        let edges: Vec<u32> = edges.filter(is_open).copied().collect();
        let mut at_point: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for (index, &edge) in (0..).zip(&edges) {
            for point in self.topology.ends(edge) {
                // The line ends at the tip of a cone, else it would be closed there.
                if self.missing[point as usize].abs() < TIP {
                    at_point.entry(point).or_default().push(index);
                }
            }
        }
        let mut lines = Sets::new(edges.len());
        for indices in at_point.values() {
            for &index in indices {
                lines.join(indices[0], index);
            }
        }
        let mut lengths = vec![0.0; edges.len()];
        for (index, &edge) in (0..).zip(&edges) {
            lengths[lines.find(index) as usize] += self.lengths[edge as usize];
        }
        let longest = (0..edges.len()).max_by(|&a, &b| {
            // The first of equals.
            lengths[a].total_cmp(&lengths[b]).then(b.cmp(&a))
        });
        let is_on_it = |index: u32| Some(lines.find(index) as usize) == longest;
        let on_it: Vec<bool> = (0..edges.len() as u32).map(is_on_it).collect();
        let edges = edges.iter().zip(on_it).filter(|(_, is_on_it)| *is_on_it);
        edges.map(|(&edge, _)| edge).collect()
    }

    /// Joins the second one to the first. Answers whether that was possible.
    fn join(&mut self, pieces: [u32; 2]) -> bool {
        let [into, from] = pieces;
        let seam = self.seam(pieces);
        for &edge in &seam {
            self.is_joined[edge as usize] = true;
        }
        let mut points: Vec<_> = seam.iter().flat_map(|&it| self.topology.ends(it)).collect();
        points.sort_unstable();
        points.dedup();
        points.retain(|&point| self.is_inside(point));

        let [Some(first), Some(second)] = pieces.map(|it| self.pieces[it as usize].as_ref()) else {
            return false;
        };
        let mut curvature = first.curvature + second.curvature;
        let mut added = vec![];
        for &point in &points {
            if let Some(&corner) = self.topology.corners_at(point).first() {
                let patch = self.patch_of[self.topology.face(corner) as usize] as usize;
                let missing = self.missing[point as usize];
                curvature -= self.curvature[patch].abs();
                self.curvature[patch] += missing;
                curvature += self.curvature[patch].abs();
                added.push((patch, missing));
            }
        }
        let length: f64 = seam.iter().map(|&edge| self.lengths[edge as usize]).sum();
        let joined = Piece {
            curvature,
            area: first.area + second.area,
            border: first.border + second.border - 2.0 * length,
            version: first.version.max(second.version) + 1,
        };
        if !self.joins_crumbs && curvature > MOST_CURVATURE {
            for &edge in &seam {
                self.is_joined[edge as usize] = false;
            }
            for (patch, missing) in added {
                self.curvature[patch] -= missing;
            }
            return false;
        }
        self.pieces[into as usize] = Some(joined);
        self.pieces[from as usize] = None;
        self.between.remove(&pieces);
        let others = std::mem::take(&mut self.neighbours[from as usize]);
        self.neighbours[into as usize].retain(|&it| it != from);
        for other in others.into_iter().filter(|&it| it != into) {
            let edges = self.between.remove(&[from.min(other), from.max(other)]);
            let pair = [into.min(other), into.max(other)];
            self.between
                .entry(pair)
                .or_default()
                .extend(edges.unwrap_or_default());
            self.neighbours[other as usize].retain(|&it| it != from);
            for [a, b] in [[into, other], [other, into]] {
                if !self.neighbours[a as usize].contains(&b) {
                    self.neighbours[a as usize].push(b);
                }
            }
        }
        self.joined.join(into, from);
        true
    }
}

impl Cut {
    /// Takes the teeth off the borders: a face that has more of its outline in a neighbour than in
    /// its own piece goes over. Jagged borders cross each other when they are laid flat.
    fn straighten(
        &mut self,
        topology: &Topology,
        bends: &[Option<f64>],
        lengths: &[f64],
        missing: &[f64],
    ) {
        for _ in 0..ROUNDS {
            let mut has_changed = false;
            for face in 0..self.island_of.len() as u32 {
                has_changed |= self.move_over(topology, face, bends, lengths, missing);
            }
            if !has_changed {
                break;
            }
        }
    }

    fn move_over(
        &mut self,
        topology: &Topology,
        face: u32,
        bends: &[Option<f64>],
        lengths: &[f64],
        missing: &[f64],
    ) -> bool {
        let own = self.island_of[face as usize];
        let edges: Vec<u32> = topology.corners(face).map(|it| topology.edge(it)).collect();
        // For each side the piece on the other side, if one can go there.
        let across: Vec<Option<u32>> = edges
            .iter()
            .map(|&edge| {
                bends[edge as usize].filter(|&bend| bend > SHARPEST)?;
                let mut sides = topology.sides(edge).iter().map(|&side| topology.face(side));
                sides
                    .find(|&other| other != face)
                    .map(|other| self.island_of[other as usize])
            })
            .collect();
        let length = |is_meant: &dyn Fn(usize) -> bool| -> f64 {
            let sides = (0..edges.len()).filter(|&side| is_meant(side));
            sides.map(|side| lengths[edges[side] as usize]).sum()
        };
        let stays = length(&|side| self.is_joined[edges[side] as usize]);
        let mut others: Vec<u32> = across
            .iter()
            .flatten()
            .copied()
            .filter(|&it| it != own)
            .collect();
        others.sort_unstable();
        others.dedup();
        for other in others {
            let is_there = |side: usize| across[side] == Some(other);
            if length(&is_there) <= stays * 1.001 {
                continue;
            }
            // Along one line only, and not around a tip. Where it leaves, nothing may fall apart.
            let count = edges.len();
            let before = |side: usize| (side + count - 1) % count;
            let begins = |is_meant: &dyn Fn(usize) -> bool| {
                let sides = (0..count).filter(|&side| is_meant(side) && !is_meant(before(side)));
                sides.count()
            };
            let is_kept = |side: usize| self.is_joined[edges[side] as usize];
            if begins(&is_there) > 1 || begins(&is_kept) > 1 {
                continue;
            }
            let points = topology.points(face);
            let goes_around_tip = (0..count)
                .filter(|&side| is_there(side) && is_there(before(side)))
                .any(|side| missing[points[side] as usize].abs() >= TIP);
            if goes_around_tip {
                continue;
            }
            for (side, &edge) in edges.iter().enumerate() {
                self.is_joined[edge as usize] = is_there(side);
            }
            self.island_of[face as usize] = other;
            return true;
        }
        false
    }
}
