//! Cuts along a path that the user draws over the object. Between two places of the path the cut
//! follows the plane through both of them and the eye, from face to face over the surface.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Weak};

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use super::beam::Beam;
use super::divide::{Pieces, lines_across};
use super::draft::Draft;
use super::mirror::{Mirror, flipped};
use super::ring::{area, cut_out, touches, ways_out};
use super::sight::Sight;
use super::slice::{crosses, nearness};
use super::space::{Space, area_normal};
use super::topology::{Links, Topology};
use super::{ElementKind, Elements, Outcome, Work};
use crate::document::Document;
use crate::error::CoreError;
use crate::mesh::MeshData;
use crate::picking::Ray;

/// Places in one path.
const MAX_PATH: usize = 1000;

/// A place on the surface of the object that is being edited.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum KnifePlace {
    /// One of its points.
    Point { point: u32 },
    /// A place on an edge.
    Edge {
        /// Its two points.
        edge: [u32; 2],
        /// How far from the first point to the second one: 0 to 1.
        share: f64,
    },
    /// A place inside a face.
    Face {
        face: u32,
        /// In the world; it has to lie on that face.
        place: [f64; 3],
    },
}

/// The place that is meant by a line of sight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct KnifeHit {
    /// For the path.
    pub place: KnifePlace,
    /// The same in the world.
    pub at: [f64; 3],
}

/// Where the surface is touched. Within one stretch of the path every edge is crossed only once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Spot {
    Point(u32),
    Edge(u32),
    Inside(u32),
}

/// A spot, and where that is.
#[derive(Debug, Clone, Copy)]
struct Stop {
    spot: Spot,
    /// In the world.
    at: DVec3,
}

/// One step from stop to stop: through a face, or along an edge that is there already.
#[derive(Debug, Clone, Copy)]
struct Step {
    face: Option<u32>,
    to: Stop,
}

/// The eye, or the direction in which all lines of sight run.
#[derive(Clone, Copy)]
struct Look {
    eye: Option<DVec3>,
    direction: DVec3,
}

impl Look {
    fn at(self, place: DVec3) -> DVec3 {
        self.eye.map_or(self.direction, |eye| place - eye)
    }

    fn mirrored(self, space: Space) -> Self {
        let direction = space.shift_out(flipped(space.shift(self.direction)));
        let across = |eye| space.to_world_exact(flipped(space.to_local_exact(eye)));
        Self {
            eye: self.eye.map(across),
            direction,
        }
    }
}

struct Knife<'a> {
    topology: &'a Topology<'a>,
    space: Space,
    look: Look,
    near: f64,
}

pub(crate) fn knife(
    work: &Work,
    path: &[KnifePlace],
    eye: Option<[f64; 3]>,
    direction: [f64; 3],
) -> Result<Outcome, CoreError> {
    let topology = work.topology;
    let ways = ways(
        topology,
        work.space,
        work.mirror.as_ref(),
        path,
        eye,
        direction,
    )?;
    let mut cut = Cut {
        topology,
        space: work.space,
        near: nearness(topology.mesh, work.space),
        draft: Draft::with_edges(topology),
        points_on: HashMap::new(),
        lines: HashMap::new(),
        inside: vec![],
        rings: vec![],
        around_rings: HashMap::new(),
    };
    let mut selected = vec![];
    for way in &ways {
        cut.take(way, &mut selected);
    }
    if cut.lines.is_empty() && cut.rings.is_empty() {
        return Err(CoreError::KnifeCutsNothing);
    }
    cut.cut_rings(work.mirror.as_ref())?;
    let mesh = topology.mesh;
    for face in 0..mesh.face_count() as u32 {
        cut.face(face)?;
    }
    for lines in cut.lines.values() {
        selected.extend(
            lines
                .iter()
                .flat_map(|line| line.windows(2))
                .map(|it| [it[0], it[1]]),
        );
    }
    for (_, ring) in &cut.rings {
        let next = ring.iter().cycle().skip(1);
        selected.extend(ring.iter().zip(next).map(|(&a, &b)| [a, b]));
    }
    let finished = cut.draft.finish()?;
    let new = Topology::of(&finished.mesh);
    let number = |[a, b]: [u32; 2]| {
        let ends = [finished.point(a)?, finished.point(b)?];
        new.edge_between(ends[0], ends[1]).map(|_| ends)
    };
    let line = selected.into_iter().filter_map(number).collect();
    // Lines cannot be shown as selected faces.
    let kind = match work.kind {
        ElementKind::Faces => ElementKind::Edges,
        kind => kind,
    };
    Ok(Outcome::with_line(finished.mesh, line, kind))
}

