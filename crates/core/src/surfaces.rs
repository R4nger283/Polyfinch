//! Putting things on surfaces: what there is to put them on, and how they have to be turned for it.

use std::collections::{BTreeSet, HashMap};
use std::f64::consts::{FRAC_PI_2, PI};

use glam::{DMat3, DQuat, DVec3};
use serde::{Deserialize, Serialize};

use crate::document::{Document, ObjectId};
use crate::error::CoreError;
use crate::mesh::MeshData;
use crate::picking::{Line, LocalSpace, Ray, area_vector, first_face};
use crate::transform::Transform;

/// A surface that is steeper than this is a wall: the upward part of its direction is smaller. No
/// common slope is near it; those of 45 and of 60 degrees are on different sides of it.
const WALL: f64 = 0.55;
/// What is less than this out of the direction of a surface runs along it.
const ALONG: f64 = 1e-3;
/// Lines of sight that go down less than this for every metre see the ground from its side. It is
/// as good as the horizon there, and what is put on it would be gone.
const SHALLOWEST: f64 = 0.1;
/// Points that are not farther above the lowest one than this part of the height touch the
/// surface as well: hardly anything that was formed by hand is flat below.
const FOOT: f64 = 0.01;
/// How far something may be from what it touches, as a part of its size.
const TOUCH: f64 = 1e-3;
/// Points that are not farther from the plane of a face than this part of the size lie in it.
const LEVEL: f64 = 1e-4;
/// A flat area of more faces has no middle that would be worth the time.
const MOST_FACES: usize = 5_000;

/// A side of an object along its own axes. Of a group, or of several objects, those of the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Side {
    /// Towards -Z: on this one every ready-made shape stands.
    Bottom,
    /// Towards +Z.
    Top,
    /// Towards -Y.
    Front,
    /// Towards +Y.
    Back,
    /// Towards -X.
    Left,
    /// Towards +X.
    Right,
}

impl Side {
    const ALL: [Self; 6] = [
        Self::Bottom,
        Self::Top,
        Self::Front,
        Self::Back,
        Self::Left,
        Self::Right,
    ];

    fn direction(self) -> DVec3 {
        match self {
            Self::Bottom => DVec3::NEG_Z,
            Self::Top => DVec3::Z,
            Self::Front => DVec3::NEG_Y,
            Self::Back => DVec3::Y,
            Self::Left => DVec3::NEG_X,
            Self::Right => DVec3::X,
        }
    }
}

/// How something stands on a surface, such as the side of another object.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Footing {
    /// Away from the surface: `[0, 0, 1]` for anything level, `[0, -1, 0]` for the front of a box.
    /// The length does not matter but must not be 0.
    pub facing: [f32; 3],
    /// A direction along the surface, such as that of an edge. What stands there is turned as
    /// little as possible until it is parallel or at right angles to it. Left out, it only leans:
    /// on a slope it keeps its heading, and on a wall what was at the back is at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub along: Option<[f32; 3]>,
    /// Turns it on the surface after that, in radians, counter-clockwise for whoever looks at the
    /// surface. Not at all if it is left out.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
    pub turn: f32,
}

// serde hands over a reference.
#[allow(clippy::trivially_copy_pass_by_ref)]
pub(crate) fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

impl Footing {
    /// Where a new shape stands that has the middle of its base at this place.
    pub(crate) fn at(&self, position: [f32; 3]) -> Result<Transform, CoreError> {
        let turn = Lying::new(self)?.turn_for(DQuat::IDENTITY, Side::Bottom);
        Transform {
            rotation: turn.as_quat().to_array(),
            ..Transform::at(position)
        }
        .checked()
    }
}

/// The same with directions of one metre, of which `along` really lies on the surface.
#[derive(Clone, Copy)]
struct Lying {
    facing: DVec3,
    along: Option<DVec3>,
    turn: f64,
}

impl Lying {
    fn new(footing: &Footing) -> Result<Self, CoreError> {
        let facing = direction(footing.facing)?;
        let along = footing.along.map(direction).transpose()?;
        if !footing.turn.is_finite() {
            return Err(CoreError::ObjectOutOfRange);
        }
        Ok(Self {
            facing,
            // Straight away from the surface it says nothing about how to stand on it.
            along: along.and_then(|along| flat(along, facing)),
            turn: f64::from(footing.turn),
        })
    }

    /// The turn after which this side of something looks into the surface; `own` are its axes.
    fn turn_for(self, own: DQuat, side: Side) -> DQuat {
        let away = own * side.direction();
        // What stands on such a surface already is not turned, wherever on it it goes.
        let lean = tilt(self.facing) * tilt(-away).inverse();
        let mut turn = self.turn;
        if let Some(along) = self.along {
            let axes = DVec3::AXES.map(|axis| lean * own * axis);
            let up = |axis: &DVec3| axis.dot(self.facing).abs();
            let flattest = axes.into_iter().min_by(|a, b| up(a).total_cmp(&up(b)));
            if let Some(axis) = flattest.and_then(|axis| flat(axis, self.facing)) {
                let angle = axis.cross(along).dot(self.facing).atan2(axis.dot(along));
                turn += angle - (angle / FRAC_PI_2).round() * FRAC_PI_2;
            }
        }
        DQuat::from_axis_angle(self.facing, turn) * lean
    }
}

