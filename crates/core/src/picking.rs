//! What is under the pointer or inside a selection box. Only reads the document.

use glam::{DQuat, DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::document::{Document, Object, ObjectId};
use crate::error::CoreError;
use crate::image::ImageDepth;
use crate::mesh::{Bounds, MeshData};

/// A line of sight in world space. The length of the direction does not matter.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Ray {
    pub origin: [f64; 3],
    pub direction: [f64; 3],
}

/// The first thing a ray meets.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct RayHit {
    pub object: ObjectId,
    pub face: u32,
    /// In world space, metres.
    pub point: [f64; 3],
    /// Metres from the origin of the ray.
    pub distance: f64,
}

impl Document {
    /// The nearest visible face, seen from either side. A reference picture is only found where
    /// nothing else is, so that it is never in the way of what is modelled along it; a locked one
    /// not at all. Of several pictures the one that is drawn on top counts.
    pub fn ray_query(&self, ray: Ray) -> Result<Option<RayHit>, CoreError> {
        self.first_hit(ray, |_| true)
    }

    /// The same, as if there were no other objects than these.
    pub(crate) fn first_hit(
        &self,
        ray: Ray,
        is_meant: impl Fn(ObjectId) -> bool,
    ) -> Result<Option<RayHit>, CoreError> {
        let origin = DVec3::from(ray.origin);
        let Some(direction) = DVec3::from(ray.direction).try_normalize() else {
            return Ok(None);
        };
        if !origin.is_finite() {
            return Ok(None);
        }
        let mut nearest: Option<RayHit> = None;
        // How far in front the nearest one is drawn; higher is nearer to the eye.
        let mut layer = 0;
        for (id, object) in self.seen_objects().filter(|&(id, _)| is_meant(id)) {
            let Some(own_layer) = layer_of(object).filter(|&own| own >= layer) else {
                continue;
            };
            let space = LocalSpace::of(object);
            // Not normalised again, so distances along it stay world metres.
            let local = Line {
                origin: space.point_in(origin),
                direction: space.direction_in(direction),
            };
            let limit = nearest.filter(|_| own_layer == layer);
            let limit = limit.map_or(f64::INFINITY, |hit| hit.distance);
            if let Some((distance, face)) = first_face(self.evaluated(id)?.mesh, local, limit) {
                layer = own_layer;
                nearest = Some(RayHit {
                    object: id,
                    face,
                    point: (origin + direction * distance).into(),
                    distance,
                });
            }
        }
        Ok(nearest)
    }

    /// The corners of one face in world space, in order around it; empty for an unknown face.
    /// Together with `ray_query` this finds the corner nearest to the pointer.
    pub fn face_corners(&self, id: ObjectId, face: u32) -> Result<Vec<[f64; 3]>, CoreError> {
        let object = self.object(id)?;
        let mesh = self.evaluated(id)?.mesh;
        let space = LocalSpace::of(object);
        let corners = mesh.faces().nth(face as usize).unwrap_or_default();
        Ok(corners
            .iter()
            .filter_map(|&point| mesh.points().get(point as usize))
            .map(|point| space.point_out(DVec3::from(point.map(f64::from))).into())
            .collect())
    }

    /// Visible objects of which any part, hidden behind others or not, lies between the four
    /// lines of sight through the corners of a box on the screen, given in order around it.
    /// Reference pictures have to be inside as a whole, because they often fill the background.
    pub fn box_query(&self, corners: [Ray; 4]) -> Result<Vec<ObjectId>, CoreError> {
        let Some(planes) = side_planes(corners) else {
            return Ok(Vec::new());
        };
        let mut found = Vec::new();
        for (id, object) in self.seen_objects() {
            let space = LocalSpace::of(object);
            let local = planes.map(|plane| space.plane_in(plane));
            let mesh = self.evaluated(id)?.mesh;
            let is_found = match object.image {
                Some(card) => !card.look.locked && lies_inside(mesh, &local),
                None => reaches_into(mesh, &local),
            };
            if is_found {
                found.push(id);
            }
        }
        Ok(found)
    }
}

