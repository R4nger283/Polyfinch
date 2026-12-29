//! Effects: steps that are calculated on top of the geometry of an object and never change it.
//! The user edits the source, sees the result, and can change or remove every step at any time.
//!
//! Each kind is a pure function from a mesh to a mesh, except for the one that needs another object
//! as well. It must cope with every valid mesh, also with an empty one, with open edges, loose
//! edges and edges between more than two faces. After all of them the holes are cut that the
//! object has in its group (`cutting.rs`). The results are kept and handed out by `evaluate.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use glam::{DMat3, DVec3};
use serde::{Deserialize, Serialize};

use crate::arrange::Axis;
use crate::document::{Document, MeshId, Object, ObjectId};
use crate::edit::{self, AxisSide, Combining, Flaw, Other, combine_bodies};
use crate::error::CoreError;
use crate::material::Palette;
use crate::mesh::{Bounds, MeshData};
use crate::shapes::SIZE_RANGE;
use crate::transform::Transform;

mod copies;
mod deform;
mod simplify;
mod smooth_surface;
mod thicken;

use copies::{Way, copies, size_of};
use deform::{bend, swapped_axes, taper, twist};
use simplify::simplify;
use smooth_surface::{MAX_LEVEL, smooth_surface};
use thicken::thicken;

/// For one object. Nobody needs as many, and each one costs time with every change.
pub(crate) const MAX_MODIFIERS: usize = 32;

/// Of a result: faces, points and loose edges each. More would only fill the memory. A few
/// mirrors in a row are enough to get there.
pub(crate) const MAX_PARTS: usize = 4_000_000;
/// Corners of all faces.
const MAX_CORNERS: usize = 4 * MAX_PARTS;

/// An effect with its values. Lengths are in metres in the object's own measure, before it is
/// stretched by its scale.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Modifier {
    /// Makes both sides of the object the same: one of them is replaced by the mirror image of
    /// the other one, and the two are joined in the middle. An object that lies on one side only
    /// gets a mirrored twin.
    Mirror {
        /// The object's own axis that runs from one side to the other.
        #[serde(default = "Axis::x")]
        #[cfg_attr(test, ts(optional, as = "Option<Axis>"))]
        axis: Axis,
        /// The side that stays, if the mirror cuts through the object.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<AxisSide>"))]
        keep: AxisSide,
        /// Where the mirror stands on that axis, from the origin of the object. 0 if it is left
        /// out.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        offset: f32,
    },
    /// Copies of the object in a straight row. The first one is the object itself.
    Repeat {
        /// How many there are in all, from 1 to 10000. 3 if it is left out.
        #[serde(default = "in_a_row")]
        #[cfg_attr(test, ts(optional, as = "Option<u32>"))]
        count: u32,
        /// On which side of the object the next copy stands. They touch as long as there is no
        /// gap, however large the object becomes.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<Beside>"))]
        beside: Beside,
        /// How much further away each copy is than the one before, along the object's own X, Y
        /// and Z axis. Negative numbers lead the other way. 0 if it is left out.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<[f32; 3]>"))]
        gap: [f32; 3],
        /// Whether copies that touch become one body: points in the same place are joined, and
        /// the walls between them disappear. Yes if it is left out.
        #[serde(default = "yes")]
        #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
        join: bool,
    },
    /// Copies of the object around a centre, like the hours of a clock. The first one is the
    /// object itself.
    RepeatAround {
        /// How many there are in all, from 1 to 10000. 6 if it is left out.
        #[serde(default = "in_a_circle")]
        #[cfg_attr(test, ts(optional, as = "Option<u32>"))]
        count: u32,
        /// The object's own axis around which they turn. Z if it is left out.
        #[serde(default = "Axis::z")]
        #[cfg_attr(test, ts(optional, as = "Option<Axis>"))]
        axis: Axis,
        /// From the first copy to the last one, in radians, at most one turn to either side. After
        /// a full turn, which it is if it is left out, the last one stands before the first one.
        #[serde(default = "edit::full_turn")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        angle: f32,
        /// Where the axis passes through, from the origin of the object. The origin itself if it
        /// is left out.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<[f32; 3]>"))]
        center: [f32; 3],
        /// How much higher along the axis each copy is than the one before, like the steps of
        /// spiral stairs. 0 if it is left out.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        rise: f32,
        /// Whether copies that touch become one body: points in the same place are joined, and
        /// the walls between them disappear. Yes if it is left out.
        #[serde(default = "yes")]
        #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
        join: bool,
    },
    /// Turns a rough shape into a curved surface. Edges that are marked as sharp, openings and
    /// edges between more than two faces stay where they are as lines, and become curves
    /// themselves.
    SmoothSurface {
        /// How fine it becomes, from 1 to 4: each level makes four times as many faces. 2 if it is
        /// left out.
        #[serde(default = "twice")]
        #[cfg_attr(test, ts(optional, as = "Option<u32>"))]
        level: u32,
    },
    /// Gives the faces a thickness, as if they were made of sheet metal. A closed body becomes
    /// hollow, and a flat face becomes a plate. Openings are closed between the inside and the
    /// outside.
    Thicken {
        /// How thick, in metres as it is seen: stretching the object does not change it. 0.05 if
        /// it is left out.
        #[serde(default = "five_hundredths")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        thickness: f32,
        /// On which side of the faces it is added. On the inside the object stays as large as it
        /// is.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<WallSide>"))]
        side: WallSide,
    },
    /// Takes the sharpness off all edges at which the surface bends sharply: a strip of new faces
    /// lies in place of each one, and a patch where three or more of them meet.
    RoundEdges {
        /// How far the rims of the strips lie from the old edges, in metres as it is seen:
        /// stretching the object does not change it. Where there is less room, all strips become
        /// as wide as fits. 0.02 if it is left out.
        #[serde(default = "two_hundredths")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        width: f32,
        /// How many faces lie side by side in a strip, 1 to 32. 1 is a flat strip, more make it
        /// round. 3 if it is left out.
        #[serde(default = "in_a_row")]
        #[cfg_attr(test, ts(optional, as = "Option<u32>"))]
        segments: u32,
        /// Only edges at which the surface bends by more than this, in radians, 0 to pi. 30
        /// degrees if it is left out.
        #[serde(default = "edit::usual_sharpness")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        angle: f32,
    },
    /// Bends the object from one end to the other, like a pipe. What has too few points for that
    /// is cut into slices first.
    Bend {
        /// The end that moves. The opposite one stays where it is. The top if it is left out.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<End>"))]
        end: End,
        /// How far that end turns, in radians, at most one turn to either side: a quarter turn
        /// makes a knee, a full one a ring. A quarter turn if it is left out.
        #[serde(default = "quarter_turn")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        angle: f32,
        /// To which side it bends, in radians around the line from the staying to the moving end.
        /// 0 is the object's own X axis if the ends are the top and the bottom, and Z otherwise.
        /// 0 if it is left out.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        direction: f32,
        /// In how many slices of the same height the object is cut, 1 to 256, unless it is as fine
        /// already. More of them make it rounder. 12 if it is left out.
        #[serde(default = "a_dozen")]
        #[cfg_attr(test, ts(optional, as = "Option<u32>"))]
        steps: u32,
    },
    /// Turns the object more and more from one end to the other, like a wrung towel. What has too
    /// few points for that is cut into slices first.
    Twist {
        /// The end that moves. The opposite one stays where it is. The top if it is left out.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<End>"))]
        end: End,
        /// How far that end turns, in radians, at most ten turns to either side; seen from that
        /// end, a positive angle turns counter-clockwise. A quarter turn if it is left out.
        #[serde(default = "quarter_turn")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        angle: f32,
        /// In how many slices of the same height the object is cut, 1 to 256, unless it is as fine
        /// already. More of them make it rounder. 12 if it is left out.
        #[serde(default = "a_dozen")]
        #[cfg_attr(test, ts(optional, as = "Option<u32>"))]
        steps: u32,
    },
    /// Makes the object thinner or thicker from one end to the other, like a pencil tip.
    Taper {
        /// The end that moves. The opposite one stays where it is. The top if it is left out.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<End>"))]
        end: End,
        /// How large that end becomes, as a part of what it was, from 0 to 10: 0 makes a tip, 1
        /// changes nothing, 2 makes it twice as wide. 0.5 if it is left out.
        #[serde(default = "half")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        size: f32,
    },
    /// Makes do with fewer faces, which all become triangles: what is seen least goes first, and
    /// edges that are marked as sharp, rims and corners keep their shape.
    Simplify {
        /// How many of the triangles stay, as a part of all, from 0 to 1. It ends earlier where
        /// the shape would tear or fold. 0.5 if it is left out.
        #[serde(default = "half")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        share: f32,
    },
    /// Divides every face into triangles, between its corners.
    Triangulate,
    /// Makes one point out of those that lie near each other, so that parts that only touch grow
    /// together.
    MergeNear {
        /// Up to which distance, in metres as it is seen: stretching the object does not change
        /// it. 0.001 if it is left out.
        #[serde(default = "a_thousandth")]
        #[cfg_attr(test, ts(optional, as = "Option<f32>"))]
        distance: f32,
    },
    /// Joins the object with another one, cuts the other one out of it, or keeps only what lies in
    /// both. Both must be closed all around. The other one can still be moved and changed, and the
    /// result goes along; but it is only there for that from now on, and is no part of the model
    /// itself any more: it is neither drawn nor exported.
    Combine {
        /// The other object. Nothing happens as long as it is left out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "catalog", schemars(with = "ObjectId"))]
        #[cfg_attr(test, ts(optional))]
        with: Option<ObjectId>,
        /// What becomes of the two. The other one is cut out if it is left out.
        #[serde(default)]
        #[cfg_attr(test, ts(optional, as = "Option<Combining>"))]
        how: Combining,
    },
}