fn direction(way: [f32; 3]) -> Result<DVec3, CoreError> {
    let way = DVec3::from(way.map(f64::from)).try_normalize();
    way.ok_or(CoreError::ObjectOutOfRange)
}

/// What is left of a direction on a surface, one metre long.
fn flat(way: DVec3, facing: DVec3) -> Option<DVec3> {
    let flat = way - facing * way.dot(facing);
    (flat.length() > ALONG).then(|| flat.normalize())
}

/// Turns the ground into a surface that looks into this direction. What stood on the ground stands
/// on the surface then: on a slope as it was, only leaning; on a wall upright for whoever looks at
/// it, so that what was at the back is at the top.
fn tilt(facing: DVec3) -> DQuat {
    if facing.z.abs() <= WALL {
        let right = DVec3::Z.cross(facing).normalize();
        return DQuat::from_mat3(&DMat3::from_cols(right, facing.cross(right), facing));
    }
    if facing.z > 0.0 {
        return DQuat::from_rotation_arc(DVec3::Z, facing);
    }
    DQuat::from_rotation_arc(DVec3::NEG_Z, facing) * DQuat::from_axis_angle(DVec3::X, PI)
}

/// One of the objects that move together: a point of its mesh is in the world at `origin` and its
/// coordinates times `axes`.
struct Part<'a> {
    mesh: &'a MeshData,
    origin: DVec3,
    axes: DMat3,
}

impl Part<'_> {
    /// How far each point is into a direction, counted from a place.
    fn heights(&self, way: DVec3, from: DVec3) -> impl Iterator<Item = f64> + '_ {
        let start = (self.origin - from).dot(way);
        let slope = self.axes.transpose() * way;
        let points = self.mesh.points().iter();
        points.map(move |&point| start + slope.dot(DVec3::from(point.map(f64::from))))
    }
}

/// Several objects that keep their places to each other.
struct Body<'a> {
    parts: Vec<Part<'a>>,
    /// Around which it turns; anywhere near it.
    pivot: DVec3,
    /// Its own axes.
    own: DQuat,
}

/// Where a body touches a surface.
struct Foot {
    /// The middle of what touches it, in the world.
    middle: DVec3,
    /// The longest side of the box around the body.
    size: f64,
}

impl Body<'_> {
    /// Of the points that reach farthest into the direction `away`.
    fn foot(&self, away: DVec3) -> Foot {
        // Along its own axes a foot has the same middle however the body is turned.
        let axes = DVec3::AXES.map(|axis| self.own * axis);
        let right = axes.into_iter().find_map(|axis| flat(axis, away));
        let right = right.unwrap_or_else(|| away.any_orthonormal_vector());
        let ways = [away, right, away.cross(right)];
        let mut all = [Span::NONE; 3];
        for part in &self.parts {
            for (span, way) in all.iter_mut().zip(ways) {
                let heights = part.heights(way, self.pivot);
                heights.for_each(|height| span.add(height));
            }
        }
        let size = all.iter().map(Span::length).fold(0.0, f64::max);
        let [depth, ..] = all;
        if depth.is_empty() {
            let middle = self.pivot;
            return Foot { middle, size };
        }
        let limit = depth.high - depth.length() * FOOT - size * 1e-6;
        let mut foot = [Span::NONE; 2];
        let [_, right, up] = ways;
        for part in &self.parts {
            let depths = part.heights(away, self.pivot);
            let across = part.heights(right, self.pivot);
            let places = across.zip(part.heights(up, self.pivot));
            for (_, (x, y)) in depths.zip(places).filter(|&(depth, _)| depth >= limit) {
                let [across, along] = &mut foot;
                across.add(x);
                along.add(y);
            }
        }
        let [x, y] = foot.map(|span| span.middle());
        Foot {
            middle: self.pivot + away * depth.high + right * x + up * y,
            size,
        }
    }
}

#[derive(Clone, Copy)]
struct Span {
    low: f64,
    high: f64,
}

impl Span {
    const NONE: Self = Self {
        low: f64::INFINITY,
        high: f64::NEG_INFINITY,
    };

    fn add(&mut self, value: f64) {
        self.low = self.low.min(value);
        self.high = self.high.max(value);
    }

    fn is_empty(&self) -> bool {
        self.low > self.high
    }

    fn length(&self) -> f64 {
        (self.high - self.low).max(0.0)
    }