/// `None` for what a click never finds.
fn layer_of(object: &Object) -> Option<u8> {
    let Some(card) = object.image else {
        return Some(3);
    };
    match card.look.depth {
        _ if card.look.locked => None,
        ImageDepth::Front => Some(2),
        ImageDepth::Scene => Some(1),
        ImageDepth::Behind => Some(0),
    }
}

fn lies_inside(mesh: &MeshData, planes: &[Plane; 4]) -> bool {
    let is_inside = |point: &[f32; 3]| {
        let point = DVec3::from(point.map(f64::from));
        planes.iter().all(|plane| plane.height(point) >= 0.0)
    };
    mesh.points().iter().all(is_inside)
}

/// Queries go to the object's own space instead of moving every point to the world.
pub(crate) struct LocalSpace {
    position: DVec3,
    rotation: DQuat,
    scale: DVec3,
}

impl LocalSpace {
    pub fn of(object: &Object) -> Self {
        let transform = &object.transform;
        Self {
            position: transform.position.map(f64::from).into(),
            rotation: DQuat::from_array(transform.rotation.map(f64::from)).normalize(),
            scale: transform.scale.map(f64::from).into(),
        }
    }

    pub fn point_in(&self, point: DVec3) -> DVec3 {
        self.direction_in(point - self.position)
    }

    pub fn point_out(&self, point: DVec3) -> DVec3 {
        self.rotation * (point * self.scale) + self.position
    }

    pub fn direction_in(&self, direction: DVec3) -> DVec3 {
        self.rotation.inverse() * direction / self.scale
    }

    fn plane_in(&self, plane: Plane) -> Plane {
        Plane {
            normal: self.scale * (self.rotation.inverse() * plane.normal),
            offset: plane.offset + plane.normal.dot(self.position),
        }
    }
}

pub(crate) struct Line {
    pub origin: DVec3,
    pub direction: DVec3,
}

/// Distance and index of the first face closer than `limit`.
pub(crate) fn first_face(mesh: &MeshData, line: Line, limit: f64) -> Option<(f64, u32)> {
    first_face_of(mesh, line, limit, |_| true)
}

/// The same, but only for faces with such points.
pub(crate) fn first_face_of(
    mesh: &MeshData,
    line: Line,
    limit: f64,
    is_meant: impl Fn(&[u32]) -> bool,
) -> Option<(f64, u32)> {
    if !passes_through(mesh.bounds()?, &line) {
        return None;
    }
    let across = line.direction.normalize().any_orthonormal_pair();
    let mut nearest = None;
    let mut limit = limit;
    let mut corners: Vec<DVec3> = Vec::new();
    for (index, face) in (0u32..).zip(mesh.faces()) {
        corners.clear();
        corners.extend(face.iter().filter_map(|&point| {
            let point = mesh.points().get(point as usize)?;
            Some(DVec3::from(point.map(f64::from)) - line.origin)
        }));
        if let Some(distance) = face_distance(&corners, line.direction, across)
            && distance > 0.0
            && distance < limit
            && is_meant(face)
        {
            limit = distance;
            nearest = Some((distance, index));
        }
    }
    nearest
}

/// How often `direction` fits between the origin of a line and the place where it meets a face,
/// negative behind the origin; `None` if it misses the face. `corners` are relative to that
/// origin, and `across` are two directions at right angles to the line and to each other.
pub(crate) fn face_distance(
    corners: &[DVec3],
    direction: DVec3,
    across: (DVec3, DVec3),
) -> Option<f64> {
    crossing(corners, direction, across).map(|(distance, _)| distance)
}

