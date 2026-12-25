//! What lies around one line of sight. While the pointer moves this is asked for in every frame,
//! so only the few faces and edges that come near the line are looked at closely.

use std::cell::OnceCell;

use glam::DVec3;

use super::sight::{Sight, line_to_eye, nearest_to_line, touching};
use super::space::{Space, exact};
use crate::mesh::{MeshData, sides};
use crate::picking::{Line, Ray, face_distance};

/// `reach` as in `Document::element_query`.
pub(super) struct Beam<'a> {
    mesh: &'a MeshData,
    space: Space,
    sight: Sight,
    origin: DVec3,
    /// Of length 1.
    direction: DVec3,
    reach: f64,
    /// For every point on which of the four sides of the beam it lies outside, one bit each. What
    /// lies completely outside on one side cannot come near the line.
    outside: Vec<u8>,
    faces: OnceCell<Vec<u32>>,
    /// Faces nearer to a place than this touch it.
    touching: f64,
}

/// Something near the line: its points in rising order (a single one twice), and the place on it.
type Found = ([u32; 2], DVec3);

impl<'a> Beam<'a> {
    /// `None` if the ray has no direction.
    pub fn new(
        mesh: &'a MeshData,
        space: Space,
        ray: Ray,
        reach: f64,
        sight: Sight,
    ) -> Option<Self> {
        let origin = DVec3::from(ray.origin);
        let direction = DVec3::from(ray.direction).try_normalize()?;
        let (right, up) = direction.any_orthonormal_pair();
        // A little more, so that rounding does not cut off what lies right at the border.
        let wide = reach.max(0.0) * 1.001;
        let outside = |&point: &[f32; 3]| {
            let way = space.to_world(point) - origin;
            let width = match sight.eye {
                Some(_) => wide * way.dot(direction),
                None => wide,
            };
            let (x, y) = (way.dot(right), way.dot(up));
            let sides = [x > width, x < -width, y > width, y < -width];
            sides
                .into_iter()
                .fold(0, |bits, is_out| bits << 1 | u8::from(is_out))
        };
        Some(Self {
            outside: mesh.points().iter().map(outside).collect(),
            faces: OnceCell::new(),
            touching: touching(mesh),
            mesh,
            space,
            sight,
            origin,
            direction,
            reach,
        })
    }

    /// The nearest point of those that can be seen.
    pub fn point(&self) -> Option<(u32, DVec3)> {
        let near = (0..)
            .zip(&self.outside)
            .filter(|&(_, &outside)| outside == 0);
        let near = near.map(|(point, _)| ([point, point], self.place(point)));
        self.front(near).map(|([point, _], place)| (point, place))
    }

    /// The nearest edge, and the place on it that comes nearest to the line.
    pub fn edge(&self) -> Option<Found> {
        let loose = self.mesh.loose_edges().iter().copied();
        let all = self.mesh.faces().flat_map(sides).chain(loose);
        let near = all.filter(|side| self.reaches_in(side));
        let mut near: Vec<_> = near.map(|[a, b]| [a.min(b), a.max(b)]).collect();
        near.sort_unstable();
        near.dedup();
        self.front(near.into_iter().map(|ends| {
            let [a, b] = ends.map(|end| self.place(end));
            (ends, nearest_to_line(a, b, self.origin, self.direction))
        }))
    }

    /// The first face that the line itself meets.
    pub fn face(&self) -> Option<(u32, DVec3)> {
        let line = Line {
            origin: self.space.to_local_exact(self.origin),
            direction: self.space.shift(self.direction),
        };
        let met = self.met_by(&line).filter(|&(_, distance)| distance > 0.0);
        let (face, distance) = met.min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))?;
        Some((face, self.origin + self.direction * distance))
    }

    fn place(&self, point: u32) -> DVec3 {
        self.space.to_world(self.mesh.points()[point as usize])
    }

    fn reaches_in(&self, points: &[u32]) -> bool {
        let outside = points.iter().map(|&point| self.outside[point as usize]);
        outside.fold(u8::MAX, |all, one| all & one) == 0
    }

    fn front(&self, places: impl Iterator<Item = Found>) -> Option<Found> {
        // How far from the line and how far along it, both seen from the eye.
        let measured = places.filter_map(|(points, place)| {
            let along = (place - self.origin).dot(self.direction);
            let aside = (place - self.origin).reject_from_normalized(self.direction);
            let aside = match self.sight.eye {
                Some(_) => aside.length() / along,
                None => aside.length(),
            };
            (along > 0.0 && aside <= self.reach).then_some((aside, along, points, place))
        });
        let mut near: Vec<_> = measured.collect();
        // Of those that are practically at the same place on the screen, the front one.
        let step = |aside: f64| (aside / self.reach * 8.0).floor();
        near.sort_by(|a, b| {
            let first = step(a.0).total_cmp(&step(b.0));
            first.then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2))
        });
        let mut near = near
            .into_iter()
            .map(|(_, _, points, place)| (points, place));
        near.find(|&(points, place)| self.shows(points, place))
    }

    /// Looks from the place to the eye. The faces to which the element belongs do not hide it.
    fn shows(&self, own: [u32; 2], place: DVec3) -> bool {
        if self.sight.through {
            return true;
        }
        let (line, range) = line_to_eye(self.space, self.sight, place, self.touching);
        let is_own = |face: u32| {
            let points = self.mesh.face(face as usize).unwrap_or_default();
            own.iter().all(|point| points.contains(point))
        };
        let mut hiding = self.met_by(&line);
        !hiding.any(|(face, distance)| range.contains(&distance) && !is_own(face))
    }

    /// The faces that a line within the beam meets, and how far along it.
    fn met_by(&self, line: &Line) -> impl Iterator<Item = (u32, f64)> + '_ {
        let (origin, direction) = (line.origin, line.direction);
        let across = direction.normalize_or(DVec3::Z).any_orthonormal_pair();
        let mut corners = vec![];
        self.faces().iter().filter_map(move |&face| {
            let points = self.mesh.face(face as usize)?.iter();
            corners.clear();
            corners.extend(points.map(|&it| exact(self.mesh.points()[it as usize]) - origin));
            Some((face, face_distance(&corners, direction, across)?))
        })
    }

    fn faces(&self) -> &[u32] {
        self.faces.get_or_init(|| {
            // If the eye is not where the beam begins, any face may stand between it and a place.
            let is_along = match self.sight.eye {
                Some(eye) => DVec3::from(eye) == self.origin,
                None => {
                    let look = DVec3::from(self.sight.direction).normalize_or_zero();
                    look.distance(self.direction) < 1e-9
                }
            };
            let all = (0..).zip(self.mesh.faces());
            let near = all.filter(|(_, points)| !is_along || self.reaches_in(points));
            near.map(|(face, _)| face).collect()
        })
    }
}
