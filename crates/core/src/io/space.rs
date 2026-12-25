//! The only place where axes and units change. Inside the core Z points up, a model faces -Y and
//! lengths are metres; files see the world in other ways.

use glam::{DMat3, DQuat, DVec3};
use serde::{Deserialize, Serialize};

use crate::io::problem::ImportError;
use crate::transform::Transform;

/// What the number 1 means in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Unit {
    Millimetre,
    Centimetre,
    Metre,
    Inch,
}

impl Unit {
    fn metres(self) -> f64 {
        match self {
            Self::Millimetre => 0.001,
            Self::Centimetre => 0.01,
            Self::Metre => 1.0,
            Self::Inch => 0.0254,
        }
    }
}

/// Which axis of a file points up. With Y up a model faces +Z, with Z up it faces -Y.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum UpAxis {
    Y,
    Z,
}

/// Translates between the core and one file. Both sides are right-handed, so faces keep their
/// winding.
#[derive(Debug, Clone, Copy)]
pub(super) struct Space {
    /// Turns a direction of the core into the same direction of the file.
    turn: DMat3,
    metres: f64,
}

impl Space {
    pub fn new(unit: Unit, up: UpAxis) -> Self {
        let turn = match up {
            UpAxis::Y => DMat3::from_cols(DVec3::X, DVec3::NEG_Z, DVec3::Y),
            UpAxis::Z => DMat3::IDENTITY,
        };
        let metres = unit.metres();
        Self { turn, metres }
    }

    pub fn point_to_file(&self, point: DVec3) -> DVec3 {
        self.turn * point / self.metres
    }

    pub fn point_from_file(&self, point: DVec3) -> DVec3 {
        self.turn.transpose() * point * self.metres
    }

    /// For vectors without a length unit, such as normals.
    pub fn direction_to_file(&self, direction: DVec3) -> DVec3 {
        self.turn * direction
    }

    /// Position, rotation (x, y, z, w) and scale of the same object as the file sees it.
    pub fn transform_to_file(&self, transform: &Transform) -> (DVec3, DQuat, DVec3) {
        let rotation = DQuat::from_array(transform.rotation.map(f64::from)).normalize();
        // Turning the axes turns the axis of a rotation and swaps the factors of a scale.
        let axis = self.turn * rotation.xyz();
        (
            self.point_to_file(to_f64(transform.position)),
            DQuat::from_xyzw(axis.x, axis.y, axis.z, rotation.w),
            (self.turn * to_f64(transform.scale)).abs(),
        )
    }

    /// The same for a map `point -> linear * point + position` of the file.
    pub fn affine_from_file(&self, linear: DMat3, position: DVec3) -> (DMat3, DVec3) {
        (
            self.turn.transpose() * linear * self.turn,
            self.point_from_file(position),
        )
    }
}

pub(super) fn to_f64(values: [f32; 3]) -> DVec3 {
    DVec3::from_array(values.map(f64::from))
}

/// Adding 0 turns -0 into 0, which looks better in text and compares equal bit by bit.
pub(super) fn to_f32(values: DVec3) -> [f32; 3] {
    values.to_array().map(|value| value as f32 + 0.0)
}

/// Where the points of an object are in the scene, computed in `f64`.
pub(super) fn placing(transform: &Transform) -> impl Fn([f32; 3]) -> DVec3 {
    let rotation = DQuat::from_array(transform.rotation.map(f64::from)).normalize();
    let (scale, position) = (to_f64(transform.scale), to_f64(transform.position));
    move |point| position + rotation * (scale * to_f64(point))
}

/// The part of a placement that a [`Transform`] cannot hold and the geometry has to take over.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Rest {
    Nothing,
    /// Mirrored along the object's own X axis.
    Mirrored,
    Everything(DMat3),
}

impl Rest {
    pub fn matrix(&self) -> Option<DMat3> {
        match *self {
            Self::Nothing => None,
            Self::Mirrored => Some(MIRROR),
            Self::Everything(linear) => Some(linear),
        }
    }
}

const MIRROR: DMat3 = DMat3::from_diagonal(DVec3::new(-1.0, 1.0, 1.0));

/// How far from a right angle axes may be, as a cosine: 10 micrometres on a metre.
const SKEW_TOLERANCE: f64 = 1e-5;