/// The same, and 1 if the line comes out at the front of the face there, or -1 if it goes in. All
/// of these along a line through a closed body add up to 0, and those ahead of a place in it to 1.
/// For that `across` has to be a pair that glam makes from the direction.
pub(crate) fn crossing(
    corners: &[DVec3],
    direction: DVec3,
    (right, up): (DVec3, DVec3),
) -> Option<(f64, i32)> {
    // Looking along the line, every point has a place in the plane across it, and the line is
    // at (0, 0). Neighbouring faces see their common edge at exactly the same place, so the
    // line never slips through between them.
    let place = |point: DVec3| DVec2::new(point.dot(right), point.dot(up));
    let turns = winding_number(corners.iter().map(|&corner| place(corner)));
    if turns == 0 {
        return None;
    }
    let normal = area_vector(corners);
    let middle = corners.iter().sum::<DVec3>() / corners.len() as f64;
    let distance = normal.dot(middle) / normal.dot(direction);
    // A face that the line only grazes has none that can be calculated, but it is met: to leave it
    // out would open the body.
    let along = |corner: &DVec3| corner.dot(direction) / direction.length_squared();
    let ends = corners.iter().map(along);
    let ends = ends.fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], it| {
        [low.min(it), high.max(it)]
    });
    let distance = distance.max(ends[0]).min(ends[1]);
    distance.is_finite().then_some((distance, turns))
}

/// How often the outline runs around (0, 0); right for outlines that bend inwards, too.
/// After D. Sunday, "Inclusion of a Point in a Polygon" (2001).
fn winding_number(outline: impl Iterator<Item = DVec2> + Clone) -> i32 {
    let next = outline.clone().cycle().skip(1);
    let mut turns = 0;
    for (a, b) in outline.zip(next) {
        let side = a.perp_dot(b);
        if a.y <= 0.0 && b.y > 0.0 && side > 0.0 {
            turns += 1;
        } else if a.y > 0.0 && b.y <= 0.0 && side < 0.0 {
            turns -= 1;
        }
    }
    turns
}

/// Points along the normal; its length is twice the area.
pub(crate) fn area_vector(corners: &[DVec3]) -> DVec3 {
    let Some((&first, rest)) = corners.split_first() else {
        return DVec3::ZERO;
    };
    rest.windows(2)
        .map(|pair| match pair {
            &[a, b] => (a - first).cross(b - first),
            _ => DVec3::ZERO,
        })
        .sum()
}

fn passes_through(bounds: Bounds, line: &Line) -> bool {
    let min = DVec3::from(bounds.min.map(f64::from));
    let max = DVec3::from(bounds.max.map(f64::from));
    // A little larger, so that rounding cannot lose a flat object or a touched edge.
    let slack = DVec3::splat((max - min).max_element() * 1e-6 + 1e-9);
    let (min, max) = (min - slack, max + slack);
    let (mut start, mut end) = (0.0_f64, f64::INFINITY);
    for axis in 0..3 {
        let (origin, direction) = (line.origin[axis], line.direction[axis]);
        if direction == 0.0 {
            if origin < min[axis] || origin > max[axis] {
                return false;
            }
            continue;
        }
        let (a, b) = (
            (min[axis] - origin) / direction,
            (max[axis] - origin) / direction,
        );
        start = start.max(a.min(b));
        end = end.min(a.max(b));
    }
    start <= end
}

/// Points with `normal · point + offset >= 0` are inside.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Plane {
    normal: DVec3,
    offset: f64,
}

impl Plane {
    pub fn height(&self, point: DVec3) -> f64 {
        self.normal.dot(point) + self.offset
    }
}

