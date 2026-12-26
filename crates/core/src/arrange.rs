//! Lining objects up and spacing them out. Both look at the real extent of each object, also when
//! it is turned, and move objects along one axis only.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::document::{Document, ObjectId};
use crate::error::CoreError;

/// An axis of the world: X points right, Y away from the viewer in the front view, Z up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub(crate) fn x() -> Self {
        Self::X
    }

    pub(crate) fn z() -> Self {
        Self::Z
    }
}

/// Which part of the objects ends up in one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum AlignTo {
    /// The side with the lowest coordinate: left, front or bottom.
    Min,
    Center,
    /// The side with the highest coordinate: right, back or top.
    Max,
}

/// Something that moves as one; see [`Document::units`].
struct Extent {
    unit: BTreeSet<ObjectId>,
    min: f32,
    max: f32,
}

/// Lines objects up with the box around all of them.
pub(crate) fn align(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    axis: Axis,
    to: AlignTo,
) -> Result<(), CoreError> {
    let extents = extents(document, ids, axis, 2)?;
    let min = extents.iter().map(|e| e.min).fold(f32::INFINITY, f32::min);
    let max = extents
        .iter()
        .map(|e| e.max)
        .fold(f32::NEG_INFINITY, f32::max);
    for extent in extents {
        let distance = match to {
            AlignTo::Min => min - extent.min,
            AlignTo::Center => f32::midpoint(min, max) - f32::midpoint(extent.min, extent.max),
            AlignTo::Max => max - extent.max,
        };
        shift(document, &extent.unit, axis, distance)?;
    }
    Ok(())
}

/// Makes the gaps between neighbours equal. The two outermost objects stay where they are; when
/// there is too little room for all, neighbours overlap by equal amounts.
pub(crate) fn distribute(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    axis: Axis,
) -> Result<(), CoreError> {
    let mut extents = extents(document, ids, axis, 3)?;
    // By the middle; the age decides between equal ones, so that the result is always the same.
    extents.sort_by(|a, b| {
        let middle = |e: &Extent| f32::midpoint(e.min, e.max);
        let oldest = |e: &Extent| e.unit.first().copied();
        let by_place = middle(a).total_cmp(&middle(b));
        by_place.then(oldest(a).cmp(&oldest(b)))
    });
    let (Some(first), Some(last)) = (extents.first(), extents.last()) else {
        return Ok(());
    };
    let lengths: f32 = extents.iter().map(|e| e.max - e.min).sum();
    let gap = (last.max - first.min - lengths) / (extents.len() - 1) as f32;
    let mut next = first.min;
    let count = extents.len();
    for (index, extent) in extents.into_iter().enumerate() {
        if index + 1 < count {
            shift(document, &extent.unit, axis, next - extent.min)?;
        }
        next += extent.max - extent.min + gap;
    }
    Ok(())
}

/// Moves each unit up or down until its lowest point touches the ground.
pub(crate) fn drop_to_ground(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
) -> Result<(), CoreError> {
    for extent in extents(document, ids, Axis::Z, 0)? {
        shift(document, &extent.unit, Axis::Z, -extent.min)?;
    }
    Ok(())
}

/// Objects without any points have no extent and are left out.
fn extents(
    document: &Document,
    ids: &BTreeSet<ObjectId>,
    axis: Axis,
    needed: usize,
) -> Result<Vec<Extent>, CoreError> {
    let axis = axis as usize;
    let mut extents = Vec::new();
    let is_solid = document.solids();
    for unit in document.units(ids) {
        // What sticks out of a hole is not there.
        if let Some(bounds) = document.exact_bounds_of_model(&unit, &is_solid)? {
            let (min, max) = (bounds.min[axis], bounds.max[axis]);
            extents.push(Extent { unit, min, max });
        }
    }
    if extents.len() < needed {
        return Err(CoreError::TooFewSelected { needed });
    }
    Ok(extents)
}

