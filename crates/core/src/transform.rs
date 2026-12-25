//! Where an object stands, how it is turned and how much it is stretched.

use glam::{DVec3, EulerRot, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::mesh::Bounds;

/// Farthest allowed place in metres. Beyond it `f32` steps get larger than 6 cm.
const MAX_DISTANCE: f32 = 1e6;
const MIN_SCALE: f32 = 1e-6;
const MAX_SCALE: f32 = 1e6;

/// Applied in the order scale, rotation, position.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Transform {
    /// Metres.
    pub position: [f32; 3],
    /// Unit quaternion as x, y, z, w.
    pub rotation: [f32; 4],
    /// Along the object's own axes, always positive.
    pub scale: [f32; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        }
    }
}

impl Transform {
    pub fn at(position: [f32; 3]) -> Self {
        Self {
            position,
            ..Self::default()
        }
    }

    /// Brings the rotation to unit length and refuses values that would make the object vanish
    /// or lose its shape.
    pub fn checked(self) -> Result<Self, CoreError> {
        let rotation = Quat::from_array(self.rotation);
        let position_fits = self
            .position
            .iter()
            .all(|value| value.abs() <= MAX_DISTANCE);
        let scale_fits = self
            .scale
            .iter()
            .all(|value| (MIN_SCALE..=MAX_SCALE).contains(value));
        // Comparisons with NaN are false, so it is refused here too.
        let rotation_fits = (1e-6..=1e6).contains(&rotation.length());
        if !(position_fits && scale_fits && rotation_fits) {
            return Err(CoreError::ObjectOutOfRange);
        }
        Ok(Self {
            rotation: rotation.normalize().to_array(),
            ..self
        })
    }

    /// For a rotation that is not meant to change: what is opened must equal what was saved, and
    /// copies that only stand somewhere else must still be turned alike to the last digit. One
    /// that has unit length keeps every bit; bringing it to unit length once more can change it.
    pub(crate) fn restored(self) -> Result<Self, CoreError> {
        let checked = self.checked()?;
        let is_unit = self
            .rotation
            .iter()
            .zip(checked.rotation)
            .all(|(given, unit)| (given - unit).abs() <= 1e-6);
        Ok(if is_unit { self } else { checked })
    }

    /// Around the X, then the Y, then the Z axis of the world, like Blender's "XYZ Euler".
    pub fn with_degrees(self, degrees: [f32; 3]) -> Result<Self, CoreError> {
        let [x, y, z] = degrees.map(f32::to_radians);
        let rotation = Quat::from_euler(EulerRot::ZYX, z, y, x);
        Self {
            rotation: rotation.to_array(),
            ..self
        }
        .checked()
    }

    /// The opposite of [`with_degrees`], each between -180 and 180. Several triples can mean the
    /// same rotation; this is one of them.
    ///
    /// [`with_degrees`]: Transform::with_degrees
    pub fn degrees(&self) -> [f32; 3] {
        let (z, y, x) = Quat::from_array(self.rotation).to_euler(EulerRot::ZYX);
        // Adding 0 turns -0 into 0.
        [x, y, z].map(|angle| angle.to_degrees() + 0.0)
    }

    pub fn moved(self, offset: [f32; 3]) -> Result<Self, CoreError> {
        let position = Vec3::from(self.position) + Vec3::from(offset);
        Self {
            position: position.into(),
            ..self
        }
        .restored()
    }

    /// Turns around a line through `pivot`; `angle` in radians, counter-clockwise when looking
    /// against the axis.
    pub fn rotated(self, axis: [f32; 3], angle: f32, pivot: [f32; 3]) -> Result<Self, CoreError> {
        let axis = Vec3::from(axis)
            .try_normalize()
            .ok_or(CoreError::ObjectOutOfRange)?;
        let turn = Quat::from_axis_angle(axis, angle);
        let pivot = Vec3::from(pivot);
        Self {
            position: (pivot + turn * (Vec3::from(self.position) - pivot)).into(),
            rotation: (turn * Quat::from_array(self.rotation)).to_array(),
            ..self
        }
        .checked()
    }

