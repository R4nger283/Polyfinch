//! Pulling what is selected around an axis, step by step: a line becomes a vase, a face a ring or a
//! bend, and with a rise along the axis a spring or a spiral.

use std::f64::consts::TAU;

use glam::{DQuat, DVec3};

use super::draft::Draft;
use super::extrude::oriented;
use super::region::Regions;
use super::space::{area_normal, exact, shows_front};
use super::subdivide::MAX_FACES;
use super::topology::Sets;
use super::{Elements, Outcome, Work};
use crate::error::CoreError;
use crate::mesh::FaceLook;
use crate::shapes::ShapeError;

const MAX_STEPS: u32 = 1000;
const MAX_TURNS: u32 = 100;
/// With half a turn in one step a flat face would have no area any more.
const LARGEST_STEP: f64 = 0.45 * TAU;
/// What is this near to the axis lies on it, as a part of the object's size.
const PRECISION: f64 = 1e-5;
/// Directions that differ by less than this part come from rounding.
const UNCLEAR: f64 = 1e-5;
/// How exactly an angle has to be a full turn, or the most turns, as a part of it.
const FULL: f64 = 1e-6;
/// How many times what 32 bits can tell apart a step has to be: less leaves faces without an area.
const SMALLEST_STEP: f64 = 4.0;

/// Pulls the selected faces around the axis; if no whole face is selected edges, which become
/// faces, and if no edge is selected points, which become edges. Without a `pivot` the axis goes
/// through the origin of the object.
pub(crate) fn spin(
    work: &Work,
    angle: f32,
    steps: u32,
    axis: [f32; 3],
    pivot: Option<[f32; 3]>,
    rise: f32,
) -> Result<Outcome, CoreError> {
    // Both halves of a vase around the middle would lie in the same place.
    if work.mirror.is_some() {
        return Err(CoreError::NotWithMirror);
    }
    let turn = Turn::new(work, angle, steps, axis, pivot, rise)?;
    turn.check_steps()?;
    if work.marks.faces.contains(&true) {
        spin_faces(&turn)
    } else if work.marks.edges.contains(&true) {
        spin_edges(&turn)
    } else if work.marks.points.contains(&true) {
        spin_points(&turn)
    } else {
        Err(CoreError::NoElements)
    }
}

/// The way around the axis, in the world.
struct Turn<'a> {
    work: &'a Work<'a>,
    /// One metre long.
    axis: DVec3,
    pivot: DVec3,
    angle: f64,
    /// How far along the axis the end is.
    rise: f64,
    steps: u32,
    /// Whether it ends where it began.
    is_closed: bool,
    near: f64,
}

impl<'a> Turn<'a> {
    fn new(
        work: &'a Work<'a>,
        angle: f32,
        steps: u32,
        axis: [f32; 3],
        pivot: Option<[f32; 3]>,
        rise: f32,
    ) -> Result<Self, CoreError> {
        let axis = exact(axis).try_normalize();
        let axis = axis.ok_or(CoreError::NoDirection)?;
        let pivot = pivot.map_or_else(|| work.space.to_world([0.0; 3]), exact);
        let (mut angle, rise) = (f64::from(angle), f64::from(rise));
        if !(angle.is_finite() && rise.is_finite() && pivot.is_finite()) {
            return Err(CoreError::ObjectOutOfRange);
        }
        if angle == 0.0 {
            return Err(CoreError::NothingChanges);
        }
        let size = work.topology.mesh.bounds().unwrap_or_default().size();
        let size = work.space.shift_out(exact(size)).length();
        // A pivot far out has fewer digits left behind the point.
        let near = size * PRECISION + pivot.abs().max_element() * f64::from(f32::EPSILON);

        let turns = angle.abs() / TAU;
        let rise = Some(rise * turns).filter(|rise| rise.abs() > near);
        let most = if rise.is_some() { MAX_TURNS } else { 1 };
        if turns > f64::from(most) * (1.0 + FULL) {
            return Err(CoreError::TurnOutOfRange { max: MAX_TURNS });
        }
        let is_closed = rise.is_none() && turns > 1.0 - FULL;
        if is_closed {
            angle = TAU.copysign(angle);
        }
        let fewest = (angle.abs() / LARGEST_STEP).ceil() as u32;
        if !(fewest..=MAX_STEPS).contains(&steps) {
            let (segments, min, max) = (steps, fewest, MAX_STEPS);
            return Err(ShapeError::SegmentsOutOfRange { segments, min, max }.into());
        }
        Ok(Self {
            work,
            axis,
            pivot,
            angle,
            rise: rise.unwrap_or(0.0),
            steps,
            is_closed,
            near,
        })
    }