/// The ways over the surface, each beginning with the stop where it starts: the path itself, and
/// its mirror image if everything it touches has one.
fn ways(
    topology: &Topology,
    space: Space,
    mirror: Option<&Mirror>,
    path: &[KnifePlace],
    eye: Option<[f64; 3]>,
    direction: [f64; 3],
) -> Result<Vec<Vec<Step>>, CoreError> {
    let look = Look {
        eye: eye.map(DVec3::from),
        direction: DVec3::from(direction),
    };
    let direction = look.direction.try_normalize();
    let is_somewhere = look.eye.is_none_or(DVec3::is_finite);
    if direction.is_none() || !is_somewhere {
        return Err(CoreError::NoDirection);
    }
    if path.len() > MAX_PATH {
        return Err(CoreError::KnifeUnclear);
    }
    let near = nearness(topology.mesh, space);
    let knife = |look: Look| Knife {
        topology,
        space,
        look,
        near,
    };
    let mut ways = vec![knife(look).way(path)?];
    if let Some(mirror) = mirror {
        let image = path.iter().map(|&place| image(mirror, space, place));
        if let Some(image) = image.collect::<Option<Vec<_>>>() {
            ways.push(knife(look.mirrored(space)).way(&image)?);
        }
    }
    Ok(ways)
}

fn image(mirror: &Mirror, space: Space, place: KnifePlace) -> Option<KnifePlace> {
    Some(match place {
        KnifePlace::Point { point } => KnifePlace::Point {
            point: mirror.image(point)?,
        },
        KnifePlace::Edge { edge, share } => KnifePlace::Edge {
            edge: mirror.image_of_edge(edge)?,
            share,
        },
        KnifePlace::Face { face, place } => {
            let there = flipped(space.to_local_exact(place.into()));
            let Elements::Faces(both) = mirror.both(&Elements::Faces(vec![face])) else {
                return None;
            };
            let points = mirror.topology().points(face).iter();
            let is_own = points.clone().all(|&point| {
                let image = mirror.image(point);
                image.is_some_and(|image| mirror.topology().points(face).contains(&image))
            });
            let other = both.into_iter().find(|&other| other != face);
            KnifePlace::Face {
                face: if is_own { face } else { other? },
                place: space.to_world_exact(there).into(),
            }
        }
    })
}