const MAX_COPIES: u32 = 10_000;
const MAX_STEPS: u32 = 256;
const MAX_TWIST: f32 = 10.0 * std::f32::consts::TAU;

fn in_a_row() -> u32 {
    3
}

fn in_a_circle() -> u32 {
    6
}

fn twice() -> u32 {
    2
}

fn five_hundredths() -> f32 {
    0.05
}

fn two_hundredths() -> f32 {
    0.02
}

fn quarter_turn() -> f32 {
    std::f32::consts::FRAC_PI_2
}

fn a_dozen() -> u32 {
    12
}

fn half() -> f32 {
    0.5
}

fn a_thousandth() -> f32 {
    0.001
}

fn yes() -> bool {
    true
}

/// Where the thickness of a face goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum WallSide {
    /// Behind the faces.
    #[default]
    Inside,
    /// In front of them.
    Outside,
    /// Half of it on either side.
    Both,
}

/// Where the next copy stands, along the object's own axes: X points right, Y back, Z up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Beside {
    #[default]
    Right,
    Left,
    Back,
    Front,
    Top,
    Bottom,
    /// The size of the object does not matter, only the gap: it leads from each point to the same
    /// point of the next copy.
    Nothing,
}

impl Beside {
    const SIDES: [[Self; 2]; 3] = [
        [Self::Right, Self::Left],
        [Self::Back, Self::Front],
        [Self::Top, Self::Bottom],
    ];

    /// Of length 1, or 0.
    pub(crate) fn direction(self) -> DVec3 {
        match self {
            Self::Right => DVec3::X,
            Self::Left => DVec3::NEG_X,
            Self::Back => DVec3::Y,
            Self::Front => DVec3::NEG_Y,
            Self::Top => DVec3::Z,
            Self::Bottom => DVec3::NEG_Z,
            Self::Nothing => DVec3::ZERO,
        }
    }
}

/// One end of an object, along its own axes: X points right, Y back, Z up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum End {
    #[default]
    Top,
    Bottom,
    Right,
    Left,
    Back,
    Front,
}

impl End {
    const ALL: [Self; 6] = [
        Self::Top,
        Self::Bottom,
        Self::Right,
        Self::Left,
        Self::Back,
        Self::Front,
    ];

    pub(crate) fn direction(self) -> DVec3 {
        match self {
            Self::Top => DVec3::Z,
            Self::Bottom => DVec3::NEG_Z,
            Self::Right => DVec3::X,
            Self::Left => DVec3::NEG_X,
            Self::Back => DVec3::Y,
            Self::Front => DVec3::NEG_Y,
        }
    }

    pub(crate) fn axis(self) -> usize {
        match self {
            Self::Right | Self::Left => 0,
            Self::Back | Self::Front => 1,
            Self::Top | Self::Bottom => 2,
        }
    }

    /// The directions across it with the angles 0 and 90 degrees.
    fn across(self) -> [DVec3; 2] {
        let first = match self {
            Self::Top | Self::Bottom => DVec3::X,
            _ => DVec3::Z,
        };
        [first, self.direction().cross(first)]
    }