/// Splits `point -> linear * point + position` into a valid transform and what is left over.
/// Files may mirror, skew or flatten an object; a [`Transform`] only turns and stretches.
pub(super) fn split(linear: DMat3, position: DVec3) -> Result<(Transform, Rest), ImportError> {
    let is_mirrored = linear.determinant() < 0.0;
    let upright = if is_mirrored { linear * MIRROR } else { linear };
    let axes = [upright.x_axis, upright.y_axis, upright.z_axis];
    let lengths = axes.map(DVec3::length);
    let [x, y, z] = [0, 1, 2].map(|axis| axes[axis] / lengths[axis]);
    // Comparisons with NaN are false: an axis of length 0 counts as skewed.
    let is_straight = [x.dot(y), y.dot(z), z.dot(x)]
        .iter()
        .all(|cosine| cosine.abs() <= SKEW_TOLERANCE);

    let position = position.to_array().map(|value| value as f32 + 0.0);
    if is_straight {
        let rotation = DQuat::from_mat3(&DMat3::from_cols(x, y, z)).normalize();
        let whole = Transform {
            position,
            rotation: rotation.to_array().map(|value| value as f32),
            scale: lengths.map(|length| length as f32),
        };
        if let Ok(transform) = whole.checked() {
            let rest = if is_mirrored {
                Rest::Mirrored
            } else {
                Rest::Nothing
            };
            return Ok((transform, rest));
        }
    }
    let transform = Transform::at(position)
        .checked()
        .map_err(|_| ImportError::size_out_of_range())?;
    Ok((transform, Rest::Everything(linear)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRONT: DVec3 = DVec3::NEG_Y;

    fn near(a: DVec3, b: DVec3) -> bool {
        (a - b).length() < 1e-6
    }

    #[test]
    fn up_and_front_go_where_the_file_expects_them() {
        let space = Space::new(Unit::Metre, UpAxis::Y);
        assert_eq!(space.point_to_file(DVec3::Z), DVec3::Y);
        assert_eq!(space.point_to_file(FRONT), DVec3::Z);
        assert_eq!(space.point_to_file(DVec3::X), DVec3::X);
        let space = Space::new(Unit::Millimetre, UpAxis::Z);
        assert_eq!(
            space.point_to_file(DVec3::new(0.02, -1.0, 0.5)),
            [20.0, -1000.0, 500.0].into()
        );
    }

    #[test]
    fn every_unit_and_axis_leads_back() {
        for unit in [Unit::Millimetre, Unit::Centimetre, Unit::Metre, Unit::Inch] {
            for up in [UpAxis::Y, UpAxis::Z] {
                let space = Space::new(unit, up);
                // What an f32 can tell apart must survive the way there and back.
                for value in [0.1_f32, 1.0, 0.025_4, 123.456, 1e-6, 1e6] {
                    let point = [value, -value, value / 3.0];
                    let file = to_f32(space.point_to_file(to_f64(point)));
                    let back = to_f32(space.point_from_file(to_f64(file)));
                    for (back, original) in back.iter().zip(point) {
                        assert!((back - original).abs() <= original.abs() * 2.0 * f32::EPSILON);
                    }
                }
            }
        }
    }

    #[test]
    fn a_transform_means_the_same_in_the_file() {
        let transform = Transform::at([1.0, 2.0, 3.0])
            .with_degrees([20.0, -50.0, 110.0])
            .and_then(|turned| turned.resized([2.0, 3.0, 0.5], [1.0, 2.0, 3.0]))
            .unwrap();
        let space = Space::new(Unit::Centimetre, UpAxis::Y);
        let (position, rotation, scale) = space.transform_to_file(&transform);
        let point = [0.3, -0.7, 1.1];
        let expected = space.point_to_file(placing(&transform)(point));
        let own = space.point_to_file(to_f64(point));
        let actual = position + rotation * (scale * own);
        assert!((actual - expected).length() < 1e-3, "{actual} {expected}");

        let linear = DMat3::from_quat(rotation) * DMat3::from_diagonal(scale);
        let (linear, position) = space.affine_from_file(linear, position);
        let (back, rest) = split(linear, position).unwrap();
        assert_eq!(rest, Rest::Nothing);
        assert!(near(placing(&back)(point), placing(&transform)(point)));
    }

    #[test]
    fn what_a_transform_cannot_hold_is_left_over() {
        let turn = DMat3::from_quat(DQuat::from_rotation_y(0.4));
        let stretch = DMat3::from_diagonal(DVec3::new(2.0, 1.0, 1.0));
        let point = [0.2, 0.5, -0.9];
        for (linear, is_mirrored) in [
            (
                turn * DMat3::from_diagonal(DVec3::new(1.0, -2.0, 1.0)),
                true,
            ),
            // A stretched parent of a turned child.
            (stretch * turn, false),
            // Flattened.
            (DMat3::from_diagonal(DVec3::new(1.0, 1.0, 0.0)), false),
        ] {
            let (transform, rest) = split(linear, DVec3::X).unwrap();
            assert_eq!(rest == Rest::Mirrored, is_mirrored);
            assert!(transform.scale.iter().all(|&factor| factor > 0.0));
            let own = rest.matrix().unwrap() * to_f64(point);
            let placed = placing(&transform)(to_f32(own));
            assert!(near(placed, linear * to_f64(point) + DVec3::X));
        }
        assert!(split(DMat3::IDENTITY, DVec3::splat(1e9)).is_err());
        assert!(split(DMat3::IDENTITY, DVec3::splat(f64::NAN)).is_err());
    }
}
