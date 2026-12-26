//! Around which place and along which axes objects turn and stretch.

use std::collections::BTreeSet;

use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::document::{Document, ObjectId};
use crate::error::CoreError;
use crate::transform::Transform;

/// The place that stays where it is while objects turn or stretch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Around {
    /// `pivot`.
    #[default]
    Pivot,
    /// The middle of the box around all of them.
    Middle,
    /// For each object its own origin. What is attached to it moves along; a whole group moves as
    /// one, around the middle of its base.
    Origins,
}

impl Around {
    pub(crate) fn is_pivot(&self) -> bool {
        *self == Self::Pivot
    }
}

/// Whose axes are meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Axes {
    World,
    /// For each object its own.
    Own,
}

/// The same with the object whose axes are meant for all, from the parameters of a command.
#[derive(Clone, Copy, PartialEq)]
enum Along {
    World,
    Own,
    Of(ObjectId),
}

impl Along {
    fn new(axes: Axes, of: Option<ObjectId>) -> Self {
        match (of, axes) {
            (Some(id), _) => Self::Of(id),
            (None, Axes::World) => Self::World,
            (None, Axes::Own) => Self::Own,
        }
    }
}

/// Objects that keep their places towards each other.
struct Frame {
    objects: BTreeSet<ObjectId>,
    pivot: [f32; 3],
    /// `None` for the axes of the world.
    axes: Option<[f32; 4]>,
}

/// Turns objects and what is attached to them. `axis` is a direction along `axes`; without them,
/// in the world.
pub(crate) fn rotate(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    (axis, angle): ([f32; 3], f32),
    (around, pivot): (Around, [f32; 3]),
    (axes, of): (Option<Axes>, Option<ObjectId>),
) -> Result<(), CoreError> {
    let axes = Along::new(axes.unwrap_or(Axes::World), of);
    for frame in frames(document, ids, around, pivot, axes)? {
        let axis = match frame.axes {
            Some(axes) => (Quat::from_array(axes) * Vec3::from(axis)).into(),
            None => axis,
        };
        for id in frame.objects {
            let object = document.object_mut(id)?;
            object.transform = object.transform.rotated(axis, angle, frame.pivot)?;
        }
    }
    Ok(())
}

/// Stretches objects and what is attached to them; without `axes` each along its own.
pub(crate) fn resize(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    factor: [f32; 3],
    (around, pivot): (Around, [f32; 3]),
    (axes, of): (Option<Axes>, Option<ObjectId>),
) -> Result<(), CoreError> {
    let axes = Along::new(axes.unwrap_or(Axes::Own), of);
    // Along its own axes every object finds its way alone, also in a group.
    let common = match axes {
        Along::Own => Along::World,
        axes => axes,
    };
    for frame in frames(document, ids, around, pivot, common)? {
        let along = frame.axes.unwrap_or(Transform::default().rotation);
        for id in frame.objects {
            let transform = document.object(id)?.transform;
            let transform = match axes {
                Along::Own => transform.resized(factor, frame.pivot)?,
                _ => transform.stretched(factor, frame.pivot, along)?,
            };
            document.transform_object(id, transform)?;
        }
    }
    Ok(())
}

/// Every object comes in exactly one of them, together with what is attached to it.
fn frames(
    document: &Document,
    ids: &BTreeSet<ObjectId>,
    around: Around,
    pivot: [f32; 3],
    axes: Along,
) -> Result<Vec<Frame>, CoreError> {
    let shared = match axes {
        Along::Of(id) => Some(document.object(id)?.transform.rotation),
        Along::World | Along::Own => None,
    };
    let middle = match around {
        Around::Middle => document.box_around(ids.iter().copied())?.map(|bounds| {
            std::array::from_fn(|axis| f32::midpoint(bounds.min[axis], bounds.max[axis]))
        }),
        Around::Pivot | Around::Origins => None,
    };
    let pivot = middle.unwrap_or(pivot);
    if around != Around::Origins && axes != Along::Own {
        return Ok(vec![Frame {
            objects: document.with_followers(ids.clone()),
            pivot,
            axes: shared,
        }]);
    }
    let units = document.units(ids).into_iter();
    let frame = |objects: BTreeSet<ObjectId>| {
        let leader = leader(document, &objects)?;
        Ok(Frame {
            pivot: match (around, leader) {
                (Around::Origins, Some(leader)) => leader.position,
                (Around::Origins, None) => base(document, &objects)?,
                (Around::Pivot | Around::Middle, _) => pivot,
            },
            axes: match axes {
                Along::Own => leader.map(|leader| leader.rotation),
                Along::World | Along::Of(_) => shared,
            },
            objects,
        })
    };
    units.map(frame).collect()
}