impl Knife<'_> {
    fn place(&self, point: u32) -> DVec3 {
        self.space
            .to_world(self.topology.mesh.points()[point as usize])
    }

    fn way(&self, path: &[KnifePlace]) -> Result<Vec<Step>, CoreError> {
        let stops = path.iter().map(|place| self.stop(place));
        let stops = stops.collect::<Result<Vec<_>, _>>()?;
        let Some(&first) = stops.first() else {
            return Ok(vec![]);
        };
        let mut way = vec![Step {
            face: None,
            to: first,
        }];
        for pair in stops.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            if from.at.distance(to.at) > self.near {
                way.extend(self.stretch(from, to)?);
            }
        }
        Ok(way)
    }

    /// Snaps to a point or an edge that is so near that a sliver would remain.
    fn stop(&self, place: &KnifePlace) -> Result<Stop, CoreError> {
        let topology = self.topology;
        let none = CoreError::NoSuchElement;
        let on_edge = |edge: u32, at: DVec3| {
            let ends = topology.ends(edge).map(|end| (end, self.place(end)));
            let near = ends
                .into_iter()
                .find(|(_, end)| end.distance(at) <= self.near);
            match near {
                Some((point, at)) => Stop {
                    spot: Spot::Point(point),
                    at,
                },
                None => Stop {
                    spot: Spot::Edge(edge),
                    at,
                },
            }
        };
        match *place {
            KnifePlace::Point { point } => {
                if point as usize >= topology.mesh.point_count() {
                    return Err(none);
                }
                Ok(Stop {
                    spot: Spot::Point(point),
                    at: self.place(point),
                })
            }
            KnifePlace::Edge {
                edge: [a, b],
                share,
            } => {
                let edge = topology.edge_between(a, b).ok_or(none.clone())?;
                if !(0.0..=1.0).contains(&share) {
                    return Err(none);
                }
                Ok(on_edge(edge, self.place(a).lerp(self.place(b), share)))
            }
            KnifePlace::Face { face, place } => {
                let at = DVec3::from(place);
                let corners = topology.mesh.face(face as usize).ok_or(none.clone())?;
                let places: Vec<_> = corners.iter().map(|&point| self.place(point)).collect();
                if !at.is_finite() || !is_on(&places, at) {
                    return Err(none);
                }
                for corner in topology.corners(face) {
                    let edge = topology.edge(corner);
                    let [a, b] = topology.ends(edge).map(|end| self.place(end));
                    let along = b - a;
                    let share = (at - a).dot(along) / along.length_squared();
                    let nearest = a.lerp(b, share.clamp(0.0, 1.0));
                    if nearest.distance(at) <= self.near {
                        return Ok(on_edge(edge, nearest));
                    }
                }
                Ok(Stop {
                    spot: Spot::Inside(face),
                    at,
                })
            }
        }
    }

    /// From one place of the path to the next one. Faces that show their front to the eye come
    /// first: at the outline of a body there are always also those behind it.
    fn stretch(&self, from: Stop, to: Stop) -> Result<Vec<Step>, CoreError> {
        if let (Spot::Edge(a), Spot::Edge(b)) = (from.spot, to.spot)
            && a == b
        {
            return Ok(vec![Step { face: None, to }]);
        }
        let normal = match self.look.eye {
            Some(eye) => (from.at - eye).cross(to.at - eye),
            None => self.look.direction.cross(to.at - from.at),
        };
        let normal = normal.try_normalize().ok_or(CoreError::KnifeUnclear)?;
        let mut plane = Plane {
            knife: self,
            normal,
            from,
            to,
            forced: HashMap::new(),
        };
        if let (Spot::Inside(_), true) = (from.spot, from.spot == to.spot) {
            // Straight on in the same face. The search would think that it is there already.
            let mut steps = plane.steps(from, false).into_iter();
            let step = steps.find(|step| step.to.spot == to.spot);
            return Ok(vec![step.ok_or(CoreError::KnifeUnclear)?]);
        }
        plane.force(from);
        plane.force(to);
        for only_fronts in [true, false] {
            if let Some(steps) = plane.follow(only_fronts)? {
                return Ok(steps);
            }
        }
        Err(CoreError::KnifeUnclear)
    }

    fn shows_front(&self, face: u32) -> bool {
        let corners = self.topology.points(face).iter();
        let places: Vec<_> = corners.map(|&point| self.place(point)).collect();
        let first = places.first().copied().unwrap_or_default();
        area_normal(&places).dot(self.look.at(first)) < 0.0
    }
}

/// The plane between two places of the path.
struct Plane<'a> {
    knife: &'a Knife<'a>,
    normal: DVec3,
    from: Stop,
    to: Stop,
    /// Sides of points that follow from where the two places are, whatever the numbers say.
    forced: HashMap<u32, i8>,
}