fn shift(
    document: &mut Document,
    unit: &BTreeSet<ObjectId>,
    axis: Axis,
    distance: f32,
) -> Result<(), CoreError> {
    let mut offset = [0.0; 3];
    offset[axis as usize] = distance;
    for &id in unit {
        let object = document.object_mut(id)?;
        object.transform = object.transform.moved(offset)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::frames::Around;
    use crate::shapes::Shape;

    fn set(ids: &[ObjectId]) -> BTreeSet<ObjectId> {
        ids.iter().copied().collect()
    }

    fn cubes(document: &mut Document, places: &[(f32, f32)]) -> Vec<ObjectId> {
        places
            .iter()
            .map(|&(x, size)| {
                let shape = Shape::Cube { size };
                let position = [x, 0.0, 0.0];
                Command::AddObject { shape, position }
                    .apply(document)
                    .unwrap();
                *document.selection().first().unwrap()
            })
            .collect()
    }

    fn spans(document: &Document, ids: &[ObjectId]) -> Vec<(f32, f32)> {
        ids.iter()
            .map(|&id| {
                let bounds = document.exact_bounds(id).unwrap().unwrap();
                (bounds.min[0], bounds.max[0])
            })
            .collect()
    }

    fn assert_spans(document: &Document, ids: &[ObjectId], expected: &[(f32, f32)]) {
        let found = spans(document, ids);
        for (a, b) in found.iter().zip(expected) {
            assert!(
                (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5,
                "{found:?}"
            );
        }
    }

    #[test]
    fn objects_line_up_with_the_box_around_them() {
        for (to, expected) in [
            (AlignTo::Min, [(-1.0, 1.0), (-1.0, 0.0)]),
            (AlignTo::Center, [(0.75, 2.75), (1.25, 2.25)]),
            (AlignTo::Max, [(2.5, 4.5), (3.5, 4.5)]),
        ] {
            let mut document = Document::default();
            let ids = cubes(&mut document, &[(0.0, 2.0), (4.0, 1.0)]);
            align(&mut document, &set(&ids), Axis::X, to).unwrap();
            assert_spans(&document, &ids, &expected);
        }
    }

    #[test]
    fn a_turned_object_counts_with_its_real_extent() {
        let mut document = Document::default();
        let ids = cubes(&mut document, &[(0.0, 1.0), (5.0, 1.0)]);
        let rotate = Command::RotateObjects {
            objects: vec![ids[0]],
            axis: [0.0, 0.0, 1.0],
            angle: std::f32::consts::FRAC_PI_4,
            pivot: [0.0; 3],
            around: Around::Pivot,
            axes: None,
            axes_of: None,
        };
        rotate.apply(&mut document).unwrap();
        align(&mut document, &set(&ids), Axis::X, AlignTo::Min).unwrap();
        let edge = -std::f32::consts::FRAC_1_SQRT_2;
        assert_spans(&document, &ids, &[(edge, -edge), (edge, edge + 1.0)]);
    }

    #[test]
    fn gaps_become_equal_and_the_ends_stay() {
        let mut document = Document::default();
        // Given in another order than they stand.
        let ids = cubes(
            &mut document,
            &[(10.0, 2.0), (0.0, 2.0), (1.5, 1.0), (3.0, 1.0)],
        );
        distribute(&mut document, &set(&ids), Axis::X).unwrap();
        // 12 m of room, 6 m of cubes, three gaps of 2 m.
        assert_spans(
            &document,
            &ids,
            &[(9.0, 11.0), (-1.0, 1.0), (3.0, 4.0), (6.0, 7.0)],
        );
    }

    #[test]
    fn too_few_objects_are_refused() {
        let mut document = Document::default();
        let ids = cubes(&mut document, &[(0.0, 1.0), (3.0, 1.0)]);
        assert_eq!(
            align(&mut document, &set(&ids[..1]), Axis::Z, AlignTo::Min),
            Err(CoreError::TooFewSelected { needed: 2 })
        );
        assert_eq!(
            distribute(&mut document, &set(&ids), Axis::Z),
            Err(CoreError::TooFewSelected { needed: 3 })
        );
    }
}