    /// The end that this one becomes when the axes are swapped.
    fn after(self, swap: DMat3) -> Self {
        let new = swap * self.direction();
        let found = Self::ALL.into_iter().find(|it| it.direction() == new);
        found.unwrap_or(self)
    }
}

/// An effect in its place among those of an object.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct StackedModifier {
    pub modifier: Modifier,
    /// One that is switched off keeps its values and its place, and does nothing.
    pub enabled: bool,
}

/// How the geometry of an object is moved under its effects.
#[derive(Clone, Copy)]
pub(crate) struct Moved {
    pub turn: DMat3,
    pub shift: DVec3,
}

/// `min` stands also for its opposite.
fn check_value(value: f32, [min, max]: [f32; 2]) -> Result<(), CoreError> {
    match (min..=max).contains(&value) {
        true => Ok(()),
        false => Err(CoreError::ValueOutOfRange { min, max }),
    }
}

impl Modifier {
    pub(crate) fn checked(self) -> Result<Self, CoreError> {
        let far = *SIZE_RANGE.end();
        let far = [-far, far];
        let copies = [1.0, MAX_COPIES as f32];
        match self {
            Self::Mirror { offset, .. } => check_value(offset, far)?,
            Self::Repeat { count, gap, .. } => {
                check_value(count as f32, copies)?;
                gap.into_iter().try_for_each(|it| check_value(it, far))?;
            }
            Self::RepeatAround {
                count,
                angle,
                center,
                rise,
                ..
            } => {
                check_value(count as f32, copies)?;
                check_value(angle, [-edit::full_turn(), edit::full_turn()])?;
                center.into_iter().try_for_each(|it| check_value(it, far))?;
                check_value(rise, far)?;
            }
            Self::SmoothSurface { level } => check_value(level as f32, [1.0, MAX_LEVEL as f32])?,
            Self::Thicken { thickness, .. } => {
                check_value(thickness, [*SIZE_RANGE.start(), *SIZE_RANGE.end()])?;
            }
            Self::RoundEdges {
                width,
                segments,
                angle,
            } => {
                check_value(width, [*SIZE_RANGE.start(), *SIZE_RANGE.end()])?;
                check_value(segments as f32, [1.0, edit::MAX_SEGMENTS as f32])?;
                check_value(angle, [0.0, std::f32::consts::PI])?;
            }
            Self::Bend {
                angle,
                direction,
                steps,
                ..
            } => {
                let turn = [-edit::full_turn(), edit::full_turn()];
                check_value(angle, turn)?;
                check_value(direction, turn)?;
                check_value(steps as f32, [1.0, MAX_STEPS as f32])?;
            }
            Self::Twist { angle, steps, .. } => {
                check_value(angle, [-MAX_TWIST, MAX_TWIST])?;
                check_value(steps as f32, [1.0, MAX_STEPS as f32])?;
            }
            Self::Taper { size, .. } => check_value(size, [0.0, 10.0])?,
            Self::Simplify { share } => check_value(share, [0.0, 1.0])?,
            Self::Triangulate | Self::Combine { .. } => {}
            Self::MergeNear { distance } => {
                check_value(distance, [*SIZE_RANGE.start(), *SIZE_RANGE.end()])?;
            }
        }
        Ok(self)
    }

    /// The other object that it needs.
    pub fn partner(self) -> Option<ObjectId> {
        match self {
            Self::Combine { with, .. } => with,
            _ => None,
        }
    }

    pub(crate) fn set_partner(&mut self, new: Option<ObjectId>) {
        if let Self::Combine { with, .. } = self {
            *with = new;
        }
    }

    /// How the copies follow one another; `None` if they would all stand in the same place.
    fn way(self, mesh: &MeshData) -> Option<Way> {
        match self {
            Self::Mirror { .. }
            | Self::SmoothSurface { .. }
            | Self::Thicken { .. }
            | Self::RoundEdges { .. }
            | Self::Bend { .. }
            | Self::Twist { .. }
            | Self::Taper { .. }
            | Self::Simplify { .. }
            | Self::Triangulate
            | Self::MergeNear { .. }
            | Self::Combine { .. } => None,
            Self::Repeat { beside, gap, .. } => {
                let step = step_of(beside, gap, mesh.bounds()?);
                (step != DVec3::ZERO).then_some(Way::Row { step })
            }
            Self::RepeatAround {
                count,
                axis,
                angle,
                center,
                rise,
                ..
            } => {
                let is_full = angle.abs() == edit::full_turn();
                let steps = if is_full { count } else { count - 1 };
                let whole = match is_full {
                    true => std::f64::consts::TAU.copysign(f64::from(angle)),
                    false => f64::from(angle),
                };
                (angle != 0.0 || rise != 0.0).then(|| Way::Round {
                    center: exact(center),
                    axis: DVec3::AXES[axis as usize],
                    angle: whole / f64::from(steps),
                    rise: f64::from(rise),
                    is_closed: is_full && rise == 0.0,
                })
            }
        }
    }

    /// Whether what it does depends on how the object is stretched. With another object it does,
    /// but that is known from [`Around`].
    fn minds_scale(&self) -> bool {
        match self {
            Self::Thicken { .. }
            | Self::RoundEdges { .. }
            | Self::Bend { .. }
            | Self::Twist { .. }
            | Self::Simplify { .. }
            | Self::Triangulate
            | Self::MergeNear { .. } => true,
            Self::Mirror { .. }
            | Self::Repeat { .. }
            | Self::RepeatAround { .. }
            | Self::SmoothSurface { .. }
            | Self::Taper { .. }
            | Self::Combine { .. } => false,
        }
    }

