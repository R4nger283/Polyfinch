//! Between the object's own space and the world: directions and lengths mean what the user sees,
//! also when the object is stretched. In `f64`, so that small steps far out are not lost.

use glam::{DQuat, DVec3, Quat, Vec3};

use crate::transform::Transform;

#[derive(Clone, Copy)]
pub(crate) struct Space {
    position: DVec3,
    rotation: DQuat,
    scale: DVec3,
}

impl Space {
    pub fn of(transform: Transform) -> Self {
        Self {
            position: Vec3::from(transform.position).as_dvec3(),
            rotation: Quat::from_array(transform.rotation).as_dquat().normalize(),
            scale: Vec3::from(transform.scale).as_dvec3(),
        }
    }

    pub fn to_world(self, point: [f32; 3]) -> DVec3 {
        self.to_world_exact(exact(point))
    }

    pub fn to_world_exact(self, point: DVec3) -> DVec3 {
        self.position + self.rotation * (self.scale * point)
    }

    pub fn to_local(self, point: DVec3) -> [f32; 3] {
        self.to_local_exact(point).as_vec3().into()
    }

    pub fn to_local_exact(self, point: DVec3) -> DVec3 {
        self.shift(point - self.position)
    }

    /// As large as it is in the world, but not turned.
    pub fn stretched(self, way: DVec3) -> DVec3 {
        self.scale * way
    }

    /// A way in the world as a way in the object's own space.
    pub fn shift(self, way: DVec3) -> DVec3 {
        self.rotation.inverse() * way / self.scale
    }

    /// The other way around.
    pub fn shift_out(self, way: DVec3) -> DVec3 {
        self.rotation * (self.scale * way)
    }

    /// The point after moving it by a way in the world. Keeps every digit of the numbers that do
    /// not change.
    pub fn moved(self, point: [f32; 3], way: DVec3) -> [f32; 3] {
        (exact(point) + self.shift(way)).as_vec3().into()
    }
}

pub(crate) fn exact(point: [f32; 3]) -> DVec3 {
    Vec3::from(point).as_dvec3()
}

/// Points at the viewer who sees the corners run counter-clockwise; twice the area long
/// (Newell's method).
pub(crate) fn area_normal(corners: &[DVec3]) -> DVec3 {
    let Some(&origin) = corners.first() else {
        return DVec3::ZERO;
    };
    let next = corners.iter().cycle().skip(1);
    let pairs = corners.iter().zip(next);
    pairs.map(|(&a, &b)| (a - origin).cross(b - origin)).sum()
}

/// The same, but zero for a face without an area: what is left of it then are rounding errors,
/// which point anywhere. They grow with the distance from `origin`.
pub(crate) fn clear_normal(corners: &[DVec3], origin: DVec3) -> DVec3 {
    let normal = area_normal(corners);
    let longest = |lengths: &mut dyn Iterator<Item = f64>| lengths.fold(0.0, f64::max);
    let width = longest(&mut corners.iter().map(|place| place.distance(corners[0])));
    let away = longest(&mut corners.iter().map(|place| place.distance(origin)));
    match normal.length() > width * (width + away) * 1e-6 {
        true => normal,
        false => DVec3::ZERO,
    }
}

/// Without anything else to go by, a surface faces up, or to the front if it stands upright.
pub(crate) fn shows_front(normal: DVec3) -> bool {
    let normal = normal.normalize_or_zero();
    let looks = [normal.z, -normal.y, normal.x].into_iter();
    looks.into_iter().find(|side| side.abs() > 1e-6) > Some(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_in_the_world_is_that_long_in_a_stretched_object() {
        let transform = Transform {
            position: [3.0, -1.0, 2.0],
            scale: [2.0, 0.5, 4.0],
            ..Transform::default()
        };
        let transform = transform.with_degrees([20.0, 40.0, 75.0]).unwrap();
        let space = Space::of(transform);
        let point = [0.25, 1.5, -0.75];
        let way = DVec3::new(0.1, 0.2, -0.3);
        let moved = space.to_world(space.moved(point, way));
        assert!((moved - space.to_world(point)).abs_diff_eq(way, 1e-6));
        let there = Vec3::from(transform.apply(point)).as_dvec3();
        assert!(space.to_world(point).abs_diff_eq(there, 1e-5));
        let back = space.to_local(space.to_world(point));
        assert!(exact(back).abs_diff_eq(exact(point), 1e-6));
    }

    #[test]
    fn the_normal_is_twice_the_area() {
        let square = [[0.0, 0.0], [2.0, 0.0], [2.0, 3.0], [0.0, 3.0]];
        let square = square.map(|[x, y]| DVec3::new(x, y, 7.0));
        assert_eq!(area_normal(&square), DVec3::new(0.0, 0.0, 12.0));
        assert_eq!(area_normal(&[]), DVec3::ZERO);
    }
}