    fn middle(&self) -> f64 {
        f64::midpoint(self.low, self.high)
    }
}

/// Puts objects on a surface: `side` looks into it, and the middle of what touches it comes to
/// `at`, or as much as `depth` below that. All of them keep their places to each other.
pub(crate) fn place_on(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    side: Option<Side>,
    (at, depth): ([f32; 3], f32),
    footing: &Footing,
) -> Result<(), CoreError> {
    let lying = Lying::new(footing)?;
    let side = match side {
        Some(side) => side,
        None => document.side_below(ids)?,
    };
    let body = document.body(ids)?;
    let pivot = body.pivot;
    let turn = lying.turn_for(body.own, side);
    // Where it stands now; it is turned together with everything else.
    let foot = body.foot(body.own * side.direction()).middle;
    let at = DVec3::from(at.map(f64::from)) - lying.facing * f64::from(depth);
    let shift = at - (pivot + turn * (foot - pivot));
    // Rounding must not turn what only goes somewhere else.
    let is_turned = turn.xyz().length() > 1e-6;
    for id in document.with_followers(ids.clone()) {
        let transform = document.object(id)?.transform;
        let position = DVec3::from(transform.position.map(f64::from));
        let new = if is_turned {
            let rotation = DQuat::from_array(transform.rotation.map(f64::from));
            let position = pivot + turn * (position - pivot) + shift;
            Transform {
                position: position.as_vec3().into(),
                rotation: (turn * rotation).as_quat().to_array(),
                ..transform
            }
            .checked()?
        } else {
            let position = (position + shift).as_vec3().into();
            Transform {
                position,
                ..transform
            }
            .restored()?
        };
        document.object_mut(id)?.transform = new;
    }
    Ok(())
}

/// Something to put things on, at the place where a line of sight meets it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Surface {
    /// Whose face it is; `null` for the ground.
    pub object: Option<ObjectId>,
    /// In the world, in metres.
    pub at: [f64; 3],
    /// Away from it, towards whoever looks at it; one metre long.
    pub facing: [f64; 3],
    /// The middle of the whole flat area around the place. The ground has none, and neither has
    /// an area of very many faces.
    pub middle: Option<[f64; 3]>,
    /// How far the rim of that area is from its middle, in metres; 0 without one.
    pub room: f64,
    /// One of the axes of its object that runs along it, if there is one.
    pub along: Option<[f64; 3]>,
}

/// How something stands: on which side, and where the middle of what touches there is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Rest {
    pub side: Side,
    /// In the world, in metres.
    pub at: [f64; 3],
}

impl Document {
    /// What there is to put these objects on, at the place where a line of sight meets it first:
    /// a face of another object, or the ground as seen from above. What is attached to them is as
    /// little in the way as they are themselves.
    pub fn surface_query(
        &self,
        ray: Ray,
        moved: &[ObjectId],
    ) -> Result<Option<Surface>, CoreError> {
        let origin = DVec3::from(ray.origin);
        let Some(way) = DVec3::from(ray.direction).try_normalize() else {
            return Ok(None);
        };
        let moved = self.with_followers(moved.iter().copied().collect());
        let hit = self.first_hit(ray, |id| !moved.contains(&id))?;
        if origin.z > 0.0 && way.z <= -SHALLOWEST {
            let distance = -origin.z / way.z;
            let place = origin + way * distance;
            if place.is_finite() && hit.is_none_or(|hit| hit.distance > distance) {
                return Ok(Some(Surface {
                    object: None,
                    at: [place.x, place.y, 0.0],
                    facing: DVec3::Z.into(),
                    middle: None,
                    room: 0.0,
                    along: None,
                }));
            }
        }
        let Some(hit) = hit else {
            return Ok(None);
        };
        let corners = self.face_corners(hit.object, hit.face)?;
        let corners: Vec<DVec3> = corners.into_iter().map(DVec3::from).collect();
        let Some(facing) = area_vector(&corners).try_normalize() else {
            return Ok(None);
        };
        let facing = if facing.dot(way) > 0.0 {
            -facing
        } else {
            facing
        };
        let object = self.object(hit.object)?;
        let space = LocalSpace::of(object);
        let mesh = self.evaluated(hit.object)?.mesh;
        let area = area_around(mesh, hit.face as usize, |point| space.point_out(point));
        let own = DQuat::from_array(object.transform.rotation.map(f64::from)).normalize();
        let mut axes = DVec3::AXES.into_iter().map(|axis| own * axis);
        let along = axes.find(|axis| axis.dot(facing).abs() < ALONG);
        Ok(Some(Surface {
            object: Some(hit.object),
            at: hit.point,
            facing: facing.into(),
            middle: area.map(|area| area.middle.into()),
            room: area.map_or(0.0, |area| area.room),
            along: along.map(Into::into),
        }))
    }