    /// `None` if it changes nothing about this mesh. `scale` is that of the object.
    fn run(self, mesh: &MeshData, scale: [f32; 3]) -> Result<Option<MeshData>, CoreError> {
        match self {
            Self::Mirror { axis, keep, offset } => edit::mirrored(mesh, axis, offset, keep),
            Self::Repeat { count, join, .. } | Self::RepeatAround { count, join, .. } => {
                if count == 1 {
                    return Ok(None);
                }
                let Some(way) = self.way(mesh) else {
                    return Ok(None);
                };
                // Before the memory is full of them.
                let edges = mesh.loose_edges().len();
                let parts = [mesh.face_count(), mesh.point_count(), edges];
                let all = |it: usize| it.saturating_mul(count as usize);
                check_size(parts.map(all), all(mesh.corner_count()))?;
                copies(mesh, way, count, join).map(Some)
            }
            Self::SmoothSurface { level } => {
                if mesh.face_count() == 0 {
                    return Ok(None);
                }
                // Every corner becomes a face with four corners.
                let faces = mesh.corner_count().saturating_mul(4_usize.pow(level - 1));
                let edges = mesh.loose_edges().len();
                check_size([faces, faces, edges], faces.saturating_mul(4))?;
                smooth_surface(mesh, level).map(Some)
            }
            Self::Thicken { thickness, side } => {
                if mesh.face_count() == 0 {
                    return Ok(None);
                }
                Ok(Some(thicken(mesh, thickness, side, scale)?))
            }
            Self::RoundEdges {
                width,
                segments,
                angle,
            } => some_change(edit::round_edges(mesh, scale, width, segments, angle)),
            Self::Bend {
                end,
                angle,
                direction,
                steps,
            } => {
                let [first, second] = end.across();
                let (sin, cos) = f64::from(direction).sin_cos();
                let towards = first * cos + second * sin;
                bend(mesh, scale, end, towards, f64::from(angle), steps)
            }
            Self::Twist { end, angle, steps } => twist(mesh, scale, end, f64::from(angle), steps),
            Self::Taper { end, size } => taper(mesh, scale, end, f64::from(size)),
            Self::Simplify { share } => match share == 1.0 || mesh.face_count() == 0 {
                true => Ok(None),
                false => simplify(mesh, share, scale).map(Some),
            },
            Self::Triangulate if mesh.face_count() == 0 => Ok(None),
            Self::Triangulate => some_change(edit::all_to_triangles(mesh, scale)),
            Self::MergeNear { distance } => {
                some_change(edit::merge_all_near(mesh, scale, distance))
            }
            // It cannot be done without the other object: `Around::combine`.
            Self::Combine { .. } => Ok(None),
        }
    }

    fn run_checked(
        self,
        mesh: &MeshData,
        scale: [f32; 3],
    ) -> Result<Option<MeshData>, ModifierProblem> {
        match self.run(mesh, scale)? {
            Some(new) => checked_result(mesh, new).map(Some),
            None => Ok(None),
        }
    }

    /// Nanoseconds for each corner that it gets, measured in the window, and how many corners it
    /// makes of one. `mesh`: what it gets, if that is known already.
    fn outlook(self, mesh: Option<&MeshData>) -> (u64, u64) {
        match self {
            // Half of it when the mirror stands beside the object.
            Self::Mirror { .. } => (320, 2),
            Self::Repeat { count, .. } | Self::RepeatAround { count, .. } => {
                (25 * u64::from(count), u64::from(count))
            }
            Self::SmoothSurface { level } => (18 * 4_u64.pow(level), 4_u64.pow(level)),
            Self::Thicken { .. } => (150, 2),
            Self::RoundEdges { segments, .. } => {
                let new = u64::from(segments * segments + 2 * segments + 1);
                // When every edge is sharp; with a few it takes far less.
                (850 + 40 * new, new)
            }
            Self::Bend { end, steps, .. } | Self::Twist { end, steps, .. } => {
                let is_fine = mesh.is_some_and(|it| !edit::is_rough(it, end.axis(), steps));
                let steps = u64::from(steps);
                match is_fine {
                    true => (15, 1),
                    // Every cut goes through the whole mesh, which grows with each of them.
                    false => (100 * steps * (1 + steps / 8), 1 + steps / 4),
                }
            }
            Self::Taper { .. } => (35, 1),
            Self::Simplify { .. } => (850, 2),
            Self::Triangulate => (150, 2),
            Self::MergeNear { .. } => (300, 1),
            Self::Combine { .. } => (COMBINING, 1),
        }
    }

    /// With the values that look the same on an object `factor` times as large. Only lengths that
    /// do not follow the scale of the object have to change.
    fn magnified(self, factor: f32) -> Self {
        let change = |length: f32| {
            let new = length * factor;
            new.clamp(*SIZE_RANGE.start(), *SIZE_RANGE.end())
        };
        let mut new = self;
        match &mut new {
            Self::Thicken {
                thickness: length, ..
            }
            | Self::RoundEdges { width: length, .. }
            | Self::MergeNear { distance: length } => *length = change(*length),
            Self::Mirror { .. }
            | Self::Repeat { .. }
            | Self::RepeatAround { .. }
            | Self::SmoothSurface { .. }
            | Self::Bend { .. }
            | Self::Twist { .. }
            | Self::Taper { .. }
            | Self::Simplify { .. }
            | Self::Triangulate
            | Self::Combine { .. } => {}
        }
        new
    }

