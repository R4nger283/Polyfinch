//! What belongs to an object and what to its shape: writing the transform into the geometry, and
//! giving an object a shape of its own that it shared before.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use glam::{DMat3, DQuat, DVec3, Quat, Vec3};

use super::check_range;
use super::space::exact;
use crate::document::{Document, MeshId, ObjectId};
use crate::error::CoreError;
use crate::modifiers::{self, Moved};
use crate::transform::Transform;

/// Which parts of the transform go into the geometry.
#[derive(Clone, Copy)]
pub(crate) struct Fixed {
    pub position: bool,
    pub rotation: bool,
    pub scale: bool,
}

impl Fixed {
    /// What is left of a transform.
    fn rest(self, from: Transform) -> Transform {
        let nothing = Transform::default();
        Transform {
            position: match self.position {
                true => nothing.position,
                false => from.position,
            },
            rotation: match self.rotation {
                true => nothing.rotation,
                false => from.rotation,
            },
            scale: match self.scale {
                true => nothing.scale,
                false => from.scale,
            },
        }
    }
}

/// Where the points of an object go in its own space, so that they stay in the world while its
/// transform changes.
#[derive(Clone, Copy, PartialEq)]
struct Reshape {
    turn: DMat3,
    shift: DVec3,
}

impl Reshape {
    fn new(from: Transform, to: Transform, fixed: Fixed) -> Self {
        let double = |values: [f32; 3]| Vec3::from(values).as_dvec3();
        let shrink = DMat3::from_diagonal(double(to.scale).recip());
        // Not calculated where nothing changes, so that linked copies at different places come
        // to exactly the same result.
        let turn = match fixed.rotation {
            true => turned(from),
            false => DMat3::IDENTITY,
        };
        let turn = match fixed.rotation || fixed.scale {
            true => shrink * turn * DMat3::from_diagonal(double(from.scale)),
            false => DMat3::IDENTITY,
        };
        let shift = match fixed.position {
            true => shrink * turned(to).transpose() * double(from.position),
            false => DVec3::ZERO,
        };
        Self { turn, shift }
    }

    fn moves_nothing(&self) -> bool {
        self.turn == DMat3::IDENTITY && self.shift == DVec3::ZERO
    }

    fn apply(&self, point: [f32; 3]) -> [f32; 3] {
        (self.turn * exact(point) + self.shift).as_vec3().into()
    }

    /// Equal for equal reshapes, and with an order.
    fn key(&self) -> [u64; 12] {
        let mut values = self
            .turn
            .to_cols_array()
            .into_iter()
            .chain(self.shift.to_array());
        // Adding 0 turns -0 into 0.
        std::array::from_fn(|_| (values.next().unwrap_or_default() + 0.0).to_bits())
    }
}

fn turned(transform: Transform) -> DMat3 {
    let rotation: DQuat = Quat::from_array(transform.rotation).as_dquat();
    DMat3::from_quat(rotation.normalize())
}