impl Plane<'_> {
    fn force(&mut self, stop: Stop) {
        match stop.spot {
            Spot::Point(point) => {
                self.forced.insert(point, 0);
            }
            Spot::Edge(edge) => {
                // The edge is crossed at the place and not in one of its ends.
                let [a, b] = self.knife.topology.ends(edge);
                match [self.side(a), self.side(b)] {
                    [0, side] if side != 0 => _ = self.forced.insert(a, -side),
                    [side, 0] if side != 0 => _ = self.forced.insert(b, -side),
                    _ => {}
                }
            }
            Spot::Inside(_) => {}
        }
    }

    fn height(&self, point: u32) -> f64 {
        (self.knife.place(point) - self.from.at).dot(self.normal)
    }

    fn side(&self, point: u32) -> i8 {
        if let Some(&side) = self.forced.get(&point) {
            return side;
        }
        let height = self.height(point);
        i8::from(height > self.knife.near) - i8::from(height < -self.knife.near)
    }

    fn is_in(&self, edge: u32) -> bool {
        self.knife
            .topology
            .ends(edge)
            .iter()
            .all(|&end| self.side(end) == 0)
    }

    /// Whether it goes on in the direction of the path, as the user sees it.
    fn is_ahead(&self, from: DVec3, to: DVec3) -> bool {
        let turn = match self.knife.look.eye {
            Some(eye) => {
                let (from, to) = (from - eye, to - eye);
                from.cross(to) / (from.length() * to.length()).max(f64::MIN_POSITIVE)
            }
            None => {
                let way = to - from;
                self.knife.look.direction.normalize_or_zero().cross(way)
                    / way.length().max(f64::MIN_POSITIVE)
            }
        };
        turn.dot(self.normal) > 1e-9
    }

    /// `None` if this way does not lead there.
    fn follow(&self, only_fronts: bool) -> Result<Option<Vec<Step>>, CoreError> {
        let (start, goal) = (self.from.spot, self.to.spot);
        let mut steps: HashMap<Spot, Vec<Step>> = HashMap::new();
        let mut before: HashMap<Spot, Vec<Spot>> = HashMap::new();
        let mut open = VecDeque::from([self.from]);
        while let Some(here) = open.pop_front() {
            if here.spot == goal || steps.contains_key(&here.spot) {
                continue;
            }
            let on = self.steps(here, only_fronts);
            for step in &on {
                before.entry(step.to.spot).or_default().push(here.spot);
                open.push_back(step.to);
            }
            steps.insert(here.spot, on);
        }
        // Back from the goal: what leads there at all.
        let mut leads = HashSet::from([goal]);
        let mut open = vec![goal];
        while let Some(spot) = open.pop() {
            for &earlier in before.get(&spot).into_iter().flatten() {
                if leads.insert(earlier) {
                    open.push(earlier);
                }
            }
        }
        if !leads.contains(&start) {
            return Ok(None);
        }
        let mut way: Vec<Step> = vec![];
        let mut here = start;
        while here != goal {
            let on = steps.get(&here).into_iter().flatten();
            let mut on = on.filter(|step| leads.contains(&step.to.spot));
            let step = *on.next().ok_or(CoreError::KnifeUnclear)?;
            if on.any(|other| other.face != step.face || other.to.spot != step.to.spot) {
                return Err(CoreError::KnifeUnclear);
            }
            // Every step goes ahead, so nothing comes twice; but numbers may lie.
            if way.len() > steps.len() {
                return Err(CoreError::KnifeUnclear);
            }
            way.push(step);
            here = step.to.spot;
        }
        Ok(Some(way))
    }

    fn steps(&self, here: Stop, only_fronts: bool) -> Vec<Step> {
        let topology = self.knife.topology;
        let is_meant = |face: u32| !only_fronts || self.knife.shows_front(face);
        let edge_is_meant = |edge: u32| {
            let mut faces = topology.sides(edge).iter().map(|&side| topology.face(side));
            faces.any(is_meant)
        };
        let point = |point: u32| Stop {
            spot: Spot::Point(point),
            at: self.knife.place(point),
        };
        let mut steps = vec![];
        let mut faces = vec![];
        match here.spot {
            Spot::Inside(face) => faces.push(face),
            Spot::Edge(edge) => {
                if self.is_in(edge) {
                    let ends = topology.ends(edge).map(point);
                    steps.extend(ends.map(|to| Step { face: None, to }));
                }
                faces.extend(topology.sides(edge).iter().map(|&side| topology.face(side)));
            }
            Spot::Point(own) => {
                let edges = topology.edges_at(own).iter().copied();
                for edge in edges.filter(|&edge| self.is_in(edge) && edge_is_meant(edge)) {
                    let [a, b] = topology.ends(edge);
                    let to = match self.to.spot == Spot::Edge(edge) {
                        true => self.to,
                        false => point(if a == own { b } else { a }),
                    };
                    steps.push(Step { face: None, to });
                }
                let corners = topology.corners_at(own).iter();
                faces.extend(corners.map(|&corner| topology.face(corner)));
            }
        }
        for face in faces.into_iter().filter(|&face| is_meant(face)) {
            let through = self.through(face, here);
            steps.extend(through.into_iter().map(|to| Step {
                face: Some(face),
                to,
            }));
        }
        steps.retain(|step| {
            let to = step.to;
            self.is_ahead(here.at, to.at)
                && (to.spot == self.to.spot || self.is_ahead(to.at, self.to.at))
        });
        steps
    }

    /// Where the plane leaves the face again; both ways if one starts inside it.
    fn through(&self, face: u32, here: Stop) -> Vec<Stop> {
        let topology = self.knife.topology;
        let mut outline = vec![];
        for corner in topology.corners(face) {
            let own = topology.point(corner);
            let next = topology.point(topology.next(corner));
            let sides = [self.side(own), self.side(next)];
            let at = self.knife.place(own);
            let spot = Spot::Point(own);
            outline.push((sides[0], Stop { spot, at }));
            if sides[0] * sides[1] == -1 {
                let spot = Spot::Edge(topology.edge(corner));
                let given = [self.from, self.to].into_iter().find(|it| it.spot == spot);
                let stop = given.unwrap_or_else(|| {
                    // The same from both sides of the edge.
                    let [a, b] = topology.ends(topology.edge(corner));
                    let [low, high] = [a, b].map(|end| self.height(end));
                    let share = (low / (low - high)).clamp(0.0, 1.0);
                    let at = self.knife.place(a).lerp(self.knife.place(b), share);
                    Stop { spot, at }
                });
                outline.push((0, stop));
            }
        }
        let lines = lines_across(outline.len(), |at| outline[at].0, |at| outline[at].1.at);
        let is_between = |[a, b]: [Stop; 2], at: DVec3| {
            let along = b.at - a.at;
            (0.0..=along.length_squared()).contains(&(at - a.at).dot(along))
        };
        let target = Some(self.to).filter(|to| to.spot == Spot::Inside(face));
        let mut found = vec![];
        for line in lines {
            let line = line.map(|at| outline[at].1);
            let ends: Vec<Stop> = match here.spot {
                Spot::Inside(_) if is_between(line, here.at) => line.to_vec(),
                Spot::Inside(_) => continue,
                spot if line[0].spot == spot => vec![line[1]],
                spot if line[1].spot == spot => vec![line[0]],
                _ => continue,
            };
            match target {
                Some(target) if is_between(line, target.at) => {
                    found.push(target);
                }
                _ => found.extend(ends),
            }
        }
        found
    }
}