    /// The values with which the result moves along when the geometry below is moved; `None` if
    /// there are none. `input` is the box around what it gets before that.
    fn moved(self, by: Moved, input: Bounds) -> Option<Self> {
        let new = match self {
            Self::Mirror { axis, keep, offset } => {
                let (new, along) = axis_after(axis as usize, by.turn)?;
                let keep = match along > 0.0 {
                    true => keep,
                    false => keep.other(),
                };
                let axis = AXES[new];
                let offset = (along * f64::from(offset) + by.shift[new]) as f32;
                Self::Mirror { axis, keep, offset }
            }
            Self::Repeat {
                count,
                beside,
                gap,
                join,
            } => {
                let old = beside.direction();
                let after = axis_after(old.abs().max_position(), by.turn);
                // The size keeps counting by itself where a side of the object stays one.
                // Otherwise it becomes a part of the gap, and a row is one in any direction.
                let (beside, step) = match after.filter(|_| beside != Beside::Nothing) {
                    Some((new, along)) => {
                        let is_back = along * old.element_sum() < 0.0;
                        let side = Beside::SIDES[new][usize::from(is_back)];
                        (side, by.turn * exact(gap))
                    }
                    None => (Beside::Nothing, by.turn * step_of(beside, gap, input)),
                };
                let gap = step.to_array().map(|it| it as f32);
                Self::Repeat {
                    count,
                    beside,
                    gap,
                    join,
                }
            }
            Self::RepeatAround {
                count,
                axis,
                angle,
                center,
                rise,
                join,
            } => {
                let old = axis as usize;
                let (new, along) = axis_after(old, by.turn)?;
                // A circle must not become an oval.
                let [a, b] = [(old + 1) % 3, (old + 2) % 3].map(|side| by.turn.col(side));
                let is_round = (a.length() / b.length() - 1.0).abs() <= STRAIGHT
                    && a.dot(b).abs() <= STRAIGHT * a.length() * b.length();
                if !is_round {
                    return None;
                }
                let center = by.turn * exact(center) + by.shift;
                Self::RepeatAround {
                    count,
                    axis: AXES[new],
                    // Seen from the other end it turns the other way.
                    angle: if along < 0.0 { -angle } else { angle },
                    center: center.to_array().map(|it| it as f32),
                    rise: (along * f64::from(rise)) as f32,
                    join,
                }
            }
            // A weighted average stays one, whatever happens to all of the points. And a thickness
            // or a width is what is seen, which stays the same.
            Self::SmoothSurface { .. }
            | Self::Thicken { .. }
            | Self::RoundEdges { .. }
            | Self::Simplify { .. }
            | Self::Triangulate
            | Self::MergeNear { .. }
            // Neither of the two moves.
            | Self::Combine { .. } => self,
            // These count from the box around the object, wherever that is.
            Self::Bend {
                end,
                angle,
                direction,
                steps,
            } => {
                let swap = swapped_axes(by.turn)?;
                let [first, second] = end.across();
                let (sin, cos) = f64::from(direction).sin_cos();
                let towards = swap * (first * cos + second * sin);
                let end = end.after(swap);
                let [first, second] = end.across();
                let direction = match swap == DMat3::IDENTITY {
                    true => direction,
                    false => towards.dot(second).atan2(towards.dot(first)) as f32,
                };
                Self::Bend {
                    end,
                    angle,
                    direction,
                    steps,
                }
            }
            Self::Twist { end, angle, steps } => {
                let swap = swapped_axes(by.turn)?;
                Self::Twist {
                    end: end.after(swap),
                    // In a mirror it turns the other way.
                    angle: angle * swap.determinant().signum() as f32,
                    steps,
                }
            }
            Self::Taper { end, size } => {
                let end = end.after(swapped_axes(by.turn)?);
                Self::Taper { end, size }
            }
        };
        new.checked().ok()
    }
}

/// Nanoseconds for each corner of bodies that are combined.
const COMBINING: u64 = 1500;

const AXES: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

fn exact(place: [f32; 3]) -> DVec3 {
    place.map(f64::from).into()
}

/// A tool that has nothing to do says so; an effect is content with that.
fn some_change(new: Result<MeshData, CoreError>) -> Result<Option<MeshData>, CoreError> {
    match new {
        Err(CoreError::NothingChanges) => Ok(None),
        new => new.map(Some),
    }
}

/// From one copy in a row to the next one.
fn step_of(beside: Beside, gap: [f32; 3], input: Bounds) -> DVec3 {
    exact(gap) + beside.direction() * size_of(input)
}

/// Which axis of the object an axis lies on after a turn, and how much longer it is there,
/// negative if it points the other way. `None` if it leans: only quarter turns and stretching
/// leave it an axis.
fn axis_after(old: usize, turn: DMat3) -> Option<(usize, f64)> {
    let towards = turn.col(old);
    let new = towards.abs().max_position();
    let along = towards[new];
    let leans = |rest: DVec3, except: usize| {
        let rest = rest.abs() / along.abs();
        (0..3).any(|other| other != except && rest[other] > STRAIGHT)
    };
    let is_axis = along != 0.0 && !leans(towards, new) && !leans(turn.row(new), old);
    is_axis.then_some((new, along))
}

/// How far an axis may lean after a turn, as a part of its length: only what rounding makes of a
/// quarter turn.
const STRAIGHT: f64 = 1e-6;

/// Why an effect does nothing at the moment, although it is switched on. The steps after it go on
/// with what it got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum ModifierProblem {
    /// The result would have so many faces that it only fills the memory.
    TooManyFaces,
    /// The result would reach further than an object may be large.
    TooFar,
    /// No edge is sharp enough to be rounded, or there is no room for it.
    NothingToRound,
    /// The object would disappear.
    NothingLeft,
    /// It has an opening, so that nobody can say what is inside of it.
    NotClosed,
    /// The other object has one.
    PartnerNotClosed,
    /// It is not said yet with which other object.
    NoPartner,
    /// The other object gets its own shape from this one.
    Circle,
    /// The two share nothing.
    NotTouching,
    /// The calculation broke off.
    Failed,
}

impl From<CoreError> for ModifierProblem {
    fn from(error: CoreError) -> Self {
        match error {
            CoreError::TooManyFaces => Self::TooManyFaces,
            CoreError::ObjectOutOfRange => Self::TooFar,
            CoreError::CannotBevel => Self::NothingToRound,
            CoreError::NothingLeft => Self::NothingLeft,
            _ => Self::Failed,
        }
    }
}

impl From<Flaw> for ModifierProblem {
    fn from(flaw: Flaw) -> Self {
        match flaw {
            Flaw::Open => Self::NotClosed,
            Flaw::OtherOpen(_) => Self::PartnerNotClosed,
            Flaw::Apart => Self::NotTouching,
            Flaw::NothingLeft => Self::NothingLeft,
            Flaw::TooManyFaces => Self::TooManyFaces,
            Flaw::Failed => Self::Failed,
        }
    }
}

impl ModifierProblem {
    /// For the object with the effect, and the other one that this needs.
    fn error(self, id: ObjectId, partner: Option<ObjectId>) -> CoreError {
        match self {
            Self::TooManyFaces => CoreError::TooManyFaces,
            Self::TooFar => CoreError::ObjectOutOfRange,
            Self::NothingToRound => CoreError::CannotBevel,
            Self::NothingLeft => CoreError::NothingLeft,
            Self::NotClosed => CoreError::NotClosed(id),
            Self::PartnerNotClosed => CoreError::NotClosed(partner.unwrap_or(id)),
            Self::NoPartner => CoreError::NoPartner,
            Self::Circle => CoreError::ShapesItself,
            Self::NotTouching => CoreError::NotTouching,
            Self::Failed => CoreError::ModifierFailed,
        }
    }
}

/// About one step of a stack.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StepReport {
    /// The box around what it gets.
    pub input: Bounds,
    /// How many triangles it gets.
    pub triangles: u32,
    pub problem: Option<ModifierProblem>,
}

/// The effects of an object that do something, in the order in which they are applied, and what
/// else makes a difference for the result. `M` stands for the geometry of other objects.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stack<M = Arc<MeshData>> {
    pub steps: Vec<Modifier>,
    /// 1 if none of them minds it, so that objects of any size can share a result.
    scale: [f32; 3],
    /// Only if other objects make a difference.
    around: Option<Around<M>>,
}