    /// On which side these objects stand: on the lowest one if that touches the ground or another
    /// object, otherwise on one that does, as on a wall. Where nothing touches, the lowest one. A
    /// reference picture always has its back to what it is put on.
    pub fn rest_of(&self, objects: &[ObjectId]) -> Result<Rest, CoreError> {
        let ids = objects.iter().copied().collect();
        let side = self.side_below(&ids)?;
        let body = self.body(&ids)?;
        let at = body.foot(body.own * side.direction()).middle.into();
        Ok(Rest { side, at })
    }

    fn side_below(&self, ids: &BTreeSet<ObjectId>) -> Result<Side, CoreError> {
        if ids.len() == 1 && ids.iter().all(|&id| self.is_card(id)) {
            return Ok(Side::Back);
        }
        let body = self.body(ids)?;
        let moved = self.with_followers(ids.clone());
        // In steps, so that the bottom comes first among those that are practically as low.
        let height = |side: Side| ((body.own * side.direction()).z * 1e3).round();
        let mut sides = Side::ALL;
        sides.sort_by(|&a, &b| height(a).total_cmp(&height(b)));
        let [lowest, ..] = sides;
        let others = Side::ALL.into_iter().filter(|&side| side != lowest);
        for side in std::iter::once(lowest).chain(others) {
            if self.touches(&body, side, &moved)? {
                return Ok(side);
            }
        }
        Ok(lowest)
    }