/// Whether a place lies on a face, also on one that is slightly bent.
fn is_on(corners: &[DVec3], at: DVec3) -> bool {
    let normal = area_normal(corners);
    let Some(up) = normal.try_normalize() else {
        return false;
    };
    let size = normal.length().sqrt();
    let middle = corners.iter().sum::<DVec3>() / corners.len() as f64;
    let bend = corners.iter().map(|&it| (it - middle).dot(up).abs());
    let bend = bend.fold(0.0, f64::max);
    if (at - middle).dot(up).abs() > bend + size * 1e-3 {
        return false;
    }
    let (right, ahead) = up.any_orthonormal_pair();
    let flat = |place: DVec3| DVec2::new((place - at).dot(right), (place - at).dot(ahead));
    let next = corners.iter().cycle().skip(1);
    let crossed = corners.iter().zip(next).filter(|&(&a, &b)| {
        let (a, b) = (flat(a), flat(b));
        (a.y > 0.0) != (b.y > 0.0) && (a.perp_dot(b) > 0.0) == (b.y > a.y)
    });
    let length = |(&a, &b): (&DVec3, &DVec3)| {
        let share = (at - a).dot(b - a) / (b - a).length_squared();
        a.lerp(b, share.clamp(0.0, 1.0)).distance(at)
    };
    let next = corners.iter().cycle().skip(1);
    let edge = corners
        .iter()
        .zip(next)
        .map(length)
        .fold(f64::INFINITY, f64::min);
    crossed.count() % 2 == 1 || edge <= size * 1e-6
}