/// Nothing that can be seen changes its place. Objects that share a shape go on sharing it if the
/// same happens to it in all of them; otherwise those that are changed get a shape of their own,
/// and the others keep the old one.
pub(crate) fn apply_transform(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    fixed: Fixed,
) -> Result<(), CoreError> {
    type Same = (MeshId, [u64; 12]);
    let mut plans: BTreeMap<Same, (Reshape, Vec<(ObjectId, Transform)>)> = BTreeMap::new();
    for &id in ids {
        let object = document.object(id)?;
        let from = object.transform;
        let to = fixed.rest(from);
        if from != to {
            let reshape = Reshape::new(from, to, fixed);
            let plan = plans.entry((object.mesh, reshape.key()));
            plan.or_insert((reshape, vec![])).1.push((id, to));
        }
    }
    if plans.is_empty() {
        return Err(CoreError::NothingChanges);
    }
    // The mirror of editing mode stands in the origin of the object and turns with it, so it
    // would stand somewhere else afterwards.
    let mirrored = document.edit().filter(|edit| edit.mirror);
    if let Some(object) = mirrored.map(|edit| edit.object) {
        let from = document.object(object)?.transform;
        let to = fixed.rest(from);
        let is_moved = from.position != to.position || from.rotation != to.rotation;
        if ids.contains(&object) && is_moved {
            document.set_mirror(false)?;
        }
    }
    for ((mesh, _), (reshape, objects)) in plans {
        let mut own = mesh;
        if !reshape.moves_nothing() {
            let old = Arc::clone(document.mesh(mesh)?);
            let points = old.points().iter().map(|&point| reshape.apply(point));
            let new = old.with_points(points.collect())?;
            check_range(&new)?;
            let is_meant = |id| objects.iter().any(|&(object, _)| object == id);
            match has_users(document, mesh, |id| !is_meant(id)) {
                true => own = document.add_mesh(Arc::new(new)),
                false => document.replace_mesh(mesh, Arc::new(new)),
            }
        }
        for (id, to) in objects {
            if !reshape.moves_nothing() {
                let moved = Moved {
                    turn: reshape.turn,
                    shift: reshape.shift,
                };
                modifiers::follow(document, id, moved)?;
            }
            let object = document.object_mut(id)?;
            object.transform = to;
            object.mesh = own;
        }
    }
    Ok(())
}

/// Every one of the objects that shares its shape gets a copy of it, also if they share it only
/// with each other.
pub(crate) fn make_unique(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
) -> Result<(), CoreError> {
    let mut changed = false;
    for &id in ids {
        let mesh = document.object(id)?.mesh;
        if has_users(document, mesh, |other| other != id) {
            let copy = Arc::clone(document.mesh(mesh)?);
            document.object_mut(id)?.mesh = document.add_mesh(copy);
            changed = true;
        }
    }
    match changed {
        true => Ok(()),
        false => Err(CoreError::NothingChanges),
    }
}