    /// Stretches along the object's own axes, so that turned objects keep their right angles.
    /// `pivot` stays where it is.
    pub fn resized(self, factor: [f32; 3], pivot: [f32; 3]) -> Result<Self, CoreError> {
        let (factor, pivot) = (Vec3::from(factor), Vec3::from(pivot));
        let rotation = Quat::from_array(self.rotation);
        let from_pivot = rotation.inverse() * (Vec3::from(self.position) - pivot);
        Self {
            position: (pivot + rotation * (factor * from_pivot)).into(),
            scale: (factor * Vec3::from(self.scale)).into(),
            ..self
        }
        .restored()
    }

    /// Stretches along other axes than its own, given as a rotation. It keeps its right angles:
    /// its own axes stay where they are and grow by as much as a line along them would.
    pub(crate) fn stretched(
        self,
        factor: [f32; 3],
        pivot: [f32; 3],
        axes: [f32; 4],
    ) -> Result<Self, CoreError> {
        if !factor.iter().all(|&factor| factor > 0.0) {
            return Err(CoreError::ObjectOutOfRange);
        }
        let factor = Vec3::from(factor).as_dvec3();
        let pivot = Vec3::from(pivot).as_dvec3();
        let axes = Quat::from_array(axes).as_dquat().normalize();
        let own = Quat::from_array(self.rotation).as_dquat().normalize();
        let stretch = |way: DVec3| axes * (factor * (axes.inverse() * way));
        let position = pivot + stretch(Vec3::from(self.position).as_dvec3() - pivot);
        let grown = DVec3::AXES.map(|axis| stretch(own * axis).length());
        let scale = Vec3::from(self.scale).as_dvec3() * DVec3::from(grown);
        Self {
            position: position.as_vec3().into(),
            scale: scale.as_vec3().into(),
            ..self
        }
        .restored()
    }

    /// What becomes of something that is attached to an object, when that object goes from one
    /// transform to another. It stretches along its own axes, like in [`resized`].
    ///
    /// [`resized`]: Transform::resized
    pub(crate) fn carried(self, from: Self, to: Self) -> Result<Self, CoreError> {
        let mut carried = self;
        if from.scale != to.scale {
            let factor = Vec3::from(to.scale) / Vec3::from(from.scale);
            carried = carried.resized(factor.into(), from.position)?;
        }
        if from.rotation != to.rotation {
            let turn = Quat::from_array(to.rotation) * Quat::from_array(from.rotation).inverse();
            let pivot = Vec3::from(from.position);
            let position = pivot + turn * (Vec3::from(carried.position) - pivot);
            carried.position = position.into();
            carried.rotation = (turn * Quat::from_array(carried.rotation)).to_array();
        }
        let offset = Vec3::from(to.position) - Vec3::from(from.position);
        carried.moved(offset.into())
    }

    pub fn apply(&self, point: [f32; 3]) -> [f32; 3] {
        let stretched = Vec3::from(self.scale) * Vec3::from(point);
        (Vec3::from(self.position) + Quat::from_array(self.rotation) * stretched).into()
    }