/// The four sides of the space seen through the box; `None` for a box without area.
/// Works for lines that spread from the eye and for parallel ones.
pub(crate) fn side_planes(corners: [Ray; 4]) -> Option<[Plane; 4]> {
    let mut lines = [(DVec3::ZERO, DVec3::ZERO); 4];
    for (line, ray) in lines.iter_mut().zip(corners) {
        let direction = DVec3::from(ray.direction).try_normalize()?;
        let origin = DVec3::from(ray.origin);
        *line = (origin, origin + direction);
    }
    let mut planes = [Plane {
        normal: DVec3::ZERO,
        offset: 0.0,
    }; 4];
    for (index, plane) in planes.iter_mut().enumerate() {
        let (origin, ahead) = lines[index];
        let (_, neighbour) = lines[(index + 1) % 4];
        let (_, opposite) = lines[(index + 2) % 4];
        let normal = (ahead - origin).cross(neighbour - ahead).try_normalize()?;
        let side = Plane {
            normal,
            offset: -normal.dot(origin),
        };
        // The corners may run either way around.
        let sign = if side.height(opposite) < 0.0 {
            -1.0
        } else {
            1.0
        };
        *plane = Plane {
            normal: side.normal * sign,
            offset: side.offset * sign,
        };
    }
    Some(planes)
}

/// Whether any face has a part on the inner side of all planes.
fn reaches_into(mesh: &MeshData, planes: &[Plane; 4]) -> bool {
    let mut corners: Vec<DVec3> = Vec::new();
    for face in mesh.faces() {
        corners.clear();
        corners.extend(
            face.iter()
                .filter_map(|&point| mesh.points().get(point as usize))
                .map(|point| DVec3::from(point.map(f64::from))),
        );
        // One bit per plane that the corner lies behind.
        let behind = |corner: &DVec3| -> u8 {
            (0u8..)
                .zip(planes)
                .map(|(bit, plane)| u8::from(plane.height(*corner) < 0.0) << bit)
                .sum()
        };
        if corners.iter().any(|corner| behind(corner) == 0) {
            return true;
        }
        let all_behind_one = corners
            .iter()
            .fold(0b1111, |all, corner| all & behind(corner));
        if all_behind_one == 0 && has_area_inside(&corners, planes) {
            return true;
        }
    }
    false
}