    /// From the axis straight to a place.
    fn arm(&self, place: DVec3) -> DVec3 {
        (place - self.pivot).reject_from_normalized(self.axis)
    }

    /// How far a place has moved after so many steps.
    fn way(&self, place: DVec3, step: u32) -> DVec3 {
        let share = f64::from(step) / f64::from(self.steps);
        let arm = self.arm(place);
        let turned = DQuat::from_axis_angle(self.axis, self.angle * share) * arm;
        turned - arm + self.axis * (self.rise * share)
    }

    fn is_on_axis(&self, point: u32) -> bool {
        self.arm(self.work.place(point)).length() <= self.near
    }

    fn stays(&self, point: u32) -> bool {
        self.rise == 0.0 && self.is_on_axis(point)
    }

    /// Something has to move, except if everything lies on the axis: that is another mistake.
    fn check_steps(&self) -> Result<(), CoreError> {
        let points = self.work.marks.point_list().into_iter();
        let ways = points.filter(|&point| !self.stays(point)).map(|point| {
            let way = self.way(self.work.place(point), 1);
            self.work.space.shift(way).abs().max_element()
        });
        let bounds = self.work.topology.mesh.bounds().unwrap_or_default();
        let ends = [bounds.min, bounds.max].map(|end| exact(end).abs().max_element());
        let smallest = SMALLEST_STEP * f64::from(f32::EPSILON) * ends[0].max(ends[1]);
        match ways.reduce(f64::max) {
            Some(longest) if longest < smallest => Err(CoreError::NothingChanges),
            _ => Ok(()),
        }
    }

    /// Whether these points lie on both sides of the axis, seen from the farthest one.
    fn is_on_both_sides(&self, points: impl Iterator<Item = u32> + Clone) -> bool {
        let mut arms = points.map(|point| self.arm(self.work.place(point)));
        let farthest = arms
            .clone()
            .max_by(|a, b| a.length().total_cmp(&b.length()));
        farthest.is_some_and(|far| arms.any(|arm| arm.dot(far) < -self.near * far.length()))
    }

    /// Whether the faces of an edge would fold over themselves: it only moves within its own
    /// circle, or it crosses the axis.
    fn folds(&self, a: u32, b: u32) -> bool {
        let [a, b] = [a, b].map(|point| self.work.place(point));
        let (from, to) = (self.arm(a), self.arm(b));
        let is_as_far = (from.length() - to.length()).abs() <= self.near;
        let is_as_high = (a - b).dot(self.axis).abs() <= self.near;
        let passes_by = from.cross(to).length() > self.near * from.distance(to);
        let crosses =
            !passes_by && from.length().min(to.length()) > self.near && from.dot(to) < 0.0;
        self.rise == 0.0 && (crosses || is_as_far && is_as_high)
    }

    fn check_size(&self, edges: usize) -> Result<(), CoreError> {
        match edges as u64 * u64::from(self.steps) > MAX_FACES {
            true => Err(CoreError::TooManyFaces),
            false => Ok(()),
        }
    }

    fn add_copy(&self, draft: &mut Draft, point: u32, step: u32) -> u32 {
        let way = self.way(self.work.place(point), step);
        draft.add_copy(point, self.work.space.moved(draft.point(point), way))
    }