fn has_users(document: &Document, mesh: MeshId, is_meant: impl Fn(ObjectId) -> bool) -> bool {
    let mut objects = document.objects();
    objects.any(|(id, object)| object.mesh == mesh && is_meant(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::edit::{ElementKind, Elements, SelectHow};
    use crate::mesh::MeshData;
    use crate::session::Session;
    use crate::shapes::Shape;

    fn crooked(x: f32) -> Transform {
        let transform = Transform {
            position: [x, -2.0, 1.5],
            scale: [2.0, 0.5, 3.0],
            ..Transform::default()
        };
        transform.with_degrees([20.0, -35.0, 70.0]).unwrap()
    }

    /// A shape without any symmetry, partly smooth, with a loose edge.
    fn shape() -> MeshData {
        let cone = Shape::Cone {
            radius: 0.5,
            height: 1.0,
            segments: 5,
        };
        let cone = cone.mesh().unwrap();
        let mut points = cone.points().to_vec();
        points.push([1.5, 0.25, 0.75]);
        let last = points.len() as u32 - 1;
        let mesh = MeshData::new(points, cone.face_starts().into(), cone.corners().into());
        let marks = (0..cone.face_count()).map(|face| face % 2 == 0).collect();
        let mesh = mesh.unwrap().with_loose_edges(vec![[0, last]]).unwrap();
        mesh.with_smooth(marks).unwrap()
    }

    fn session(places: &[Transform]) -> (Session, Vec<ObjectId>) {
        let mut document = Document::default();
        let add = |&place| document.add_mesh_object("shape.cone", shape(), place);
        let ids = places.iter().map(add).collect();
        (Session::new(document), ids)
    }

    fn run(session: &mut Session, command: Command) {
        session.execute(command).unwrap();
    }

    fn linked(session: &mut Session, id: ObjectId, offset: [f32; 3]) -> ObjectId {
        let objects = vec![id];
        let copy = Command::DuplicateObjects {
            objects,
            offset,
            linked: true,
        };
        run(session, copy);
        *session.document().selection().first().unwrap()
    }

    fn fix(objects: &[ObjectId], [position, rotation, scale]: [bool; 3]) -> Command {
        Command::ApplyTransform {
            objects: objects.to_vec(),
            position,
            rotation,
            scale,
        }
    }

    /// Every point of every object in the world.
    fn places(document: &Document) -> Vec<Vec<Vec3>> {
        let place = |id| {
            let transform = document.object(id).unwrap().transform;
            let points = document.mesh_of(id).unwrap().points().iter();
            points
                .map(|&point| transform.apply(point).into())
                .collect::<Vec<_>>()
        };
        document.object_ids().map(place).collect()
    }

    fn assert_same_places(before: &[Vec<Vec3>], after: &[Vec<Vec3>]) {
        assert_eq!(before.len(), after.len());
        for (before, after) in before.iter().flatten().zip(after.iter().flatten()) {
            assert!(before.abs_diff_eq(*after, 2e-5), "{before} became {after}");
        }
    }

    fn mesh_id(session: &Session, id: ObjectId) -> MeshId {
        session.document().object(id).unwrap().mesh
    }

    #[test]
    fn nothing_moves_whatever_is_applied() {
        for bits in 1..8 {
            let parts = [bits & 1 != 0, bits & 2 != 0, bits & 4 != 0];
            let (mut session, ids) = session(&[crooked(3.0), Transform::at([5.0, 0.0, 0.0])]);
            let start = session.document().clone();
            // The second one is attached to the first one, and both are a group.
            let (objects, to) = (vec![ids[1]], ids[0]);
            run(&mut session, Command::AttachObjects { objects, to });
            let (objects, text) = (ids.clone(), String::new());
            run(&mut session, Command::CreateGroup { objects, text });
            let before = session.document().clone();
            run(&mut session, fix(&ids[..1], parts));

            let document = session.document();
            assert_same_places(&places(&before), &places(document));
            let (old, new) = (before.object(ids[0]).unwrap(), document.object(ids[0]));
            let new = new.unwrap();
            let nothing = Transform::default();
            let is_reset = [
                new.transform.position == nothing.position,
                new.transform.rotation == nothing.rotation,
                new.transform.scale == nothing.scale,
            ];
            assert_eq!(is_reset, parts);
            assert_eq!((&old.name, old.group), (&new.name, new.group));
            assert_eq!(before.object(ids[1]), document.object(ids[1]));
            let mesh = document.mesh_of(ids[0]).unwrap();
            assert_eq!(mesh.validate(), Ok(()));
            assert_eq!(mesh.loose_edges(), shape().loose_edges());
            assert!((0..6).all(|face| mesh.is_smooth(face) == shape().is_smooth(face)));

            session.undo().unwrap().unwrap();
            assert_eq!(*session.document(), before);
            assert_ne!(*session.document(), start);
        }
    }

    #[test]
    fn faces_still_look_outwards() {
        let volume = |document: &Document, id: ObjectId| {
            let transform = document.object(id).unwrap().transform;
            let mesh = document.mesh_of(id).unwrap();
            let place = |point: u32| Vec3::from(transform.apply(mesh.points()[point as usize]));
            let faces = mesh.faces().map(|face| {
                let first = place(face[0]);
                let fan = face[1..].windows(2);
                fan.map(|pair| first.dot(place(pair[0]).cross(place(pair[1]))))
                    .sum::<f32>()
            });
            faces.sum::<f32>() / 6.0
        };
        let (mut session, ids) = session(&[crooked(0.0)]);
        let before = volume(session.document(), ids[0]);
        run(&mut session, fix(&ids, [true; 3]));
        assert!(before > 0.1);
        assert!((volume(session.document(), ids[0]) - before).abs() < 1e-4);
    }

    #[test]
    fn linked_copies_stay_linked_only_if_the_same_happens_to_them() {
        let (mut session, ids) = session(&[crooked(0.0)]);
        let near = linked(&mut session, ids[0], [4.0, 0.0, 0.0]);
        let far = linked(&mut session, ids[0], [8.0, 0.0, 0.0]);
        let before = places(session.document());
        let shared = mesh_id(&session, ids[0]);

        // All of them: they still share one shape, with the same id.
        run(&mut session, fix(&[ids[0], near, far], [false, true, true]));
        assert_same_places(&before, &places(session.document()));
        assert!([ids[0], near, far].map(|id| mesh_id(&session, id)) == [shared; 3]);
        session.undo().unwrap().unwrap();

        // Two of three: the third one keeps the old shape.
        run(&mut session, fix(&[ids[0], near], [false, false, true]));
        assert_same_places(&before, &places(session.document()));
        assert_eq!(mesh_id(&session, far), shared);
        assert_ne!(mesh_id(&session, near), shared);
        assert_eq!(mesh_id(&session, near), mesh_id(&session, ids[0]));
        session.undo().unwrap().unwrap();

        // At different places the same position cannot be in one shape.
        run(
            &mut session,
            fix(&[ids[0], near, far], [true, false, false]),
        );
        assert_same_places(&before, &places(session.document()));
        let meshes: BTreeSet<_> = [ids[0], near, far].map(|id| mesh_id(&session, id)).into();
        assert_eq!(meshes.len(), 3);
        // Nothing is left that nobody uses.
        assert_eq!(session.document().meshes().count(), 3);
    }

    #[test]
    fn a_last_digit_that_moving_has_changed_does_not_cut_the_link() {
        for degrees in 1_u8..90 {
            let (mut session, ids) = session(&[Transform::default()]);
            let turn = Command::RotateObjects {
                objects: vec![ids[0]],
                axis: [1.0, 2.0, 3.0],
                angle: f32::from(degrees).to_radians(),
                pivot: [0.0; 3],
                around: Default::default(),
                axes: None,
                axes_of: None,
            };
            run(&mut session, turn);
            let copy = linked(&mut session, ids[0], [2.0, 0.0, 0.0]);
            run(&mut session, fix(&[ids[0], copy], [false, true, true]));
            assert_eq!(
                mesh_id(&session, copy),
                mesh_id(&session, ids[0]),
                "{degrees}"
            );
        }
    }

    #[test]
    fn what_has_nothing_to_apply_is_refused_or_left_alone() {
        let (mut session, ids) = session(&[Transform::at([3.0, 0.0, 0.0]), crooked(0.0)]);
        let before = session.document().clone();
        for (objects, parts) in [(&ids[..1], [false, true, true]), (&ids[..], [false; 3])] {
            let result = session.execute(fix(objects, parts));
            assert_eq!(result.err(), Some(CoreError::NothingChanges));
        }
        let missing = session.execute(fix(&[ObjectId(99)], [true; 3]));
        assert_eq!(missing.err(), Some(CoreError::ObjectNotFound(ObjectId(99))));
        let nobody = session.execute(fix(&[], [true; 3]));
        assert_eq!(nobody.err(), Some(CoreError::NothingSelected));
        assert_eq!(*session.document(), before);

        let mesh = Arc::clone(session.document().mesh_of(ids[0]).unwrap());
        run(&mut session, fix(&ids, [false, true, true]));
        let same = session.document().mesh_of(ids[0]).unwrap();
        assert!(Arc::ptr_eq(&mesh, same));
    }

    #[test]
    fn too_large_results_are_refused() {
        let place = Transform {
            scale: [1e6; 3],
            ..Transform::default()
        };
        let (mut session, ids) = session(&[place]);
        let before = session.document().clone();
        let result = session.execute(fix(&ids, [false, false, true]));
        assert_eq!(result.err(), Some(CoreError::ObjectOutOfRange));
        assert_eq!(*session.document(), before);
    }

    #[test]
    fn an_edited_object_keeps_its_selection_but_not_a_mirror_that_would_move() {
        for (rotation, scale) in [(false, true), (true, true)] {
            let mut document = Document::default();
            let cube = Shape::Cube { size: 1.0 }.mesh().unwrap();
            let id = document.add_mesh_object("shape.cube", cube, crooked(1.0));
            let mut session = Session::new(document);
            let kind = ElementKind::Points;
            run(&mut session, Command::StartEditing { object: id, kind });
            run(&mut session, Command::SetMirror { on: true });
            let select = Command::SelectElements {
                elements: Elements::Points(vec![5]),
                how: SelectHow::Replace,
            };
            run(&mut session, select);
            run(&mut session, fix(&[id], [false, rotation, scale]));
            let edit = session.document().edit().unwrap();
            assert_eq!(edit.mirror, !rotation);
            // What was selected as a mirror image is selected itself then.
            assert_eq!(edit.elements.len(), 1 + usize::from(rotation));
        }
    }

    #[test]
    fn a_linked_copy_can_be_separated_again() {
        let (mut session, ids) = session(&[crooked(0.0)]);
        let copy = linked(&mut session, ids[0], [4.0, 0.0, 0.0]);
        let shared = mesh_id(&session, ids[0]);
        assert_eq!(mesh_id(&session, copy), shared);
        let before = session.document().clone();
        let unique = |objects: &[ObjectId]| Command::MakeUnique {
            objects: objects.to_vec(),
        };
        run(&mut session, unique(&[copy]));
        assert_eq!(mesh_id(&session, ids[0]), shared);
        assert_ne!(mesh_id(&session, copy), shared);
        assert_eq!(places(&before), places(session.document()));
        // Now each has its own.
        let again = session.execute(unique(&[ids[0], copy]));
        assert_eq!(again.err(), Some(CoreError::NothingChanges));

        // Changing one leaves the other alone.
        let kind = ElementKind::Faces;
        run(&mut session, Command::StartEditing { object: copy, kind });
        let elements = Elements::Faces(vec![0]);
        let how = SelectHow::Replace;
        run(&mut session, Command::SelectElements { elements, how });
        run(&mut session, Command::DeleteElements {});
        assert_eq!(**session.document().mesh_of(ids[0]).unwrap(), shape());

        for _ in 0..4 {
            session.undo().unwrap().unwrap();
        }
        assert_eq!(*session.document(), before);
        // Both at once: one of them keeps the old one.
        run(&mut session, unique(&[ids[0], copy]));
        assert_ne!(mesh_id(&session, ids[0]), mesh_id(&session, copy));
        assert_eq!(session.document().meshes().count(), 2);
    }

    #[test]
    fn parts_that_are_not_given_are_not_applied() {
        let command = fix(&[ObjectId(1)], [false, false, true]);
        let short = r#"{"name":"object.applyTransform","params":{"objects":[1],"scale":true}}"#;
        assert_eq!(serde_json::from_str::<Command>(short).unwrap(), command);
        let json = serde_json::to_string(&command).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), command);
    }

    #[test]
    fn it_can_be_adjusted_until_nothing_is_left_of_it_and_back() {
        // Its size was never changed.
        let place = Transform::at([3.0, 0.0, 0.0]);
        let (mut session, ids) = session(&[place.with_degrees([0.0, 0.0, 30.0]).unwrap()]);
        let start = session.document().clone();
        let both = fix(&ids, [false, true, true]);
        let only_size = fix(&ids, [false, false, true]);
        run(&mut session, both.clone());
        let fixed = session.document().clone();
        session.adjust_last(only_size.clone()).unwrap();
        assert_eq!(*session.document(), start);
        assert_eq!(session.history().adjustable, Some(only_size.clone()));
        session.adjust_last(both).unwrap();
        assert_eq!(*session.document(), fixed);

        // The journal goes around a step from before the file was saved. What had no effect must
        // not end the recovery there.
        let file = session.save(None).unwrap();
        session.adjust_last(only_size).unwrap();
        let (objects, offset) = (ids, [1.0, 0.0, 0.0]);
        run(&mut session, Command::MoveObjects { objects, offset });
        let mut other = Session::default();
        let recovery = other.recover(Some(&file), &session.take_journal());
        assert_eq!(recovery.unwrap().lost, 0);
        assert_eq!(other.document(), session.document());
    }
}