/// Another object, unless something is wrong with it.
type Neighbour<M> = Result<Other<M>, ModifierProblem>;

/// The other objects that have a part in the shape of one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Around<M = Arc<MeshData>> {
    /// Where the object itself stands.
    pub transform: Transform,
    /// One for each effect that needs one.
    pub partners: Vec<Neighbour<M>>,
    /// They are cut out of it after all effects.
    pub holes: Vec<Neighbour<M>>,
}

impl Stack {
    pub fn new(steps: Vec<Modifier>, scale: [f32; 3]) -> Self {
        let scale = match steps.iter().any(Modifier::minds_scale) {
            true => scale,
            false => [1.0; 3],
        };
        Self {
            steps,
            scale,
            around: None,
        }
    }

    pub fn with(self, around: Around) -> Self {
        let is_alone = around.partners.is_empty() && around.holes.is_empty();
        Self {
            around: (!is_alone).then_some(around),
            ..self
        }
    }

    /// The same for an object that is stretched like this.
    fn stretched(&self, scale: [f32; 3]) -> Self {
        let mut new = Self::new(self.steps.clone(), scale);
        new.around.clone_from(&self.around);
        if let Some(around) = &mut new.around {
            around.transform.scale = scale;
        }
        new
    }

    pub fn minds_scale(&self) -> bool {
        self.around.is_some() || self.steps.iter().any(Modifier::minds_scale)
    }

    /// Whether the source stays as it is.
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.around.is_none()
    }

    /// Corners of the other objects: of the partners, and of the holes.
    fn corners_around(&self) -> [Vec<u64>; 2] {
        let count = |all: &Vec<Neighbour<_>>| {
            let mesh = |it: &Neighbour<Arc<MeshData>>| Some(Arc::clone(&it.as_ref().ok()?.mesh));
            let all = all.iter().map(mesh);
            all.map(|mesh| mesh.map_or(0, |mesh| mesh.corner_count() as u64))
                .collect()
        };
        match &self.around {
            Some(around) => [&around.partners, &around.holes].map(count),
            None => [vec![], vec![]],
        }
    }
}

impl<M> Stack<M> {
    /// With something else in place of the geometry; `None` if there is nothing for one of them.
    pub fn try_map<'a, N>(&'a self, mut new: impl FnMut(&'a M) -> Option<N>) -> Option<Stack<N>> {
        let mut all = |all: &'a [Neighbour<M>]| -> Option<Vec<Neighbour<N>>> {
            let new = all.iter().map(|it| {
                Some(match it {
                    Ok(other) => Ok(Other {
                        mesh: new(&other.mesh)?,
                        transform: other.transform,
                        slots: other.slots.clone(),
                    }),
                    Err(problem) => Err(*problem),
                })
            });
            new.collect()
        };
        let around = match &self.around {
            Some(around) => Some(Around {
                transform: around.transform,
                partners: all(&around.partners)?,
                holes: all(&around.holes)?,
            }),
            None => None,
        };
        Some(Stack {
            steps: self.steps.clone(),
            scale: self.scale,
            around,
        })
    }
}

impl Around {
    fn combine(
        &self,
        mesh: &MeshData,
        partner: &Neighbour<Arc<MeshData>>,
        how: Combining,
    ) -> Result<Option<MeshData>, ModifierProblem> {
        let partner = partner.as_ref().map_err(|problem| *problem)?;
        let new = combine_bodies(mesh, self.transform, std::slice::from_ref(partner), how)?;
        let new = new.ok_or(ModifierProblem::NotTouching)?;
        checked_result(mesh, new).map(Some)
    }

    /// Every hole that can cut does so, whatever is wrong with the others.
    fn cut_holes(&self, mesh: &MeshData) -> (Option<MeshData>, Option<ModifierProblem>) {
        let mut problem = self
            .holes
            .iter()
            .find_map(|hole| hole.as_ref().err().copied());
        let holes = self.holes.iter().filter_map(|hole| hole.as_ref().ok());
        let mut holes: Vec<_> = holes.cloned().collect();
        loop {
            let new = combine_bodies(mesh, self.transform, &holes, Combining::Cut);
            if let Err(Flaw::OtherOpen(number)) = new
                && number < holes.len()
            {
                holes.remove(number);
                problem = Some(ModifierProblem::PartnerNotClosed);
                continue;
            }
            let new = new.map_err(ModifierProblem::from);
            let new = new.and_then(|new| new.map(|new| checked_result(mesh, new)).transpose());
            return match new {
                Ok(None) => (None, problem.or(Some(ModifierProblem::NotTouching))),
                Ok(new) => (new, problem),
                Err(problem) => (None, Some(problem)),
            };
        }
    }
}

/// `new` was made out of `old`.
fn checked_result(old: &MeshData, new: MeshData) -> Result<MeshData, ModifierProblem> {
    if new.point_count() == 0 && old.point_count() > 0 {
        return Err(ModifierProblem::NothingLeft);
    }
    edit::check_range(&new)?;
    let edges = new.loose_edges().len();
    let parts = [new.face_count(), new.point_count(), edges];
    check_size(parts, new.corner_count())?;
    Ok(new)
}

/// What a stack made of a source.
#[derive(Debug, PartialEq)]
pub(crate) struct Made {
    /// The source itself if nothing changed it.
    pub mesh: Arc<MeshData>,
    /// As many as there are steps.
    pub steps: Vec<StepReport>,
    /// Why not every hole is cut, or that none of them touches it.
    pub uncut: Option<ModifierProblem>,
}

impl Made {
    pub fn of(source: &Arc<MeshData>, stack: &Stack) -> Self {
        Self::within(source, stack, None)
    }