    /// Which point stands for this one at the beginning and after every step.
    fn track(&self, draft: &mut Draft, point: u32) -> Vec<u32> {
        if self.stays(point) {
            return vec![point; self.steps as usize + 1];
        }
        let steps = (0..=self.steps).map(|step| match step {
            0 => point,
            last if self.is_closed && last == self.steps => point,
            _ => self.add_copy(draft, point, step),
        });
        steps.collect()
    }
}

/// The faces between two points that travel side by side: triangles where one of them stays on
/// the axis.
fn sweep(draft: &mut Draft, a: &[u32], b: &[u32], look: FaceLook, is_turned: bool) {
    for (a, b) in a.windows(2).zip(b.windows(2)) {
        let mut corners = [a[0], b[0], b[1], a[1]];
        if is_turned {
            corners.reverse();
        }
        draft.add_face(&corners, look);
    }
}

/// With everything selected that a full turn has added.
fn with_new_faces(turn: &Turn, draft: Draft, first: u32) -> Result<Outcome, CoreError> {
    let faces = (first..draft.face_count()).collect();
    let mesh = draft.finish()?.mesh;
    Ok(Outcome::with_faces(mesh, faces, turn.work.kind))
}

fn spin_faces(turn: &Turn) -> Result<Outcome, CoreError> {
    let (work, topology) = (turn.work, turn.work.topology);
    let mesh = topology.mesh;
    let regions = Regions::new(work, false);
    let region_at = |corner: u32| regions.fans[regions.fan(corner)].region as usize;
    let corners = regions
        .faces
        .iter()
        .flat_map(|&face| topology.corners(face));
    let rim: Vec<_> = corners.filter(|&corner| regions.is_rim(corner)).collect();
    let folds = |&corner: &u32| {
        turn.folds(
            topology.point(corner),
            topology.point(topology.next(corner)),
        )
    };
    if rim.is_empty() || rim.iter().any(folds) {
        return Err(CoreError::CannotSpin);
    }
    turn.check_size(rim.len())?;

    // Loose sheets become closed bodies; faces of a body take its surface along.
    let mut is_sheet = vec![true; regions.normals.len()];
    let mut is_at_rim = vec![false; regions.fans.len()];
    for &corner in &rim {
        is_sheet[region_at(corner)] &= topology.sides(topology.edge(corner)).len() == 1;
        is_at_rim[regions.fan(corner)] = true;
        is_at_rim[regions.fan(topology.next(corner))] = true;
    }
    // How much room the faces sweep over to their front.
    let mut forwards = vec![0.0; regions.normals.len()];
    let mut most = vec![0.0; regions.normals.len()];
    for &face in &regions.faces {
        let points = topology.points(face);
        let sum: DVec3 = points.iter().map(|&point| work.place(point)).sum();
        let speed = |arm| turn.axis.cross(arm) * turn.angle + turn.axis * turn.rise;
        let corners = points.iter().map(|&point| turn.arm(work.place(point)));
        let fastest = corners.map(|arm| speed(arm).length()).fold(0.0, f64::max);
        let speed = speed(turn.arm(sum / points.len() as f64));
        let (region, normal) = (
            region_at(topology.corners(face).start),
            regions.face_normal(face),
        );
        forwards[region] += speed.dot(normal);
        // Not of the middle, which may lie on the axis itself.
        most[region] += fastest * normal.length();
    }
    // Something flat that turns within its own plane.
    let mut rooms = forwards.iter().zip(&most);
    if turn.rise == 0.0 && rooms.any(|(room, most)| room.abs() <= most * UNCLEAR) {
        return Err(CoreError::CannotSpin);
    }
    // A full turn is a body of its own even if it begins at another one.
    let is_turned = |region: usize| forwards[region] < 0.0 && (turn.is_closed || is_sheet[region]);

    let mut draft = Draft::with_edges(topology);
    let mut tracks = Vec::with_capacity(regions.fans.len());
    for (fan, is_at_rim) in regions.fans.iter().zip(is_at_rim) {
        tracks.push(match is_at_rim {
            true => turn.track(&mut draft, fan.point),
            false if turn.is_closed || turn.stays(fan.point) => vec![fan.point],
            false => vec![turn.add_copy(&mut draft, fan.point, turn.steps)],
        });
    }
    let last = |corner: u32| {
        let track = tracks[regions.fan(corner)].last().copied();
        track.unwrap_or(topology.point(corner))
    };
    for face in 0..mesh.face_count() as u32 {
        let region = regions.faces.binary_search(&face);
        let region = region.ok().map(|_| region_at(topology.corners(face).start));
        match region {
            // Inside of the ring there is nothing.
            Some(region) if turn.is_closed && is_sheet[region] => {}
            Some(region) if !turn.is_closed => {
                let mut corners: Vec<_> = topology.corners(face).map(last).collect();
                if is_turned(region) {
                    corners.reverse();
                }
                draft.push(&corners, mesh.face_look(face as usize));
            }
            _ => draft.keep_face(face),
        }
    }
    let first = draft.face_count();
    for corner in rim {
        let next = topology.next(corner);
        // A side on the axis has no wall. With a rise it has one without an area: the body
        // would be open there otherwise.
        if [corner, next]
            .iter()
            .all(|&it| turn.stays(topology.point(it)))
        {
            continue;
        }
        let [a, b] = [corner, next].map(|corner| &tracks[regions.fan(corner)]);
        let look = mesh.face_look(topology.face(corner) as usize);
        sweep(&mut draft, a, b, look, is_turned(region_at(corner)));
    }
    if turn.is_closed {
        return with_new_faces(turn, draft, first);
    }
    for &face in &regions.faces {
        let region = region_at(topology.corners(face).start);
        if is_sheet[region] {
            let mut corners = topology.points(face).to_vec();
            if !is_turned(region) {
                corners.reverse();
            }
            draft.push(&corners, mesh.face_look(face as usize));
        }
    }
    // Faces keep their numbers, the new ones come after them.
    let mesh = draft.finish()?.mesh;
    Ok(Outcome::with_faces(mesh, regions.faces.clone(), work.kind))
}