/// For faces that cross the space without having a corner in it, like a wall behind a small box.
/// Cuts the outline plane by plane (Sutherland and Hodgman, 1974). An outline that bends inwards
/// may leave parts without area, which do not count.
fn has_area_inside(corners: &[DVec3], planes: &[Plane; 4]) -> bool {
    let mut outline = corners.to_vec();
    for plane in planes {
        let mut kept = Vec::with_capacity(outline.len() + 1);
        for (&a, &b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
            let (from, to) = (plane.height(a), plane.height(b));
            if from >= 0.0 {
                kept.push(a);
            }
            if (from >= 0.0) != (to >= 0.0) {
                kept.push(a + (b - a) * (from / (from - to)));
            }
        }
        outline = kept;
    }
    area_vector(&outline).length() > area_vector(corners).length() * 1e-12
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::frames::Around;
    use crate::shapes::Shape;
    use crate::transform::Transform;

    const DOWN: [f64; 3] = [0.0, 0.0, -1.0];

    fn add(document: &mut Document, shape: Shape, position: [f32; 3]) -> ObjectId {
        let command = Command::add(shape, position);
        command.apply(document).unwrap();
        *document.selection().first().unwrap()
    }

    fn cube(document: &mut Document, position: [f32; 3]) -> ObjectId {
        add(document, Shape::Cube { size: 1.0 }, position)
    }

    #[test]
    fn face_corners_follow_the_object() {
        let mut document = Document::default();
        let id = cube(&mut document, [2.0, 0.0, 0.0]);
        let hit = document
            .ray_query(ray([2.0, 0.0, 9.0], DOWN))
            .unwrap()
            .unwrap();
        apply(
            &mut document,
            Command::RotateObjects {
                objects: vec![id],
                axis: [1.0, 0.0, 0.0],
                angle: std::f32::consts::FRAC_PI_2,
                pivot: [2.0, 0.0, 0.0],
                around: Around::Pivot,
                axes: None,
                axes_of: None,
            },
        );
        // The top, one metre above the ground, now stands upright at y = -1.
        let corners = document.face_corners(id, hit.face).unwrap();
        assert_eq!(corners.len(), 4);
        for [x, y, z] in corners {
            assert!((x - 2.0).abs() - 0.5 < 1e-6 && (y + 1.0).abs() < 1e-6);
            assert!((z.abs() - 0.5).abs() < 1e-6);
        }
        assert!(document.face_corners(id, 99).unwrap().is_empty());
        assert!(document.face_corners(ObjectId(77), 0).is_err());
    }

    fn apply(document: &mut Document, command: Command) {
        command.apply(document).unwrap();
    }

    fn ray(origin: [f64; 3], direction: [f64; 3]) -> Ray {
        Ray { origin, direction }
    }

    /// Four parallel lines straight down through the corners of a rectangle.
    fn box_from_above(min: [f64; 2], max: [f64; 2]) -> [Ray; 4] {
        [
            [min[0], min[1]],
            [max[0], min[1]],
            [max[0], max[1]],
            [min[0], max[1]],
        ]
        .map(|[x, y]| ray([x, y, 100.0], DOWN))
    }

    #[test]
    fn the_nearest_object_is_hit() {
        let mut document = Document::default();
        let near = cube(&mut document, [0.0, 0.0, 5.0]);
        cube(&mut document, [0.0, 0.0, 0.0]);
        let hit = document
            .ray_query(ray([0.1, 0.2, 10.0], [0.0, 0.0, -3.0]))
            .unwrap()
            .unwrap();
        assert_eq!((hit.object, hit.point), (near, [0.1, 0.2, 6.0]));
        assert!((hit.distance - 4.0).abs() < 1e-12);

        // From inside and from behind faces count as well, but nothing behind the origin does.
        let inside = ray([0.0, 0.0, 5.5], [0.0, 0.0, 1.0]);
        assert_eq!(document.ray_query(inside).unwrap().unwrap().object, near);
        let away = ray([0.0, 0.0, 10.0], [0.0, 0.0, 1.0]);
        assert_eq!(document.ray_query(away).unwrap(), None);
    }

    #[test]
    fn turned_and_stretched_objects_are_hit_where_they_are_drawn() {
        let mut document = Document::default();
        let id = cube(&mut document, [0.0; 3]);
        // 4 m long, then a quarter turn: it lies along Y now.
        apply(
            &mut document,
            Command::SetTransform {
                object: id,
                transform: Transform {
                    position: [10.0, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.5_f32.sqrt(), 0.5_f32.sqrt()],
                    scale: [4.0, 1.0, 2.0],
                },
            },
        );
        let from_above = |x, y| document.ray_query(ray([x, y, 9.0], DOWN)).unwrap();
        let hit = from_above(10.0, 1.9).unwrap();
        assert!((hit.distance - 7.0).abs() < 1e-6);
        assert_eq!(from_above(11.9, 0.0), None);
    }

    #[test]
    fn no_ray_slips_through_the_edges_and_corners_of_a_closed_shape() {
        let mut document = Document::default();
        add(
            &mut document,
            Shape::Sphere {
                radius: 1.0,
                segments: 16,
                rings: 8,
            },
            [0.0; 3],
        );
        let points = {
            let id = *document.selection().first().unwrap();
            document.mesh_of(id).unwrap().points().to_vec()
        };
        let middle = [0.0, 0.0, 1.0];
        for (index, a) in points.iter().enumerate() {
            for b in points.iter().skip(index).step_by(7) {
                let target: [f64; 3] = std::array::from_fn(|axis| {
                    (f64::from(a[axis]) + f64::from(b[axis])) / 2.0 - middle[axis]
                });
                if target.iter().all(|value| value.abs() < 1e-3) {
                    continue;
                }
                let hit = document.ray_query(ray(middle, target)).unwrap();
                assert!(hit.is_some(), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn flat_objects_can_be_hit_but_not_edge_on() {
        let mut document = Document::default();
        let plane = add(
            &mut document,
            Shape::Plane {
                size: 1.0,
                segments: 2,
            },
            [0.0; 3],
        );
        let hit = document.ray_query(ray([0.1, 0.1, -3.0], [0.0, 0.0, 1.0]));
        assert_eq!(hit.unwrap().unwrap().object, plane);
        let edge_on = document.ray_query(ray([-3.0, 0.1, 0.0], [1.0, 0.0, 0.0]));
        assert_eq!(edge_on.unwrap(), None);
    }

    #[test]
    fn a_hole_in_an_outline_that_bends_inwards_is_not_hit() {
        // A "U" as one face, open towards +Y.
        let points = [
            [0.0, 0.0],
            [3.0, 0.0],
            [3.0, 3.0],
            [2.0, 3.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 3.0],
            [0.0, 3.0],
        ];
        let points = points.map(|[x, y]| [x, y, 0.0]).to_vec();
        let mesh = MeshData::new(points, vec![0, 8], (0..8).collect()).unwrap();
        let mut document = Document::default();
        let id = document.add_mesh_object("shape.plane", mesh, Transform::default());
        let hits = |x, y| {
            let hit = document.ray_query(ray([x, y, 5.0], DOWN)).unwrap();
            hit.is_some()
        };
        assert!(hits(0.5, 2.0) && hits(2.5, 2.0) && hits(1.5, 0.5));
        assert!(!hits(1.5, 2.0));

        // The same for a box: one in the opening touches nothing.
        let found = |min, max| document.box_query(box_from_above(min, max)).unwrap();
        assert_eq!(found([1.2, 1.5], [1.8, 2.5]), []);
        assert_eq!(found([1.2, 0.5], [1.8, 2.5]), [id]);
    }

    #[test]
    fn hidden_objects_and_useless_rays_give_nothing() {
        let mut document = Document::default();
        let id = cube(&mut document, [0.0; 3]);
        for direction in [[0.0; 3], [f64::NAN, 0.0, 1.0]] {
            assert_eq!(document.ray_query(ray([0.0; 3], direction)).unwrap(), None);
        }
        apply(
            &mut document,
            Command::SetVisible {
                objects: vec![id],
                visible: false,
            },
        );
        let from_above = ray([0.0, 0.0, 5.0], DOWN);
        assert_eq!(document.ray_query(from_above).unwrap(), None);
        let around = box_from_above([-1.0, -1.0], [1.0, 1.0]);
        assert_eq!(document.box_query(around).unwrap(), []);
    }

    #[test]
    fn a_box_finds_everything_it_touches() {
        let mut document = Document::default();
        let left = cube(&mut document, [0.0; 3]);
        let below = cube(&mut document, [0.0, 0.0, -5.0]);
        let right = cube(&mut document, [3.0, 0.0, 0.0]);
        let found = |min, max| document.box_query(box_from_above(min, max)).unwrap();
        assert_eq!(found([-1.0, -1.0], [4.0, 1.0]), [left, below, right]);
        // Only a corner of it, and only the inside of one face.
        assert_eq!(found([3.4, 0.4], [9.0, 9.0]), [right]);
        assert_eq!(found([2.9, -0.1], [3.1, 0.1]), [right]);
        assert_eq!(found([1.0, -1.0], [2.0, 1.0]), []);
        // Clockwise corners are as good as counter-clockwise ones.
        let mut corners = box_from_above([2.9, -0.1], [3.1, 0.1]);
        corners.reverse();
        assert_eq!(document.box_query(corners).unwrap(), [right]);
        // No area, no objects.
        assert_eq!(found([0.0, 0.0], [0.0, 0.0]), []);
    }

    #[test]
    fn a_box_in_perspective_looks_only_ahead() {
        let mut document = Document::default();
        let ahead = cube(&mut document, [0.0, 10.0, 0.0]);
        cube(&mut document, [0.0, -10.0, 0.0]);
        let corners = [[-0.2, -0.2], [0.2, -0.2], [0.2, 0.2], [-0.2, 0.2]]
            .map(|[x, z]| ray([0.0, 0.0, 0.5], [x, 1.0, z]));
        assert_eq!(document.box_query(corners).unwrap(), [ahead]);
    }
}