    /// A step that would most likely make more corners than `room` does nothing.
    pub fn within(source: &Arc<MeshData>, stack: &Stack, room: Option<u64>) -> Self {
        let mut mesh = Arc::clone(source);
        let mut steps = Vec::with_capacity(stack.steps.len());
        let around = stack.around.as_ref();
        let mut partners = around.into_iter().flat_map(|around| &around.partners);
        let [of_partners, of_holes] = stack.corners_around();
        let mut of_partners = of_partners.into_iter();
        for &modifier in &stack.steps {
            let mut partner = None;
            let mut corners = mesh.corner_count() as u64;
            if let Modifier::Combine { .. } = modifier {
                partner = partners.next();
                corners += of_partners.next().unwrap_or(0);
            }
            let is_too_much = room.is_some_and(|room| {
                let (_, growth) = modifier.outlook(Some(&mesh));
                corners.saturating_mul(growth) > room
            });
            let result = match (modifier, around) {
                _ if is_too_much => Err(ModifierProblem::Failed),
                (Modifier::Combine { how, .. }, Some(around)) => match partner {
                    Some(partner) => around.combine(&mesh, partner, how),
                    None => Err(ModifierProblem::NoPartner),
                },
                _ => modifier.run_checked(&mesh, stack.scale),
            };
            steps.push(StepReport {
                input: mesh.bounds().unwrap_or_default(),
                triangles: mesh.triangle_count() as u32,
                problem: result.as_ref().err().copied(),
            });
            if let Ok(Some(new)) = result {
                mesh = Arc::new(new);
            }
        }
        let mut uncut = None;
        if let Some(around) = around.filter(|around| !around.holes.is_empty()) {
            let corners = of_holes.iter().sum::<u64>() + mesh.corner_count() as u64;
            let (new, problem) = match room.is_some_and(|room| corners > room) {
                true => (None, Some(ModifierProblem::Failed)),
                false => around.cut_holes(&mesh),
            };
            uncut = problem;
            if let Some(new) = new {
                mesh = Arc::new(new);
            }
        }
        Self { mesh, steps, uncut }
    }

    /// As if the steps did nothing.
    pub fn nothing_yet(source: &Arc<MeshData>, stack: &Stack) -> Self {
        let step = StepReport {
            input: source.bounds().unwrap_or_default(),
            triangles: source.triangle_count() as u32,
            problem: None,
        };
        Self {
            mesh: Arc::clone(source),
            steps: vec![step; stack.steps.len()],
            uncut: None,
        }
    }

    /// Whether every step of the stack that made it could do what it is there for. `id`: one of
    /// the objects with these effects.
    fn checked(&self, id: ObjectId, stack: &Stack) -> Result<&Arc<MeshData>, CoreError> {
        let mut steps = self.steps.iter().zip(&stack.steps);
        let problem = steps.find_map(|(report, step)| Some((report.problem?, step.partner())));
        match problem {
            Some((problem, partner)) => Err(problem.error(id, partner)),
            None => Ok(&self.mesh),
        }
    }
}

/// What to expect of a stack. Only a guess.
pub(crate) struct Outlook {
    /// About how many microseconds it takes on the computer this was written on. That decides
    /// whether somebody waits for the result or gets it later.
    pub time: u64,
    /// The most that there are at once on the way to the result.
    pub corners: u64,
}

pub(crate) fn outlook(source: &MeshData, stack: &Stack) -> Outlook {
    let mut corners = source.corner_count() as u64;
    let mut most = corners;
    let mut time = 0_u64;
    let [partners, holes] = stack.corners_around();
    let mut partners = partners.into_iter();
    for (step, modifier) in stack.steps.iter().enumerate() {
        if let Modifier::Combine { .. } = modifier {
            corners = corners.saturating_add(partners.next().unwrap_or(0));
        }
        // Beyond this a step makes nothing any more.
        let (nanoseconds, growth) = modifier.outlook((step == 0).then_some(source));
        time = time.saturating_add(corners.saturating_mul(nanoseconds) / 1000);
        corners = corners.saturating_mul(growth).min(MAX_CORNERS as u64);
        most = most.max(corners);
    }
    if !holes.is_empty() {
        let corners = holes.into_iter().fold(corners, u64::saturating_add);
        time = time.saturating_add(corners.saturating_mul(COMBINING) / 1000);
        most = most.max(corners);
    }
    Outlook {
        time,
        corners: most,
    }
}

fn check_size(parts: [usize; 3], corners: usize) -> Result<(), CoreError> {
    match parts.iter().all(|&count| count <= MAX_PARTS) && corners <= MAX_CORNERS {
        true => Ok(()),
        false => Err(CoreError::TooManyFaces),
    }
}

impl Object {
    fn step(&mut self, index: u32) -> Result<&mut StackedModifier, CoreError> {
        let step = self.modifiers.get_mut(index as usize);
        step.ok_or(CoreError::ModifierNotFound { index })
    }
}

/// The effects of an object go along when the geometry below them is moved and nothing that can be
/// seen is meant to change its place. Only for commands that wait for results.
pub(crate) fn follow(document: &mut Document, id: ObjectId, by: Moved) -> Result<(), CoreError> {
    // A step whose result would be out of reach is left out, and that would be seen.
    let far = f64::from(*SIZE_RANGE.end());
    let is_near = |bounds: &Bounds| {
        let corner = |index: usize| {
            let side = |axis: usize| match index >> axis & 1 {
                0 => f64::from(bounds.min[axis]),
                _ => f64::from(bounds.max[axis]),
            };
            by.turn * DVec3::new(side(0), side(1), side(2)) + by.shift
        };
        (0..8).all(|index| corner(index).abs().max_element() <= far)
    };
    if !document.boxes_of_results(id).iter().all(is_near) {
        return Err(CoreError::ObjectOutOfRange);
    }
    let reports = document.modifier_reports(id)?;
    for (step, report) in document.object_mut(id)?.modifiers.iter_mut().zip(reports) {
        let moved = step.modifier.moved(by, report.input);
        step.modifier = moved.ok_or(CoreError::ModifierLeans)?;
    }
    Ok(())
}