struct Cut<'a> {
    topology: &'a Topology<'a>,
    space: Space,
    near: f64,
    draft: Draft<'a>,
    /// With how far each is from the lower end, in that order.
    points_on: HashMap<u32, Vec<(f64, u32)>>,
    /// For each face the lines that run across it from side to side.
    lines: HashMap<u32, Vec<Vec<u32>>>,
    /// The new points inside faces.
    inside: Vec<(u32, DVec3, u32)>,
    /// A closed path that never leaves its face, and its mirror image in another one.
    rings: Vec<(u32, Vec<u32>)>,
    /// What becomes of those faces.
    around_rings: HashMap<u32, [Vec<u32>; 3]>,
}

impl Cut<'_> {
    /// Takes over the parts of a way that lead from the outline of a face to its outline again.
    /// Loose ends are left out.
    fn take(&mut self, way: &[Step], selected: &mut Vec<[u32; 2]>) {
        if let Some(ring) = self.ring(way) {
            self.rings.push(ring);
            return;
        }
        let is_inside = |step: &Step| matches!(step.to.spot, Spot::Inside(_));
        let mut stops = way.to_vec();
        // A closed path that begins inside a face goes on there at its end.
        if let (Some(first), Some(last)) = (way.first(), way.last())
            && is_inside(first)
            && way.len() > 2
            && first.to.spot == last.to.spot
            && first.to.at.distance(last.to.at) <= self.near
            && let Some(start) = way.iter().position(|step| !is_inside(step))
        {
            stops = [&way[start..], &way[1..=start]].concat();
        }
        let mut line: Option<Vec<Stop>> = None;
        for (number, step) in stops.iter().enumerate() {
            if number > 0
                && step.face.is_none()
                && let (Spot::Point(a), Spot::Point(b)) = (stops[number - 1].to.spot, step.to.spot)
            {
                selected.push([a, b]);
            }
            if let (Some(line), Some(_)) = (&mut line, step.face) {
                line.push(step.to);
            }
            if is_inside(step) {
                continue;
            }
            let before = line.replace(vec![step.to]);
            if let (Some(before), Some(face), true) = (before, step.face, number > 0) {
                let points: Vec<_> = before.into_iter().map(|stop| self.point(stop)).collect();
                let lines = self.lines.entry(face).or_default();
                let is_known = lines
                    .iter()
                    .any(|line| *line == points || line.iter().rev().eq(points.iter()));
                if !is_known {
                    lines.push(points);
                }
            }
        }
    }

    fn ring(&mut self, way: &[Step]) -> Option<(u32, Vec<u32>)> {
        let (first, rest) = way.split_first()?;
        let (Spot::Inside(face), Some(last)) = (first.to.spot, rest.last()) else {
            return None;
        };
        let is_ring = rest.len() > 2
            && rest.iter().all(|step| step.to.spot == first.to.spot)
            && last.to.at.distance(first.to.at) <= self.near;
        is_ring.then(|| (face, rest.iter().map(|step| self.point(step.to)).collect()))
    }

    /// Plans how the faces with a ring in them come apart. With mirror editing the other side
    /// gets the image of it.
    fn cut_rings(&mut self, mirror: Option<&Mirror>) -> Result<(), CoreError> {
        let Some((face, ring)) = self.rings.first() else {
            return Ok(());
        };
        let outline = self.topology.points(*face);
        let is_turned = |ring: &[u32], outline: &[u32]| {
            area(&self.flat(ring, outline)) * area(&self.flat(outline, outline)) < 0.0
        };
        let ways = ways_out(
            &self.flat(outline, outline),
            &self.flat(ring, outline),
            self.near,
        );
        let ways = ways.ok_or(CoreError::KnifeCrosses)?;
        let pieces = cut_out(outline, ring, ways, is_turned(ring, outline));
        let mut around = HashMap::from([(*face, pieces)]);
        if let (Some((other, image)), Some(mirror)) = (self.rings.get(1), mirror) {
            // Two rings in one face, or one that lies across the mirror.
            if other == face {
                return Err(CoreError::KnifeRingOnMirror);
            }
            let there = self.topology.points(*other);
            let position = |from: usize| {
                let point = mirror.image(outline[from])?;
                there.iter().position(|&it| it == point)
            };
            let from = [position(ways[0][0]), position(ways[1][0])];
            let [Some(first), Some(second)] = from else {
                return Err(CoreError::KnifeRingOnMirror);
            };
            let ways = [[first, ways[0][1]], [second, ways[1][1]]];
            let pieces = cut_out(there, image, ways, is_turned(image, there));
            around.insert(*other, pieces);
        }
        self.around_rings = around;
        Ok(())
    }

    /// In the world.
    fn place(&self, point: u32) -> DVec3 {
        self.space.to_world(self.draft.point(point))
    }

    /// Where points are as seen from the front of a face.
    fn flat(&self, points: &[u32], outline: &[u32]) -> Vec<DVec2> {
        let corners: Vec<_> = outline.iter().map(|&it| self.place(it)).collect();
        let up = area_normal(&corners).normalize_or_zero();
        let (right, ahead) = up.any_orthonormal_pair();
        let places = points.iter().map(|&it| self.place(it));
        places
            .map(|place| DVec2::new(place.dot(right), place.dot(ahead)))
            .collect()
    }

    /// The number of a point there; a new one if there is none.
    fn point(&mut self, stop: Stop) -> u32 {
        let local = self.space.to_local(stop.at);
        match stop.spot {
            Spot::Point(point) => point,
            Spot::Edge(edge) => {
                let ends = self.topology.ends(edge);
                let [low, _] = ends;
                let away = stop.at.distance(self.space.to_world(self.draft.point(low)));
                let on = self.points_on.entry(edge).or_default();
                let known = on
                    .iter()
                    .find(|(there, _)| (there - away).abs() <= self.near);
                if let Some(&(_, point)) = known {
                    return point;
                }
                let point = self.draft.add_point_on(ends, local);
                on.push((away, point));
                on.sort_by(|a, b| a.0.total_cmp(&b.0));
                point
            }
            Spot::Inside(face) => {
                let known = self
                    .inside
                    .iter()
                    .find(|(other, at, _)| *other == face && at.distance(stop.at) <= self.near);
                if let Some(&(_, _, point)) = known {
                    return point;
                }
                let point = self.draft.add_point(local);
                self.inside.push((face, stop.at, point));
                point
            }
        }
    }

    fn face(&mut self, face: u32) -> Result<(), CoreError> {
        let topology = self.topology;
        if let Some(pieces) = self.around_rings.get(&face) {
            for piece in pieces {
                self.draft
                    .push(piece, topology.mesh.is_smooth(face as usize));
            }
            return Ok(());
        }
        let mut outline = vec![];
        for corner in topology.corners(face) {
            let (own, edge) = (topology.point(corner), topology.edge(corner));
            outline.push(own);
            let on = self.points_on.get(&edge).into_iter().flatten();
            let on: Vec<_> = on.map(|&(_, point)| point).collect();
            match topology.ends(edge)[0] == own {
                true => outline.extend(on),
                false => outline.extend(on.into_iter().rev()),
            }
        }
        let smooth = topology.mesh.is_smooth(face as usize);
        let Some(lines) = self.lines.get(&face) else {
            self.draft.push(&outline, smooth);
            return Ok(());
        };
        // Around the piece that it cuts out the face would touch itself.
        if lines.iter().any(|line| line.first() == line.last()) {
            return Err(CoreError::KnifeReturns);
        }
        let flat: Vec<_> = lines.iter().map(|line| self.flat(line, &outline)).collect();
        let pieces: Vec<_> = flat
            .iter()
            .flat_map(|line| line.windows(2).map(|it| [it[0], it[1]]))
            .collect();
        let inside = |line: &[u32]| line[1..line.len() - 1].to_vec();
        let mut bends: Vec<_> = lines.iter().flat_map(|line| inside(line)).collect();
        let count = bends.len();
        bends.sort_unstable();
        bends.dedup();
        let bends = self.flat(&bends, &outline);
        let is_met = |&piece: &[DVec2; 2]| bends.iter().any(|&it| touches(piece, it, self.near));
        let crossed = pieces.iter().enumerate();
        let mut crossed =
            crossed.flat_map(|(at, one)| pieces[at + 1..].iter().map(move |it| (one, it)));
        if bends.len() < count
            || crossed.any(|(one, other)| crosses(*one, *other))
            || pieces.iter().any(is_met)
        {
            return Err(CoreError::KnifeCrosses);
        }
        let mut pieces = Pieces::of(outline);
        for line in lines {
            if !pieces.split(line) {
                return Err(CoreError::KnifeCrosses);
            }
        }
        for piece in pieces.into_list() {
            self.draft.push(&piece, smooth);
        }
        Ok(())
    }
}