    /// Whether there is something right at the middle of this side.
    fn touches(
        &self,
        body: &Body,
        side: Side,
        moved: &BTreeSet<ObjectId>,
    ) -> Result<bool, CoreError> {
        let away = body.own * side.direction();
        let foot = body.foot(away);
        let reach = foot.size * TOUCH;
        if reach == 0.0 {
            return Ok(false);
        }
        if away.z < -WALL && foot.middle.z.abs() <= reach {
            return Ok(true);
        }
        let origin = foot.middle - away * reach;
        for (id, object) in self.seen_objects() {
            if moved.contains(&id) {
                continue;
            }
            let space = LocalSpace::of(object);
            let line = Line {
                origin: space.point_in(origin),
                direction: space.direction_in(away),
            };
            if first_face(self.evaluated(id)?.mesh, line, reach * 2.0).is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// What goes on a surface together. Holes and what only shapes others do not touch it, unless
    /// there is nothing else.
    fn body(&self, ids: &BTreeSet<ObjectId>) -> Result<Body<'_>, CoreError> {
        let first = ids.first().ok_or(CoreError::NothingSelected)?;
        let first = self.object(*first)?.transform;
        let own = match ids.len() {
            1 => DQuat::from_array(first.rotation.map(f64::from)).normalize(),
            _ => DQuat::IDENTITY,
        };
        let all = self.with_followers(ids.clone());
        let is_solid = self.solids();
        let has_solid = all.iter().any(|&id| is_solid(id));
        let mut parts = vec![];
        for id in all {
            if has_solid && !is_solid(id) {
                continue;
            }
            let transform = self.object(id)?.transform;
            let rotation = DQuat::from_array(transform.rotation.map(f64::from)).normalize();
            let scale = DVec3::from(transform.scale.map(f64::from));
            parts.push(Part {
                mesh: self.evaluated(id)?.mesh,
                origin: transform.position.map(f64::from).into(),
                axes: DMat3::from_quat(rotation) * DMat3::from_diagonal(scale),
            });
        }
        Ok(Body {
            parts,
            pivot: first.position.map(f64::from).into(),
            own,
        })
    }
}

#[derive(Clone, Copy)]
struct Area {
    middle: DVec3,
    /// From the middle to the nearest place on its rim.
    room: f64,
}

/// The flat area to which a face belongs. `point_out` says where a point of the mesh is.
fn area_around(mesh: &MeshData, face: usize, point_out: impl Fn(DVec3) -> DVec3) -> Option<Area> {
    let place = |point: u32| {
        let point = mesh.points().get(point as usize).copied();
        DVec3::from(point.unwrap_or_default().map(f64::from))
    };
    let own: Vec<DVec3> = mesh.face(face)?.iter().map(|&point| place(point)).collect();
    let start = *own.first()?;
    let normal = area_vector(&own).try_normalize()?;
    let limit = DVec3::from(mesh.bounds()?.size().map(f64::from)).length() * LEVEL;
    let is_level = |point: u32| (place(point) - start).dot(normal).abs() <= limit;
    let level = mesh.faces().enumerate();
    let level = level.filter(|(_, corners)| corners.iter().all(|&point| is_level(point)));
    let level: Vec<(usize, &[u32])> = level.take(MOST_FACES + 1).collect();
    if level.len() > MOST_FACES {
        return None;
    }
    // From face to face over the points that they share.
    let mut at_point: HashMap<u32, Vec<usize>> = HashMap::new();
    for (index, (_, corners)) in level.iter().enumerate() {
        for &point in *corners {
            at_point.entry(point).or_default().push(index);
        }
    }
    let mut open = vec![level.iter().position(|&(index, _)| index == face)?];
    let mut is_done = vec![false; level.len()];
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    let (mut sum, mut total) = (DVec3::ZERO, 0.0);
    while let Some(index) = open.pop() {
        if std::mem::replace(is_done.get_mut(index)?, true) {
            continue;
        }
        let (_, corners) = level.get(index)?;
        for (&a, &b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
            open.extend(at_point.remove(&a).into_iter().flatten());
            *edges.entry((a.min(b), a.max(b))).or_default() += 1;
        }
        let corners: Vec<DVec3> = corners.iter().map(|&point| place(point)).collect();
        let (&first, rest) = corners.split_first()?;
        for pair in rest.windows(2) {
            if let &[a, b] = pair {
                // Where the outline turns inwards, this takes away again what was too much.
                let area = (a - first).cross(b - first).dot(normal);
                sum += (first + a + b) * (area / 3.0);
                total += area;
            }
        }
    }
    let middle = Some(sum / total).filter(|middle| middle.is_finite())?;
    let middle = point_out(middle);
    let rim = edges.iter().filter(|&(_, &count)| count == 1);
    let room = rim.map(|(&(a, b), _)| {
        let (a, b) = (point_out(place(a)), point_out(place(b)));
        let share = (middle - a).dot(b - a) / (b - a).length_squared();
        // Two points at the same place have no direction between them.
        let share = if share.is_finite() { share } else { 0.0 };
        middle.distance(a.lerp(b, share.clamp(0.0, 1.0)))
    });
    let room = room.fold(f64::INFINITY, f64::min);
    Some(Area { middle, room }).filter(|area| area.room.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::mesh::MeshData;
    use crate::shapes::{Shape, cube, plane_grid};
    use std::f32::consts::FRAC_PI_6;

    const UP: [f32; 3] = [0.0, 0.0, 1.0];
    const DOWN: [f64; 3] = [0.0, 0.0, -1.0];

    /// Longer than it is deep, and deeper than it is high, with its origin in the middle of its
    /// base.
    fn brick() -> MeshData {
        let box_of_one = cube(1.0).unwrap();
        let points = box_of_one.points().iter();
        let points = points.map(|&[x, y, z]| [x * 4.0, y * 2.0, z]).collect();
        box_of_one.with_points(points).unwrap()
    }

    fn add(document: &mut Document, mesh: MeshData, transform: Transform) -> ObjectId {
        document.add_mesh_object("shape.cube", mesh, transform)
    }

    fn on(facing: [f32; 3]) -> Footing {
        Footing {
            facing,
            along: None,
            turn: 0.0,
        }
    }

    fn put(document: &mut Document, objects: &[ObjectId], at: [f32; 3], on: Footing) {
        let command = Command::PlaceObjects {
            objects: objects.to_vec(),
            at,
            on,
            side: None,
            depth: 0.0,
        };
        command.apply(document).unwrap();
    }

    /// Where the axes of an object point.
    fn axes(document: &Document, id: ObjectId) -> [DVec3; 3] {
        let rotation = document.object(id).unwrap().transform.rotation;
        let rotation = DQuat::from_array(rotation.map(f64::from));
        DVec3::AXES.map(|axis| rotation * axis)
    }

    #[track_caller]
    fn assert_near(found: impl Into<DVec3>, expected: impl Into<DVec3>) {
        let (found, expected) = (found.into(), expected.into());
        assert!(found.distance(expected) < 1e-5, "{found} != {expected}");
    }

    fn place(document: &Document, id: ObjectId) -> DVec3 {
        let position = document.object(id).unwrap().transform.position;
        position.map(f64::from).into()
    }

    #[test]
    fn things_stand_upright_on_every_wall() {
        for facing in [
            [0.0, -1.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [-1.0, 0.0, 0.0],
            // Not quite upright, and longer than a metre.
            [3.0, 2.0, 1.0],
            [-1.0, 2.0, -0.5],
        ] {
            let mut document = Document::default();
            let id = add(&mut document, brick(), Transform::at([7.0, 8.0, 0.0]));
            put(&mut document, &[id], [1.0, 2.0, 3.0], on(facing));
            assert_near(place(&document, id), [1.0, 2.0, 3.0]);
            let [right, back, up] = axes(&document, id);
            let facing = DVec3::from(facing.map(f64::from)).normalize();
            assert_near(up, facing);
            // Whoever stands in front of it sees its right side on the right.
            assert_near(right, DVec3::Z.cross(facing).normalize());
            assert!(back.z > 0.8, "{back}");
        }
    }

    #[test]
    fn on_a_slope_or_below_a_ceiling_it_keeps_its_heading() {
        let half = 0.5_f64.sqrt() as f32;
        for facing in [[half, 0.0, half], [0.0, half, half], [0.3, 0.2, 1.0], UP] {
            let mut document = Document::default();
            let id = add(&mut document, brick(), Transform::default());
            put(&mut document, &[id], [0.0; 3], on(facing));
            let [right, back, up] = axes(&document, id);
            assert_near(up, DVec3::from(facing.map(f64::from)).normalize());
            assert!(right.x > 0.7 && back.y > 0.7, "{right} {back}");
        }
        let mut document = Document::default();
        let id = add(&mut document, brick(), Transform::default());
        put(&mut document, &[id], [0.0, 0.0, 5.0], on([0.0, 0.0, -1.0]));
        let [right, _, up] = axes(&document, id);
        assert_near(up, DVec3::NEG_Z);
        assert_near(right, DVec3::X);
    }

    #[test]
    fn from_wall_to_wall_and_back_nothing_is_lost() {
        let mut document = Document::default();
        let start = Transform::default().with_degrees([0.0, 0.0, 20.0]);
        let id = add(&mut document, brick(), start.unwrap());
        let before = axes(&document, id);
        for facing in [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.5, 0.1, 1.0]] {
            let wall = cube(4.0).unwrap();
            // Something has to be there, or it would lie down on its lowest side.
            let way = DVec3::from(facing.map(f64::from)).normalize();
            let turn = DQuat::from_rotation_arc(DVec3::Z, way).as_quat().to_array();
            let transform = Transform {
                position: (way * -4.0).as_vec3().into(),
                rotation: turn,
                ..Transform::default()
            };
            let wall = add(&mut document, wall, transform);
            put(&mut document, &[id], [0.0; 3], on(facing));
            // Once more to another place of the same wall: not a single digit of it turns.
            let turned = document.object(id).unwrap().transform.rotation;
            put(
                &mut document,
                &[id],
                (way.any_orthonormal_vector() * 0.5).as_vec3().into(),
                on(facing),
            );
            assert_eq!(document.object(id).unwrap().transform.rotation, turned);
            document.remove_objects(&[wall].into());
            document.object_mut(id).unwrap().transform.position = [0.0; 3];
            let lying = Command::PlaceObjects {
                objects: vec![id],
                at: [0.0; 3],
                on: on(UP),
                side: Some(Side::Bottom),
                depth: 0.0,
            };
            lying.apply(&mut document).unwrap();
            for (found, expected) in axes(&document, id).into_iter().zip(before) {
                assert_near(found, expected);
            }
        }
    }

    #[test]
    fn it_turns_as_little_as_possible_to_run_along_an_edge() {
        let edge = FRAC_PI_6;
        for (heading, expected) in [(0.0, 30.0), (20.0, 30.0), (80.0, 120.0), (-50.0, -60.0)] {
            let mut document = Document::default();
            let start = Transform::default().with_degrees([0.0, 0.0, heading]);
            let id = add(&mut document, brick(), start.unwrap());
            let along = Footing {
                along: Some([edge.cos(), edge.sin(), 0.4]),
                ..on(UP)
            };
            put(&mut document, &[id], [0.0; 3], along);
            let degrees = document.object(id).unwrap().transform.degrees();
            assert_near(degrees.map(f64::from), [0.0, 0.0, expected]);
        }
    }

    #[test]
    fn it_can_be_turned_on_the_surface() {
        let mut document = Document::default();
        let id = add(&mut document, brick(), Transform::default());
        let turned = Footing {
            turn: std::f32::consts::FRAC_PI_2,
            ..on([0.0, -1.0, 0.0])
        };
        put(&mut document, &[id], [0.0; 3], turned);
        // From the front: what was on the right is at the top now.
        let [right, back, _] = axes(&document, id);
        assert_near(right, DVec3::Z);
        assert_near(back, DVec3::NEG_X);
    }

    #[test]
    fn the_middle_of_what_touches_comes_to_the_place() {
        let mut document = Document::default();
        // A foot under one end of a board that is wider than it.
        let foot = add(
            &mut document,
            cube(1.0).unwrap(),
            Transform::at([1.0, 0.0, 0.0]),
        );
        let board = add(&mut document, brick(), Transform::at([2.0, 0.0, 1.0]));
        let command = Command::JoinObjects {
            objects: vec![foot, board],
            into: foot,
        };
        command.apply(&mut document).unwrap();
        put(
            &mut document,
            &[foot],
            [5.0, 6.0, 7.0],
            on([0.0, -1.0, 0.0]),
        );
        let bounds = document.exact_bounds(foot).unwrap().unwrap();
        assert_near(bounds.min.map(f64::from), [4.0, 4.0, 6.0]);
        assert_near(bounds.max.map(f64::from), [8.0, 6.0, 8.0]);
    }

    #[test]
    fn several_things_and_what_follows_them_stay_together() {
        let mut document = Document::default();
        let table = add(&mut document, brick(), Transform::default());
        let lamp = add(
            &mut document,
            cube(0.5).unwrap(),
            Transform::at([1.0, 0.0, 1.0]),
        );
        let bulb = add(
            &mut document,
            cube(0.1).unwrap(),
            Transform::at([1.0, 0.0, 1.5]),
        );
        document.attach(&[bulb].into(), lamp).unwrap();
        put(
            &mut document,
            &[table, lamp],
            [0.0, 0.0, 9.0],
            on([0.0, -1.0, 0.0]),
        );
        assert_near(place(&document, table), [0.0, 0.0, 9.0]);
        assert_near(place(&document, lamp), [1.0, -1.0, 9.0]);
        assert_near(place(&document, bulb), [1.0, -1.5, 9.0]);
        assert_eq!(axes(&document, bulb), axes(&document, table));
    }

    #[test]
    fn it_can_be_sunk_in() {
        let mut document = Document::default();
        let id = add(&mut document, brick(), Transform::default());
        let command = Command::PlaceObjects {
            objects: vec![id],
            at: [0.0, 0.0, 2.0],
            on: on([1.0, 0.0, 0.0]),
            side: Some(Side::Top),
            depth: 0.25,
        };
        command.apply(&mut document).unwrap();
        let bounds = document.exact_bounds(id).unwrap().unwrap();
        assert_near(bounds.min.map(f64::from), [-0.25, -2.0, 1.0]);
        assert_near(bounds.max.map(f64::from), [0.75, 2.0, 3.0]);
    }

    #[test]
    fn a_direction_needs_a_length() {
        let (document, ids) = {
            let mut document = Document::default();
            let id = add(&mut document, brick(), Transform::default());
            (document, vec![id])
        };
        for footing in [
            on([0.0; 3]),
            on([f32::NAN, 0.0, 1.0]),
            Footing {
                along: Some([0.0; 3]),
                ..on(UP)
            },
            Footing {
                turn: f32::INFINITY,
                ..on(UP)
            },
        ] {
            let command = Command::PlaceObjects {
                objects: ids.clone(),
                at: [0.0; 3],
                on: footing,
                side: None,
                depth: 0.0,
            };
            let refused = command.apply(&mut document.clone());
            assert_eq!(refused, Err(CoreError::ObjectOutOfRange));
            let new = Command::AddObject {
                shape: Shape::Cube { size: 1.0 },
                position: [0.0; 3],
                on: Some(footing),
            };
            let refused = new.apply(&mut document.clone());
            assert_eq!(refused, Err(CoreError::ObjectOutOfRange));
        }
        // Straight away from the surface is no direction on it, but nothing wrong either.
        let away = Footing {
            along: Some(UP),
            ..on(UP)
        };
        put(&mut document.clone(), &ids, [0.0; 3], away);
    }

    #[test]
    fn a_new_shape_can_stand_on_a_wall() {
        let mut document = Document::default();
        let command = Command::AddObject {
            shape: Shape::Cube { size: 2.0 },
            position: [1.0, 2.0, 3.0],
            on: Some(on([1.0, 0.0, 0.0])),
        };
        command.apply(&mut document).unwrap();
        let id = *document.selection().first().unwrap();
        let bounds = document.exact_bounds(id).unwrap().unwrap();
        assert_near(bounds.min.map(f64::from), [1.0, 1.0, 2.0]);
        assert_near(bounds.max.map(f64::from), [3.0, 3.0, 4.0]);
    }

    #[test]
    fn it_knows_on_which_side_something_stands() {
        let lying = |degrees: [f32; 3], position: [f32; 3]| {
            let transform = Transform::at(position).with_degrees(degrees).unwrap();
            let mut document = Document::default();
            let id = add(&mut document, brick(), transform);
            (document, id)
        };
        let rest = |document: &Document, id: ObjectId| document.rest_of(&[id]).unwrap();
        let side = |document: &Document, id: ObjectId| rest(document, id).side;

        let (document, id) = lying([0.0; 3], [0.0; 3]);
        assert_eq!(side(&document, id), Side::Bottom);
        assert_near(rest(&document, id).at, DVec3::ZERO);
        // On its right side, on the ground and in the air.
        for height in [2.0, 5.0] {
            let (document, id) = lying([0.0, 90.0, 0.0], [0.0, 0.0, height]);
            assert_eq!(side(&document, id), Side::Right);
            assert_near(rest(&document, id).at, [0.5, 0.0, f64::from(height) - 2.0]);
        }
        // Its bottom at a wall, while its front is the lowest.
        let (mut document, id) = lying([90.0, 0.0, 0.0], [0.0, 0.0, 5.0]);
        assert_eq!(side(&document, id), Side::Front);
        let wall = add(
            &mut document,
            cube(8.0).unwrap(),
            Transform::at([0.0, 4.0, 0.0]),
        );
        assert_eq!(side(&document, id), Side::Bottom);
        // What moves along with it is no wall.
        document.attach(&[wall].into(), id).unwrap();
        assert_eq!(side(&document, id), Side::Front);
        assert_eq!(document.rest_of(&[]), Err(CoreError::NothingSelected));
    }

    fn ray(origin: [f64; 3], direction: [f64; 3]) -> Ray {
        Ray { origin, direction }
    }

    #[test]
    fn the_first_thing_that_does_not_move_is_the_surface() {
        let mut document = Document::default();
        let turned = Transform::default().with_degrees([0.0, 0.0, 30.0]);
        let table = add(&mut document, brick(), turned.unwrap());
        let lamp = add(
            &mut document,
            cube(0.5).unwrap(),
            Transform::at([0.0, 0.0, 1.0]),
        );
        let bulb = add(
            &mut document,
            cube(0.5).unwrap(),
            Transform::at([0.0, 0.0, 2.0]),
        );
        document.attach(&[bulb].into(), lamp).unwrap();
        let above = ray([0.1, 0.2, 9.0], DOWN);
        let find = |ray, moved: &[ObjectId]| document.surface_query(ray, moved).unwrap();

        let first = find(above, &[]).unwrap();
        assert_eq!(first.object, Some(bulb));
        let found = find(above, &[lamp]).unwrap();
        assert_eq!(found.object, Some(table));
        assert_near(found.at, [0.1, 0.2, 1.0]);
        assert_near(found.facing, [0.0, 0.0, 1.0]);
        assert_near(found.middle.unwrap(), [0.0, 0.0, 1.0]);
        assert!((found.room - 1.0).abs() < 1e-6, "{}", found.room);
        let (sin, cos) = 30.0_f64.to_radians().sin_cos();
        assert_near(found.along.unwrap(), [cos, sin, 0.0]);
        let ground = find(above, &[lamp, table]).unwrap();
        assert_eq!(
            (ground.object, ground.middle, ground.along),
            (None, None, None)
        );
        assert_near(ground.at, [0.1, 0.2, 0.0]);
        assert_near(ground.facing, [0.0, 0.0, 1.0]);

        // From below there is no ground in the way, and it is seen from its other side.
        let below = find(ray([0.1, 0.2, -5.0], [0.0, 0.0, 1.0]), &[]).unwrap();
        assert_eq!(below.object, Some(table));
        assert_near(below.facing, DOWN);
        // Beside everything there is only the ground, unless one looks along it.
        assert!(find(ray([50.0, 0.0, 1.0], [1.0, 0.0, -0.2]), &[]).is_some());
        for direction in [
            [1.0, 0.0, -0.05],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0; 3],
        ] {
            assert_eq!(find(ray([50.0, 0.0, 1.0], direction), &[]), None);
        }
    }

    #[test]
    fn a_divided_side_has_one_middle() {
        let area = |mesh: &MeshData, face| area_around(mesh, face, |point| point);
        let middle = |mesh: &MeshData, face| area(mesh, face).unwrap().middle;
        let grid = plane_grid(2.0, 8).unwrap();
        for face in [0, 27, 63] {
            assert_near(middle(&grid, face), DVec3::ZERO);
            assert!((area(&grid, face).unwrap().room - 1.0).abs() < 1e-6);
        }
        for face in 0..6 {
            let corners = brick().face(face).unwrap().to_vec();
            let points = corners
                .iter()
                .map(|&point| brick().points()[point as usize]);
            let sum: DVec3 = points.map(|point| DVec3::from(point.map(f64::from))).sum();
            assert_near(middle(&brick(), face), sum / 4.0);
        }
        // Two steps of the same height that do not touch each other.
        let mut document = Document::default();
        let ids = [0.0, 3.0].map(|x| {
            let transform = Transform::at([x, 0.0, 0.0]);
            add(&mut document, cube(1.0).unwrap(), transform)
        });
        let command = Command::JoinObjects {
            objects: ids.to_vec(),
            into: ids[0],
        };
        command.apply(&mut document).unwrap();
        let found = document
            .surface_query(ray([3.2, 0.1, 9.0], DOWN), &[])
            .unwrap();
        assert_near(found.unwrap().middle.unwrap(), [3.0, 0.0, 1.0]);
        // An angle: the middle of its area and not of the box around it.
        let points = [
            [0.0, 0.0],
            [3.0, 0.0],
            [3.0, 1.0],
            [1.0, 1.0],
            [1.0, 3.0],
            [0.0, 3.0],
        ];
        let points = points.map(|[x, y]| [x, y, 0.0]).to_vec();
        let angle = MeshData::new(points, vec![0, 6], (0..6).collect()).unwrap();
        assert_near(middle(&angle, 0), [1.1, 1.1, 0.0]);
        // So many faces that nobody waits for it.
        assert!(area(&plane_grid(1.0, 80).unwrap(), 5).is_none());
    }
}