/// Of the only object that all others in the unit follow; `None` if there are several.
fn leader(document: &Document, unit: &BTreeSet<ObjectId>) -> Result<Option<Transform>, CoreError> {
    let mut leader = None;
    for &id in unit {
        let object = document.object(id)?;
        if object.follows.is_none_or(|other| !unit.contains(&other)) {
            if leader.is_some() {
                return Ok(None);
            }
            leader = Some(object.transform);
        }
    }
    Ok(leader)
}

/// Where the origin of a new shape would be that is as large as all of them.
fn base(document: &Document, unit: &BTreeSet<ObjectId>) -> Result<[f32; 3], CoreError> {
    let bounds = document.exact_bounds_of_model(unit, document.solids())?;
    let bounds = bounds.unwrap_or_default();
    let [x, y, _] = std::array::from_fn(|axis| f32::midpoint(bounds.min[axis], bounds.max[axis]));
    Ok([x, y, bounds.min[2]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::shapes::Shape;
    use std::f32::consts::FRAC_PI_2;

    const Z: [f32; 3] = [0.0, 0.0, 1.0];
    const WORLD: (Option<Axes>, Option<ObjectId>) = (Some(Axes::World), None);
    const OWN: (Option<Axes>, Option<ObjectId>) = (Some(Axes::Own), None);
    const USUAL: (Option<Axes>, Option<ObjectId>) = (None, None);

    /// Cubes of 1 m in a row, 4 m apart, the first one at the origin.
    fn row(count: usize) -> (Document, Vec<ObjectId>) {
        let mut document = Document::default();
        let cube = Shape::Cube { size: 1.0 }.mesh().unwrap();
        let ids = (0..count).map(|index| {
            let place = Transform::at([index as f32 * 4.0, 0.0, 0.0]);
            document.add_mesh_object("shape.cube", cube.clone(), place)
        });
        let ids = ids.collect();
        (document, ids)
    }

    fn turn(
        objects: &[ObjectId],
        around: Around,
        (axes, axes_of): (Option<Axes>, Option<ObjectId>),
    ) -> Command {
        Command::RotateObjects {
            objects: objects.to_vec(),
            axis: Z,
            angle: FRAC_PI_2,
            pivot: [0.0; 3],
            around,
            axes,
            axes_of,
        }
    }

    fn stretch(
        objects: &[ObjectId],
        factor: [f32; 3],
        around: Around,
        (axes, axes_of): (Option<Axes>, Option<ObjectId>),
    ) -> Command {
        Command::ResizeObjects {
            objects: objects.to_vec(),
            factor,
            pivot: [0.0; 3],
            around,
            axes,
            axes_of,
        }
    }

    fn run(document: &mut Document, command: Command) {
        command.apply(document).unwrap();
    }

    fn assert_near(actual: [f32; 3], expected: [f32; 3]) {
        let near = Vec3::from(actual).abs_diff_eq(expected.into(), 1e-5);
        assert!(near, "{actual:?} is not {expected:?}");
    }

    fn place(document: &Document, id: ObjectId) -> Transform {
        document.object(id).unwrap().transform
    }

    fn set_degrees(document: &mut Document, object: ObjectId, degrees: [f32; 3]) {
        run(document, Command::SetRotation { object, degrees });
    }

    #[test]
    fn old_commands_mean_what_they_meant() {
        let json = r#"{"name":"object.rotate","params":{"objects":[1],"axis":[0.0,0.0,1.0],"angle":0.5,"pivot":[1.0,0.0,0.0]}}"#;
        let command: Command = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&command).unwrap(), json);
        let json = r#"{"name":"object.resize","params":{"objects":[1],"factor":[2.0,1.0,1.0],"pivot":[1.0,0.0,0.0]}}"#;
        let command: Command = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&command).unwrap(), json);
        let own = [ObjectId(1)];
        for axes in [WORLD, OWN, (None, Some(ObjectId(7)))] {
            for around in [Around::Pivot, Around::Middle, Around::Origins] {
                let command = turn(&own, around, axes);
                let json = serde_json::to_string(&command).unwrap();
                assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), command);
            }
        }
    }

    #[test]
    fn several_objects_turn_around_the_place_that_is_meant() {
        let places = |around| {
            let (mut document, ids) = row(2);
            run(&mut document, turn(&ids, around, USUAL));
            let turned = place(&document, ids[0]).rotation;
            assert!((turned[2] - 0.5_f32.sqrt()).abs() < 1e-6);
            [0, 1].map(|index| place(&document, ids[index]).position)
        };
        let [first, second] = places(Around::Pivot);
        assert_near(first, [0.0; 3]);
        assert_near(second, [0.0, 4.0, 0.0]);
        let [first, second] = places(Around::Middle);
        assert_near(first, [2.0, -2.0, 0.0]);
        assert_near(second, [2.0, 2.0, 0.0]);
        let [first, second] = places(Around::Origins);
        assert_near(first, [0.0; 3]);
        assert_near(second, [4.0, 0.0, 0.0]);
    }

    #[test]
    fn what_belongs_together_turns_around_one_origin() {
        // The second one is attached to the first one; the last two are a group.
        let (mut document, ids) = row(4);
        let (objects, to) = (vec![ids[1]], ids[0]);
        run(&mut document, Command::AttachObjects { objects, to });
        let (objects, text) = (ids[2..].to_vec(), String::new());
        run(&mut document, Command::CreateGroup { objects, text });
        for given in [&ids[..], &[ids[0], ids[2], ids[3]]] {
            let mut document = document.clone();
            run(&mut document, turn(given, Around::Origins, USUAL));
            assert_near(place(&document, ids[0]).position, [0.0; 3]);
            assert_near(place(&document, ids[1]).position, [0.0, 4.0, 0.0]);
            assert_near(place(&document, ids[2]).position, [10.0, -2.0, 0.0]);
            assert_near(place(&document, ids[3]).position, [10.0, 2.0, 0.0]);
        }
    }

    #[test]
    fn axes_can_be_those_of_an_object() {
        // The Z axis of the first cube points along -Y of the world.
        let (mut document, ids) = row(2);
        set_degrees(&mut document, ids[0], [90.0, 0.0, 0.0]);
        let mut of = document.clone();
        let others = &ids[1..];
        let axes = (None, Some(ids[0]));
        run(&mut of, turn(others, Around::Origins, axes));
        assert_near(place(&of, ids[1]).apply(Z), [3.0, 0.0, 0.0]);

        // Each around its own: the first one spins in place, the second one around Z.
        run(&mut document, turn(&ids, Around::Origins, OWN));
        assert_near(place(&document, ids[0]).apply(Z), [0.0, -1.0, 0.0]);
        assert_near(
            place(&document, ids[1]).apply([1.0, 0.0, 0.0]),
            [4.0, 1.0, 0.0],
        );
        let missing = ObjectId(99);
        let command = turn(&ids, Around::Pivot, (None, Some(missing)));
        let refused = command.apply(&mut document);
        assert_eq!(refused, Err(CoreError::ObjectNotFound(missing)));
    }

    #[test]
    fn stretching_along_the_world_keeps_right_angles() {
        let (mut document, ids) = row(2);
        set_degrees(&mut document, ids[1], [0.0, 0.0, 90.0]);
        let twice = [2.0, 1.0, 1.0];
        let along = |axes| stretch(&ids, twice, Around::Origins, axes);
        let mut own = document.clone();
        run(&mut own, along(USUAL));
        assert_eq!(place(&own, ids[1]).scale, twice);
        let mut world = document.clone();
        run(&mut world, along(WORLD));
        assert_eq!(place(&world, ids[0]).scale, twice);
        assert_near(place(&world, ids[1]).scale, [1.0, 2.0, 1.0]);
        let mut of = document.clone();
        run(&mut of, along((None, Some(ids[1]))));
        assert_near(place(&of, ids[0]).scale, [1.0, 2.0, 1.0]);
        assert_near(place(&of, ids[1]).scale, twice);

        // Around a common place the gaps grow along the world, too.
        run(&mut document, stretch(&ids, twice, Around::Middle, WORLD));
        assert_near(place(&document, ids[0]).position, [-2.0, 0.0, 0.0]);
        assert_near(place(&document, ids[1]).position, [6.0, 0.0, 0.0]);

        // By the same factor in all directions the rotation makes no difference.
        set_degrees(&mut document, ids[0], [10.0, 50.0, 30.0]);
        let scale = place(&document, ids[0]).scale;
        let all = stretch(&ids, [3.0; 3], Around::Origins, WORLD);
        run(&mut document, all);
        assert_near(place(&document, ids[0]).scale, scale.map(|it| it * 3.0));
    }

    #[test]
    fn impossible_factors_are_refused_along_any_axes() {
        let (document, ids) = row(1);
        for axes in [USUAL, WORLD, (None, Some(ids[0]))] {
            for factor in [[0.0, 1.0, 1.0], [-1.0, 1.0, 1.0], [f32::NAN, 1.0, 1.0]] {
                let command = stretch(&ids, factor, Around::Pivot, axes);
                let refused = command.apply(&mut document.clone());
                assert_eq!(refused, Err(CoreError::ObjectOutOfRange), "{command:?}");
            }
        }
    }
}