/// Who is next to whom in the mesh that the knife was last over. Looking that up takes most of
/// the time of a line, and it stays the same from one movement of the pointer to the next.
#[derive(Debug, Default)]
pub struct KnifeMemory(Option<(Weak<MeshData>, Arc<Links>)>);

impl KnifeMemory {
    fn topology<'a>(&mut self, mesh: &'a Arc<MeshData>) -> Topology<'a> {
        if let Some((known, links)) = &self.0
            && Weak::ptr_eq(known, &Arc::downgrade(mesh))
        {
            return Topology::with(mesh, links.clone());
        }
        let topology = Topology::of(mesh);
        self.0 = Some((Arc::downgrade(mesh), topology.links()));
        topology
    }
}

impl Document {
    /// Which place of the edited object is meant by a line of sight: a point within reach, the
    /// middle of an edge, a place on an edge, or one inside a face. The arguments are those of
    /// `element_query`.
    pub fn knife_query(
        &self,
        ray: Ray,
        reach: f64,
        sight: Sight,
    ) -> Result<Option<KnifeHit>, CoreError> {
        let object = self.object(self.editing()?.object)?;
        let (mesh, space) = (self.mesh(object.mesh)?, Space::of(object.transform));
        let place = |point: u32| space.to_world(mesh.points()[point as usize]);
        let Some(beam) = Beam::new(mesh, space, ray, reach, sight) else {
            return Ok(None);
        };
        if let Some((point, at)) = beam.point() {
            return Ok(Some(KnifeHit {
                place: KnifePlace::Point { point },
                at: at.into(),
            }));
        }
        if let Some((edge, at)) = beam.edge() {
            let [a, b] = edge.map(place);
            let origin = DVec3::from(ray.origin);
            let direction = DVec3::from(ray.direction).normalize_or_zero();
            let middle = a.midpoint(b);
            let aside = (middle - origin).reject_from_normalized(direction).length();
            let allowed = match sight.eye {
                Some(_) => reach * (middle - origin).dot(direction),
                None => reach,
            };
            let along = b - a;
            let share = (at - a).dot(along) / along.length_squared();
            let share = match aside <= allowed || !share.is_finite() {
                true => 0.5,
                false => share.clamp(0.0, 1.0),
            };
            return Ok(Some(KnifeHit {
                place: KnifePlace::Edge { edge, share },
                at: a.lerp(b, share).into(),
            }));
        }
        Ok(beam.face().map(|(face, at)| KnifeHit {
            place: KnifePlace::Face {
                face,
                place: at.into(),
            },
            at: at.into(),
        }))
    }

    /// The line that the knife would take along a path: two places in the world for each piece of
    /// it, also loose ends. With mirror editing the line on the other side as well. The errors
    /// are those of the command.
    pub fn knife_line(
        &self,
        path: &[KnifePlace],
        sight: Sight,
        memory: &mut KnifeMemory,
    ) -> Result<Vec<[f64; 3]>, CoreError> {
        let edit = self.editing()?;
        let object = self.object(edit.object)?;
        let (mesh, space) = (self.mesh(object.mesh)?, Space::of(object.transform));
        let topology = memory.topology(mesh);
        let mirror = edit.mirror.then(|| Mirror::of(&topology));
        let ways = ways(
            &topology,
            space,
            mirror.as_ref(),
            path,
            sight.eye,
            sight.direction,
        )?;
        let pieces = ways.iter().flat_map(|way| way.windows(2));
        Ok(pieces
            .flat_map(|pair| [pair[0].to.at.into(), pair[1].to.at.into()])
            .collect())
    }
}