fn spin_edges(turn: &Turn) -> Result<Outcome, CoreError> {
    let (work, topology) = (turn.work, turn.work.topology);
    let mesh = topology.mesh;
    let is_on_axis = |edge: u32| topology.ends(edge).iter().all(|&end| turn.is_on_axis(end));
    let mut edges = work.marks.edge_list();
    edges.retain(|&edge| !is_on_axis(edge));
    let folds = |&edge: &u32| {
        let [a, b] = topology.ends(edge);
        turn.folds(a, b)
    };
    if edges.is_empty() || edges.iter().any(folds) {
        return Err(CoreError::CannotSpin);
    }
    // Each side would sweep over what the other one makes.
    let ends = edges.iter().flat_map(|&edge| topology.ends(edge));
    if turn.is_closed && turn.is_on_both_sides(ends) {
        return Err(CoreError::AcrossAxis);
    }
    turn.check_size(edges.len())?;

    let mut draft = Draft::new(topology);
    for face in 0..mesh.face_count() as u32 {
        draft.keep_face(face);
    }
    for &[a, b] in mesh.loose_edges() {
        let edge = topology.edge_between(a, b);
        // In the middle of a round body the part of the outline on the axis is not needed.
        let is_inside = |edge| turn.is_closed && work.marks.has_edge(edge) && is_on_axis(edge);
        if !edge.is_some_and(is_inside) {
            draft.add_edge(a, b);
        }
    }
    let mut tracks = vec![vec![]; mesh.point_count()];
    let outlines = facing_out(turn, &edges);
    let first = draft.face_count();
    let mut line = Vec::with_capacity(edges.len());
    for (&edge, ends) in edges.iter().zip(outlines) {
        for end in ends {
            if tracks[end as usize].is_empty() {
                tracks[end as usize] = turn.track(&mut draft, end);
            }
        }
        let faces = topology.sides(edge).iter().map(|&side| topology.face(side));
        let look = FaceLook::between(faces.map(|face| mesh.face_look(face as usize)));
        let [a, b] = ends.map(|end| &tracks[end as usize]);
        sweep(&mut draft, a, b, look, false);
        if let (Some(&a), Some(&b)) = (a.last(), b.last()) {
            line.push([a, b]);
        }
    }
    match turn.is_closed {
        true => with_new_faces(turn, draft, first),
        false => Ok(Outcome::with_edges(draft.finish()?, &line, work.kind)),
    }
}

