//! Moving, turning and stretching the selected points, and with a soft selection those near them.
//! Nothing else about the mesh changes.

use glam::{DQuat, DVec3};

use super::mirror::flipped;
use super::space::exact;
use super::{Outcome, Soft, Work};
use crate::error::CoreError;

/// `offset` is in the world.
pub(crate) fn move_points(
    work: &Work,
    offset: [f32; 3],
    soft: Option<Soft>,
) -> Result<Outcome, CoreError> {
    let offset = work.space.shift(exact(offset));
    shifted(work, soft, |point, share| point + offset * share)
}

/// Around a line through `pivot`, both in the world; `angle` in radians.
pub(crate) fn rotate_points(
    work: &Work,
    axis: [f32; 3],
    angle: f32,
    pivot: [f32; 3],
    soft: Option<Soft>,
) -> Result<Outcome, CoreError> {
    let axis = exact(axis).try_normalize();
    let axis = axis.ok_or(CoreError::ObjectOutOfRange)?;
    let (space, pivot) = (work.space, exact(pivot));
    shifted(work, soft, |point, share| {
        let turn = DQuat::from_axis_angle(axis, f64::from(angle) * share);
        let place = space.to_world(point.as_vec3().into());
        space.shift(pivot - place + turn * (place - pivot)) + point
    })
}

/// Along the axes of the object, like stretching the object itself. 0 presses everything flat.
pub(crate) fn resize_points(
    work: &Work,
    factor: [f32; 3],
    pivot: [f32; 3],
    soft: Option<Soft>,
) -> Result<Outcome, CoreError> {
    if !factor.iter().all(|&factor| factor >= 0.0) {
        return Err(CoreError::NegativeFactor);
    }
    let (factor, pivot) = (exact(factor), exact(work.space.to_local(exact(pivot))));
    shifted(work, soft, |point, share| {
        let factor = DVec3::ONE + (factor - 1.0) * share;
        pivot + factor * (point - pivot)
    })
}

/// `change` learns how much of the way a point goes: 1 for what is selected.
fn shifted(
    work: &Work,
    soft: Option<Soft>,
    change: impl Fn(DVec3, f64) -> DVec3,
) -> Result<Outcome, CoreError> {
    if !work.marks.points.contains(&true) {
        return Err(CoreError::NoElements);
    }
    let mesh = work.topology.mesh;
    let mut points = mesh.points().to_vec();
    let change = |place: DVec3, share: f64| {
        let Some(mirror) = &work.mirror else {
            return change(place, share);
        };
        // What would go through the mirror stops there, and what is in it stays in it.
        match mirror.side_at(place) {
            0.0 => DVec3 {
                x: 0.0,
                ..change(place, share)
            },
            1.0 => mirror.stopped(change(place, share)),
            _ => flipped(mirror.stopped(change(flipped(place), share))),
        }
    };
    let mut shift = |point: usize, share: f64| {
        points[point] = change(exact(points[point]), share).as_vec3().into();
    };
    match soft {
        Some(soft) => {
            let shares = soft.weights(work)?.into_iter().enumerate();
            let taken = shares.filter(|&(_, share)| share > 0.0);
            taken.for_each(|(point, share)| shift(point, share));
        }
        None => {
            let marked = work.marks.point_list().into_iter();
            marked.for_each(|point| shift(point as usize, 1.0));
        }
    }
    Ok(Outcome {
        mesh: mesh.with_points(points)?,
        elements: work.marks.elements(work.kind, work.topology),
    })
}