impl Document {
    /// How an object must be stretched to be as large as this. A direction in which it has no
    /// size stays as it is.
    pub(crate) fn scale_for_size(
        &self,
        id: ObjectId,
        size: [f32; 3],
    ) -> Result<[f32; 3], CoreError> {
        /// Walls that do not grow with the object make a second one necessary; in a bent object
        /// every direction depends on others.
        const MOST_TRIES: usize = 16;

        let object = self.object(id)?;
        let source = self.mesh(object.mesh)?;
        let stack = self.stack(id)?;
        let own_size = |scale: [f32; 3]| {
            let bounds = match stack.is_empty() {
                true => source.bounds(),
                false => self.made_of(source, &stack.stretched(scale)).mesh.bounds(),
            };
            exact(bounds.unwrap_or_default().size())
        };
        let start = object.transform.scale;
        let own = own_size(start);
        let has_size = own.cmpgt(DVec3::ZERO);
        let size = DVec3::select(has_size, exact(size), DVec3::ONE);
        // As if everything grew with it.
        let simple = DVec3::select(has_size, size / own, exact(start));
        if !stack.minds_scale() {
            return Ok(simple.as_vec3().to_array());
        }

        // Newton's method, all as parts: of the scale at the beginning and of the wanted size.
        // How the one depends on the other is learned on the way (Broyden).
        let seen = |factor: DVec3| {
            let scale = (exact(start) * factor).as_vec3().to_array();
            let seen = own_size(scale) * exact(scale) / size;
            DVec3::select(has_size, seen, DVec3::ONE)
        };
        let mut factor = DVec3::ONE;
        let mut here = seen(factor);
        let mut growth = DMat3::from_diagonal(here);
        let mut best = (f64::INFINITY, factor);
        for _ in 0..MOST_TRIES {
            let missing = DVec3::ONE - here;
            let off = missing.abs().max_element();
            if off < best.0 {
                best = (off, factor);
            }
            if off < 1e-7 {
                break;
            }
            let mut step = growth.inverse() * missing;
            if !step.is_finite() {
                growth = DMat3::from_diagonal(here / factor);
                step = growth.inverse() * missing;
            }
            // Nothing can be smaller than nothing.
            let next = (factor + step).max(factor / 4.0);
            let step = next - factor;
            let there = seen(next);
            if !(step.length_squared() > 0.0 && there.is_finite()) {
                break;
            }
            let surprise = there - here - growth * step;
            let along = step / step.length_squared();
            growth += DMat3::from_cols(surprise * along.x, surprise * along.y, surprise * along.z);
            (factor, here) = (next, there);
        }
        Ok((exact(start) * best.1).as_vec3().to_array())
    }
}

/// Puts it after all others. Objects are never cards here.
pub(crate) fn add(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    modifier: Modifier,
) -> Result<(), CoreError> {
    let modifier = modifier.checked()?;
    for &id in ids {
        let object = document.object_mut(id)?;
        if object.modifiers.len() >= MAX_MODIFIERS {
            return Err(CoreError::TooManyModifiers { max: MAX_MODIFIERS });
        }
        object.modifiers.push(StackedModifier {
            modifier,
            enabled: true,
        });
    }
    document.check_partner(ids, modifier)
}

/// For an object that becomes `factor` times as large and is to look the same.
pub(crate) fn magnify(object: &mut Object, factor: f32) {
    for step in &mut object.modifiers {
        step.modifier = step.modifier.magnified(factor);
    }
}

pub(crate) fn remove(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    index: u32,
) -> Result<(), CoreError> {
    for &id in ids {
        let object = document.object_mut(id)?;
        object.step(index)?;
        object.modifiers.remove(index as usize);
    }
    Ok(())
}

/// The others keep their order.
pub(crate) fn reorder(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    index: u32,
    to: u32,
) -> Result<(), CoreError> {
    for &id in ids {
        let object = document.object_mut(id)?;
        object.step(to)?;
        let step = *object.step(index)?;
        object.modifiers.remove(index as usize);
        object.modifiers.insert(to as usize, step);
    }
    Ok(())
}

pub(crate) fn set_enabled(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    index: u32,
    enabled: bool,
) -> Result<(), CoreError> {
    let mut changed = vec![];
    for &id in ids {
        let step = document.object_mut(id)?.step(index)?;
        step.enabled = enabled;
        changed.push(step.modifier);
    }
    // While it was switched off, something may have come about that does not go with it.
    let mut changed = changed.into_iter().filter(|_| enabled);
    changed.try_for_each(|modifier| document.check_partner(ids, modifier))
}

/// Only the values: a step of another kind is refused, so that an old number of a step cannot
/// replace something else.
pub(crate) fn set(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    index: u32,
    modifier: Modifier,
) -> Result<(), CoreError> {
    let modifier = modifier.checked()?;
    for &id in ids {
        let step = document.object_mut(id)?.step(index)?;
        if std::mem::discriminant(&step.modifier) != std::mem::discriminant(&modifier) {
            return Err(CoreError::ModifierNotFound { index });
        }
        step.modifier = modifier;
    }
    document.check_partner(ids, modifier)
}

/// Writes the result of a step and those before it into the geometry. Objects that share a source
/// and go the same way go on sharing. Holes go on cutting.
pub(crate) fn make_permanent(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    index: u32,
) -> Result<(), CoreError> {
    /// The same steps, and the objects that go this way, with what they are painted with then.
    type Plan = (Stack, Vec<(ObjectId, Palette)>);
    let mut plans: BTreeMap<MeshId, Vec<Plan>> = BTreeMap::new();
    let mut influences = document.influences();
    influences.holes.clear();
    // What the others look like does not change on the way.
    let before = document.clone();
    let mut partners = BTreeSet::new();
    for &id in ids {
        let object = document.object_mut(id)?;
        if !object.step(index)?.enabled {
            return Err(CoreError::NothingChanges);
        }
        let later = object.modifiers.split_off(index as usize + 1);
        let (stack, palette) = document.stack_of(id, &influences, |it| before.shown(it))?;
        partners.extend(stack.steps.iter().filter_map(|step| step.partner()));
        let object = document.object_mut(id)?;
        object.modifiers.retain(|step| !step.enabled);
        object.modifiers.extend(later);
        let plans = plans.entry(object.mesh).or_default();
        match plans.iter_mut().find(|(other, _)| *other == stack) {
            Some((_, objects)) => objects.push((id, palette)),
            None => plans.push((stack, vec![(id, palette)])),
        }
    }
    for (source, plans) in plans {
        for (stack, objects) in plans {
            let old = Arc::clone(document.mesh(source)?);
            let made = document.made_of(&old, &stack);
            let new = Arc::clone(made.checked(objects[0].0, &stack)?);
            if Arc::ptr_eq(&old, &new) {
                continue;
            }
            let is_one = |id: ObjectId| objects.iter().any(|(object, _)| *object == id);
            let has_others = document
                .objects()
                .any(|(id, object)| object.mesh == source && !is_one(id));
            let own = match has_others {
                true => document.add_mesh(new),
                false => {
                    document.replace_mesh(source, new);
                    source
                }
            };
            for (id, palette) in objects {
                let object = document.object_mut(id)?;
                object.mesh = own;
                object.palette = palette;
                document.forget_elements(id);
            }
        }
    }
    // What has done its work would fill the place that it was cut out of.
    let tools = document.tools();
    for id in partners.difference(&tools) {
        document.object_mut(*id)?.visible = false;
        document.deselect(*id);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
