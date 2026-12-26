//! The effects that change a shape more and more from one end to the other: bending, twisting and
//! tapering.

use glam::{DMat3, DQuat, DVec3};

use super::{End, exact};
use crate::edit;
use crate::error::CoreError;
use crate::mesh::MeshData;

/// The line through the middle of an object, from the end that stays to the one that moves, and
/// everything as it is seen: stretching the object does not make a quarter turn a different one.
struct Line {
    start: DVec3,
    along: DVec3,
    length: f64,
    scale: DVec3,
}

impl Line {
    /// `None` if the object is flat in this direction.
    fn through(mesh: &MeshData, end: End, scale: [f32; 3]) -> Option<Self> {
        let bounds = mesh.bounds()?;
        let scale = exact(scale);
        let [min, max] = [bounds.min, bounds.max].map(|corner| exact(corner) * scale);
        let along = end.direction();
        let length = (max - min).dot(along.abs());
        let start = (min + max) / 2.0 - along * (length / 2.0);
        (length > 0.0).then_some(Self {
            start,
            along,
            length,
            scale,
        })
    }

    /// `change` gets how far along the line a point is, and where it is seen from there. It says
    /// where that is from the start of the line.
    fn moved(
        &self,
        mesh: &MeshData,
        change: impl Fn(f64, DVec3) -> DVec3,
    ) -> Result<MeshData, CoreError> {
        let place = |point: &[f32; 3]| {
            let from_start = exact(*point) * self.scale - self.start;
            let height = from_start.dot(self.along);
            let new = change(height, from_start - self.along * height);
            ((new + self.start) / self.scale).as_vec3().to_array()
        };
        let points = mesh.points().iter().map(place).collect();
        Ok(mesh.with_points(points)?)
    }
}

/// `towards`: the direction, across `end`, to which it bends.
pub(super) fn bend(
    mesh: &MeshData,
    scale: [f32; 3],
    end: End,
    towards: DVec3,
    angle: f64,
    steps: u32,
) -> Result<Option<MeshData>, CoreError> {
    let Some(line) = Line::through(mesh, end, scale).filter(|_| angle != 0.0) else {
        return Ok(None);
    };
    let strips = edit::cut_into_strips(mesh, end.axis(), steps)?;
    let radius = line.length / angle;
    let new = line.moved(strips.as_ref().unwrap_or(mesh), |height, aside| {
        let (sin, cos) = (height / radius).sin_cos();
        let near = aside.dot(towards);
        let half = (height / radius / 2.0).sin();
        // As far as it goes to that side: `radius * (1 - cos)`, without losing small angles.
        let sagged = 2.0 * radius * half * half;
        let rest = aside - towards * near;
        line.along * ((radius - near) * sin) + towards * (sagged + near * cos) + rest
    })?;
    Ok(Some(new))
}

pub(super) fn twist(
    mesh: &MeshData,
    scale: [f32; 3],
    end: End,
    angle: f64,
    steps: u32,
) -> Result<Option<MeshData>, CoreError> {
    let Some(line) = Line::through(mesh, end, scale).filter(|_| angle != 0.0) else {
        return Ok(None);
    };
    let strips = edit::cut_into_strips(mesh, end.axis(), steps)?;
    let new = line.moved(strips.as_ref().unwrap_or(mesh), |height, aside| {
        let turn = DQuat::from_axis_angle(line.along, angle * height / line.length);
        line.along * height + turn * aside
    })?;
    Ok(Some(new))
}

/// `size`: that of the moving end, as a part of what it was.
pub(super) fn taper(
    mesh: &MeshData,
    scale: [f32; 3],
    end: End,
    size: f64,
) -> Result<Option<MeshData>, CoreError> {
    let Some(line) = Line::through(mesh, end, scale).filter(|_| size != 1.0) else {
        return Ok(None);
    };
    let new = line.moved(mesh, |height, aside| {
        line.along * height + aside * (1.0 + (size - 1.0) * height / line.length)
    })?;
    if size != 0.0 {
        return Ok(Some(new));
    }
    // All of that end is in one place now: a tip.
    let axis = end.axis();
    let bounds = mesh.bounds().unwrap_or_default();
    let tip = match end.direction()[axis] > 0.0 {
        true => bounds.max[axis],
        false => bounds.min[axis],
    };
    let is_tip = |point: &[f32; 3]| point[axis] == tip;
    let marked: Vec<_> = mesh.points().iter().map(is_tip).collect();
    edit::merge_linked(&new, &marked).map(Some)
}

/// What a turn does to directions, if it only swaps and flips the axes of the object. How much it
/// stretches them does not matter.
pub(super) fn swapped_axes(turn: DMat3) -> Option<DMat3> {
    let mut new = DMat3::ZERO;
    for old in 0..3 {
        let (axis, along) = super::axis_after(old, turn)?;
        *new.col_mut(old) = DVec3::AXES[axis] * along.signum();
    }
    Some(new)
}