/// Edges that run on into each other, seen together.
#[derive(Clone, Copy, Default)]
struct Line {
    /// How much the new faces look away from the axis, and how much they would at most.
    out: f64,
    most: f64,
    /// How much they look along the axis.
    up: f64,
    /// Whether it goes on where a face ends, which then says what is outside.
    has_face: bool,
}

/// The ends of every edge, so that the new faces agree with the face next to them. Without one they
/// look away from the axis like the outside of a vase, or up if they lie flat.
fn facing_out(turn: &Turn, edges: &[u32]) -> Vec<[u32; 2]> {
    let (work, topology) = (turn.work, turn.work.topology);
    let mut outlines = oriented(work, edges);
    // The same pieces within which `oriented` makes the edges agree. Beyond a point that stays on
    // the axis another surface begins, which looks out on its own.
    let mut joined = Sets::new(topology.edge_count());
    let points = work.marks.point_list().into_iter();
    for point in points.filter(|&point| !turn.stays(point)) {
        let here = topology.edges_at(point).iter().copied();
        // An edge on the axis is selected perhaps, but makes no wall.
        let here: Vec<_> = here
            .filter(|edge| edges.binary_search(edge).is_ok())
            .collect();
        if let [a, b] = here[..] {
            joined.join(a, b);
        }
    }
    let mut lines = vec![Line::default(); topology.edge_count()];
    for (&edge, &ends) in edges.iter().zip(&outlines) {
        // Every step looks like the first one.
        let [a, b] = ends.map(|end| work.place(end));
        let corners = [a, b, b + turn.way(b, 1), a + turn.way(a, 1)];
        let normal = area_normal(&corners);
        let arm: DVec3 = corners.iter().map(|&corner| turn.arm(corner)).sum();
        let line = &mut lines[joined.find(edge) as usize];
        line.out += arm.dot(normal);
        line.most += arm.length() * normal.length();
        line.up += turn.axis.dot(normal);
        line.has_face |= topology.sides(edge).len() == 1;
    }
    for (&edge, ends) in edges.iter().zip(&mut outlines) {
        let line = lines[joined.find(edge) as usize];
        let looks_out = match line.out.abs() > line.most * UNCLEAR {
            true => line.out > 0.0,
            false => shows_front(turn.axis * line.up),
        };
        if !line.has_face && !looks_out {
            ends.reverse();
        }
    }
    outlines
}

fn spin_points(turn: &Turn) -> Result<Outcome, CoreError> {
    let (work, topology) = (turn.work, turn.work.topology);
    let mut points = work.marks.point_list();
    points.retain(|&point| !turn.stays(point));
    if points.is_empty() {
        return Err(CoreError::CannotSpin);
    }
    turn.check_size(points.len())?;
    let mut draft = Draft::with_edges(topology);
    for face in 0..topology.mesh.face_count() as u32 {
        draft.keep_face(face);
    }
    let mut new = vec![];
    for point in points {
        let track = turn.track(&mut draft, point);
        for step in track.windows(2) {
            draft.add_edge(step[0], step[1]);
        }
        match turn.is_closed {
            true => new.extend(track),
            false => new.extend(track.last()),
        }
    }
    let finished = draft.finish()?;
    let numbers = new.iter().filter_map(|&point| finished.point(point));
    Ok(Outcome {
        elements: Elements::Points(numbers.collect()).tidied(),
        mesh: finished.mesh,
    })
}

/// One full turn: what a spin is if nobody says how far.
pub(crate) fn full_turn() -> f32 {
    std::f32::consts::TAU
}

/// Round enough for most things.
pub(crate) fn usual_steps() -> u32 {
    32
}

pub(crate) fn upwards() -> [f32; 3] {
    [0.0, 0.0, 1.0]
}