    /// Box around the turned box: exact for objects that are not turned, otherwise somewhat
    /// larger than the object.
    pub fn apply_to_bounds(&self, bounds: Bounds) -> Bounds {
        let corner = |index: usize| {
            self.apply(std::array::from_fn(|axis| {
                if index >> axis & 1 == 0 {
                    bounds.min[axis]
                } else {
                    bounds.max[axis]
                }
            }))
        };
        (1..8).fold(Bounds::around(corner(0)), |all, index| {
            all.including(corner(index))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    const Z: [f32; 3] = [0.0, 0.0, 1.0];

    fn assert_near(actual: [f32; 3], expected: [f32; 3]) {
        let near = actual
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 1e-5);
        assert!(near, "{actual:?} is not {expected:?}");
    }

    #[test]
    fn turning_goes_counter_clockwise_around_the_pivot() {
        let turned = Transform::at([2.0, 0.0, 0.0])
            .rotated(Z, FRAC_PI_2, [1.0, 0.0, 0.0])
            .unwrap();
        assert_near(turned.position, [1.0, 1.0, 0.0]);
        assert_near(turned.apply([1.0, 0.0, 0.0]), [1.0, 2.0, 0.0]);
    }

    #[test]
    fn four_quarter_turns_lead_back() {
        let start = Transform::at([3.0, -2.0, 1.0]);
        let mut turned = start;
        for _ in 0..4 {
            turned = turned
                .rotated([1.0, 2.0, 3.0], FRAC_PI_2, [1.0; 3])
                .unwrap();
        }
        assert_near(turned.apply([1.0, 2.0, 3.0]), start.apply([1.0, 2.0, 3.0]));
    }

    #[test]
    fn resizing_keeps_the_pivot_in_place_even_when_turned() {
        let turned = Transform::at([1.0, 2.0, 0.0])
            .rotated(Z, 0.7, [0.0; 3])
            .unwrap();
        let local = [0.5, -0.5, 1.0];
        let pivot = turned.apply(local);
        let resized = turned.resized([2.0, 3.0, 0.5], pivot).unwrap();
        assert_near(resized.apply(local), pivot);
        assert_eq!(resized.scale, [2.0, 3.0, 0.5]);
    }

    #[test]
    fn a_rotation_that_nobody_changes_keeps_every_bit() {
        for degrees in 1_u8..180 {
            let angle = f32::from(degrees).to_radians();
            let turned = Transform::default().rotated([1.0, 2.0, 3.0], angle, [0.0; 3]);
            let turned = turned.unwrap();
            let axes = Transform::default().rotation;
            let changed = [
                turned.moved([2.0, 0.0, 0.0]),
                turned.resized([2.0, 1.0, 0.5], [1.0; 3]),
                turned.stretched([2.0, 1.0, 0.5], [1.0; 3], axes),
            ];
            for changed in changed {
                assert_eq!(changed.unwrap().rotation, turned.rotation, "{degrees}");
            }
        }
    }

    #[test]
    fn bounds_follow_the_object() {
        let bounds = Bounds {
            min: [-1.0, -2.0, 0.0],
            max: [1.0, 2.0, 1.0],
        };
        let turned = Transform::at([10.0, 0.0, 0.0])
            .rotated(Z, FRAC_PI_2, [10.0, 0.0, 0.0])
            .unwrap()
            .apply_to_bounds(bounds);
        assert_near(turned.min, [8.0, -1.0, 0.0]);
        assert_near(turned.max, [12.0, 1.0, 1.0]);
    }

    #[test]
    fn impossible_values_are_refused() {
        let start = Transform::default();
        let refused = [
            start.moved([f32::NAN, 0.0, 0.0]),
            start.moved([1e7, 0.0, 0.0]),
            start.resized([0.0, 1.0, 1.0], [0.0; 3]),
            start.resized([-1.0, 1.0, 1.0], [0.0; 3]),
            start.resized([f32::INFINITY, 1.0, 1.0], [0.0; 3]),
            start.rotated([0.0; 3], 1.0, [0.0; 3]),
            start.rotated(Z, f32::NAN, [0.0; 3]),
            Transform {
                rotation: [0.0; 4],
                ..start
            }
            .checked(),
        ];
        for result in refused {
            assert_eq!(result, Err(CoreError::ObjectOutOfRange));
        }
    }

    #[test]
    fn degrees_turn_around_x_then_y_then_z() {
        let turned = Transform::default()
            .with_degrees([90.0, 0.0, 90.0])
            .unwrap();
        // X first: up goes to the back. Then Z: the back goes to the left.
        assert_near(turned.apply(Z), [1.0, 0.0, 0.0]);
        assert_near(turned.degrees(), [90.0, 0.0, 90.0]);
        for degrees in [[10.0, 20.0, 30.0], [-170.0, 80.0, 179.0], [0.0, -45.0, 0.0]] {
            let transform = Transform::default().with_degrees(degrees).unwrap();
            for (shown, given) in transform.degrees().into_iter().zip(degrees) {
                assert!((shown - given).abs() < 1e-3, "{degrees:?} gives {shown}");
            }
        }
        // Looking straight along an axis many triples mean the same; any of them must turn the
        // object in the same way.
        let steep = Transform::default()
            .with_degrees([30.0, 90.0, 20.0])
            .unwrap();
        let again = Transform::default().with_degrees(steep.degrees()).unwrap();
        for point in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], Z] {
            assert_near(again.apply(point), steep.apply(point));
        }
        assert!(
            Transform::default()
                .with_degrees([f32::NAN, 0.0, 0.0])
                .is_err()
        );
    }
}
