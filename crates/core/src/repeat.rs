//! "Once more": the last command, now with what is selected.

use crate::command::Command;
use crate::document::{Document, ObjectId};
use crate::error::CoreError;
use crate::mesh::Bounds;

impl Command {
    /// The same action for the selection of `now`; `before` is the document in which this
    /// command was carried out. Refused for what makes no sense twice, such as importing a file.
    pub(crate) fn again(&self, before: &Document, now: &Document) -> Result<Self, CoreError> {
        let selected: Vec<ObjectId> = now.selection().iter().copied().collect();
        let mut command = self.clone();
        match &mut command {
            Self::AddObject {
                shape,
                position,
                on,
            } => {
                let [x, y, z] = *position;
                let [x, y, ground] = now.place_for(shape, [x, y])?;
                // Beside the last one there may be nothing any more on which it could stand.
                let z = if on.take().is_some() { ground } else { z };
                *position = [x, y, z];
            }
            Self::AddText { text, position } => {
                let [x, y, z] = *position;
                let [x, y, _] = now.place_for_text(text, [x, y])?;
                *position = [x, y, z];
            }
            Self::AddOutline {
                outline,
                position,
                degrees,
            } => *position = now.place_for_outline(outline, *position, *degrees)?,
            Self::PasteObjects { clip, offset } => *offset = now.offset_for_clip(clip)?,
            Self::AddSaved { clip, offset, .. } => *offset = now.offset_near(clip, *offset)?,
            Self::RotateObjects {
                objects,
                pivot,
                axes_of,
                ..
            }
            | Self::ResizeObjects {
                objects,
                pivot,
                axes_of,
                ..
            } => {
                // The same place in what is selected now as it had in what was changed then.
                let (old, new) = (sorted(objects), sorted(&selected));
                if old != new
                    && let Some(old) = before.box_around(old)?
                    && let Some(new) = now.box_around(new)?
                {
                    shift_pivot(pivot, old, new);
                }
                // Nobody expects the axes of an object that is not selected any more.
                if axes_of.is_some_and(|id| !selected.contains(&id)) {
                    *axes_of = selected.first().copied();
                }
                *objects = selected;
            }
            Self::ResizeWhole { objects, pivot, .. } => {
                let (old, new) = (sorted(objects), sorted(&selected));
                if old != new
                    && let Some(old) = before.box_around(old)?
                    && let Some(new) = now.box_around(new)?
                {
                    shift_pivot(pivot, old, new);
                }
                *objects = selected;
            }
            Self::AttachObjects { objects, to } => {
                *objects = selected.into_iter().filter(|id| id != to).collect();
            }
            Self::AlignObjects {
                objects, anchor, ..
            } => {
                // Nothing lines up any more with what is not selected.
                *anchor = anchor.filter(|id| selected.contains(id));
                *objects = selected;
            }
            // These change what is selected while editing, wherever that is now.
            Self::RotateElements { pivot, .. }
            | Self::ResizeElements { pivot, .. }
            | Self::ShearElements { pivot, .. } => {
                if let Some(old) = before.box_around_marked()?
                    && let Some(new) = now.box_around_marked()?
                {
                    shift_pivot(pivot, old, new);
                }
            }
            // Around the same axis again; that of another object is where it was in the first one.
            Self::SpinElements { pivot, .. } => {
                if let Some(pivot) = pivot {
                    let (old, new) = (origin(before)?, origin(now)?);
                    for ((pivot, old), new) in pivot.iter_mut().zip(old).zip(new) {
                        *pivot += new - old;
                    }
                }
            }
            // Through what is selected now; the edge of that time may be gone.
            Self::CutLoop { edge, .. } => *edge = None,
            // What is selected now, and not what somebody pointed at.
            Self::PaintFaces { faces, .. } | Self::PaintFacesSaved { faces, .. } => *faces = None,
            Self::MoveElements { .. }
            | Self::InflateElements { .. }
            | Self::RelaxElements { .. }
            | Self::ElementsToSphere { .. }
            | Self::ScatterElements { .. }
            | Self::Triangulate { .. }
            | Self::JoinTriangles { .. }
            | Self::SplitElements {}
            | Self::RipElements { .. }
            | Self::Bisect { .. }
            | Self::Symmetrize { .. }
            | Self::SlideEdges { .. }
            | Self::SlidePoints { .. }
            | Self::BevelEdges { .. }
            | Self::ExtrudeElements { .. }
            | Self::InsetFaces { .. }
            | Self::MergePoints { .. }
            | Self::FillGap { .. }
            | Self::BridgeEdges { .. }
            | Self::MergeNearPoints { .. }
            | Self::DeleteLoose {}
            | Self::CloseHoles { .. }
            | Self::DissolveFlat { .. }
            | Self::SubdivideElements { .. }
            | Self::UnsubdivideFaces { .. }
            | Self::DeleteElements {}
            | Self::DissolveElements {}
            | Self::FlipFaces {}
            | Self::FixFacing {}
            | Self::SetFacesSmooth { .. }
            | Self::TextureFaces { .. }
            | Self::MarkSharp { .. }
            | Self::SetSeam { .. }
            | Self::TransformPlaces { .. }
            | Self::SeparateFaces {} => {}
            Self::JoinObjects { objects, into } | Self::CombineObjects { objects, into, .. } => {
                *into = *selected.first().ok_or(CoreError::NothingSelected)?;
                *objects = selected;
            }
            Self::DeleteObjects { objects }
            | Self::SetImageLook { objects, .. }
            | Self::ImagesToPlanes { objects }
            | Self::DuplicateObjects { objects, .. }
            | Self::MoveObjects { objects, .. }
            | Self::DropToGround { objects }
            | Self::PlaceObjects { objects, .. }
            | Self::DistributeObjects { objects, .. }
            | Self::CreateGroup { objects, .. }
            | Self::DissolveGroups { objects }
            | Self::DetachObjects { objects }
            | Self::SetOrigin { objects, .. }
            | Self::ApplyTransform { objects, .. }
            | Self::MakeUnique { objects }
            | Self::SetObjectsSmooth { objects, .. }
            | Self::SmoothByAngle { objects, .. }
            | Self::PaintObjects { objects, .. }
            | Self::TextureObjects { objects, .. }
            | Self::PaintObjectsSaved { objects, .. }
            | Self::UnwrapObjects { objects, .. }
            | Self::PackPlaces { objects }
            | Self::RefineObjects { objects, .. }
            | Self::RepairObjects { objects, .. }
            | Self::AddModifier { objects, .. }
            | Self::SetModifier { objects, .. }
            | Self::SetModifierEnabled { objects, .. }
            | Self::MoveModifier { objects, .. }
            | Self::RemoveModifier { objects, .. }
            | Self::MakeModifierPermanent { objects, .. }
            | Self::SetHole { objects, .. }
            | Self::SetVisible { objects, .. } => *objects = selected,
            Self::SetPosition { object, .. }
            | Self::SetRotation { object, .. }
            | Self::SetTransform { object, .. }
            | Self::SetSize { object, .. }
            | Self::SetText { object, .. }
            | Self::RenameObject { object, .. } => match selected[..] {
                [] => return Err(CoreError::NothingSelected),
                [one] => *object = one,
                _ => return Err(CoreError::NothingToRepeat),
            },
            // The places of a path are on the mesh of that time, and so is a point to go to. A
            // brush went over the screen as it was then.
            Self::Knife { .. }
            | Self::PaintPoints { .. }
            | Self::WeldPoints { .. }
            | Self::ImportObjects { .. }
            | Self::AddImage { .. }
            | Self::RenameGroup { .. }
            | Self::AddMaterial { .. }
            | Self::SetMaterial { .. }
            | Self::RenameMaterial { .. }
            | Self::RemoveMaterial { .. }
            | Self::StartEditing { .. }
            | Self::StopEditing {}
            | Self::SelectElements { .. }
            | Self::SelectBy { .. }
            | Self::SelectKind { .. }
            | Self::SelectTrait { .. }
            | Self::SelectSimilar { .. }
            | Self::SelectPath {}
            | Self::SelectEvery { .. }
            | Self::SetMirror { .. }
            | Self::SetSelection { .. } => {
                return Err(CoreError::NothingToRepeat);
            }
        }
        Ok(command)
    }
}

/// Moves the pivot along with the middle of what is changed.
fn shift_pivot(pivot: &mut [f32; 3], old: Bounds, new: Bounds) {
    for (axis, pivot) in pivot.iter_mut().enumerate() {
        *pivot += f32::midpoint(new.min[axis], new.max[axis])
            - f32::midpoint(old.min[axis], old.max[axis]);
    }
}

/// Where the object that is being edited has its origin.
fn origin(document: &Document) -> Result<[f32; 3], CoreError> {
    let object = document.object(document.editing()?.object)?;
    Ok(object.transform.position)
}

fn sorted(ids: &[ObjectId]) -> Vec<ObjectId> {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{ElementKind, SelectBy};
    use crate::frames::Around;
    use crate::session::Session;
    use crate::shapes::Shape;

    const CUBE: Shape = Shape::Cube { size: 1.0 };

    fn session() -> (Session, ObjectId) {
        let session = Session::new(Document::with_starting_cube().unwrap());
        let id = session.document().object_ids().next().unwrap();
        (session, id)
    }

    fn select(session: &mut Session, objects: &[ObjectId]) {
        let objects = objects.to_vec();
        session.execute(Command::SetSelection { objects }).unwrap();
    }

    fn places(session: &Session) -> Vec<[f32; 3]> {
        let infos = session.document().object_infos().unwrap().into_iter();
        let round = |value: f32| (value * 1e4).round() / 1e4;
        infos
            .map(|info| info.transform.position.map(round))
            .collect()
    }

    #[test]
    fn duplicating_again_makes_a_row() {
        let (mut session, id) = session();
        let copy = Command::DuplicateObjects {
            objects: vec![id],
            offset: [1.5, 0.0, 0.0],
            linked: false,
        };
        session.execute(copy).unwrap();
        session.repeat_last().unwrap();
        session.repeat_last().unwrap();
        let expected = [0.0, 1.5, 3.0, 4.5].map(|x| [x, 0.0, 0.0]);
        assert_eq!(places(&session), expected);
        // Every repetition is a step of its own.
        session.undo().unwrap().unwrap();
        assert_eq!(places(&session).len(), 3);
    }

    #[test]
    fn the_same_action_works_on_another_object() {
        let (mut session, first) = session();
        let position = [4.0, 0.0, 0.0];
        let add = Command::AddObject {
            shape: CUBE,
            position,
            on: None,
        };
        session.execute(add).unwrap();
        let second = *session.document().selection().first().unwrap();
        // A quarter turn around the right side of the first cube.
        let turn = Command::RotateObjects {
            objects: vec![first],
            axis: [0.0, 0.0, 1.0],
            angle: std::f32::consts::FRAC_PI_2,
            pivot: [0.5, 0.0, 0.0],
            around: Around::Pivot,
            axes: None,
            axes_of: None,
        };
        session.execute(turn).unwrap();
        select(&mut session, &[second]);
        session.repeat_last().unwrap();
        assert_eq!(places(&session), [[0.5, -0.5, 0.0], [4.5, -0.5, 0.0]]);

        // On the same object the pivot must not wander.
        select(&mut session, &[first]);
        for _ in 0..4 {
            session.repeat_last().unwrap();
        }
        let place = places(&session)[0];
        assert!(
            (place[0] - 0.5).abs() < 1.1 && place[1].abs() < 1.1,
            "{place:?}"
        );
    }

    #[test]
    fn what_is_selected_now_gives_the_axes() {
        let (mut session, first) = session();
        for x in [4.0, 8.0] {
            let position = [x, 0.0, 0.0];
            let shape = CUBE;
            session.execute(Command::add(shape, position)).unwrap();
        }
        let ids: Vec<_> = session.document().object_ids().collect();
        let degrees = [0.0, 0.0, 45.0];
        let object = first;
        session
            .execute(Command::SetRotation { object, degrees })
            .unwrap();
        let stretch = |axes_of| Command::ResizeObjects {
            objects: ids[..2].to_vec(),
            factor: [2.0, 1.0, 1.0],
            pivot: [0.0; 3],
            around: Around::Middle,
            axes: None,
            axes_of: Some(axes_of),
        };
        session.execute(stretch(first)).unwrap();
        select(&mut session, &ids[2..]);
        session.repeat_last().unwrap();
        // It is not turned, so along its own axes it gets longer in only one direction.
        let infos = session.document().object_infos().unwrap();
        assert_eq!(infos[2].transform.scale, [2.0, 1.0, 1.0]);

        // The one that was meant goes on being meant as long as it is among them.
        session.execute(stretch(ids[1])).unwrap();
        select(&mut session, &ids);
        session.repeat_last().unwrap();
        let last = session.history().undo;
        let Some(Command::ResizeObjects { axes_of, .. }) = last else {
            panic!("{last:?}");
        };
        assert_eq!(axes_of, Some(ids[1]));
    }

    #[test]
    fn shapes_are_added_where_there_is_room() {
        let (mut session, _) = session();
        let position = [0.0, 3.0, 2.0];
        let add = Command::AddObject {
            shape: CUBE,
            position,
            on: None,
        };
        session.execute(add).unwrap();
        session.repeat_last().unwrap();
        let places = places(&session);
        assert_ne!(places[2], places[1]);
        assert_eq!(places[2][2], 2.0);
    }

    #[test]
    fn while_editing_only_what_was_done_to_parts_is_repeated() {
        let (mut session, id) = session();
        let add = Command::AddObject {
            shape: CUBE,
            position: [3.0, 0.0, 0.0],
            on: None,
        };
        session.execute(add).unwrap();
        let kind = ElementKind::Faces;
        session
            .execute(Command::StartEditing { object: id, kind })
            .unwrap();
        // Another object would end the editing, and deleting would take the edited one away.
        assert_eq!(session.repeat_last(), Err(CoreError::NothingToRepeat));
        assert!(session.document().editing().is_ok());

        session
            .execute(Command::SelectBy { by: SelectBy::All })
            .unwrap();
        session
            .execute(Command::InflateElements {
                distance: 0.1,
                soft: None,
            })
            .unwrap();
        session.repeat_last().unwrap();
        let last = session.history().undo;
        assert!(
            matches!(last, Some(Command::InflateElements { .. })),
            "{last:?}"
        );
    }

    #[test]
    fn some_things_cannot_be_repeated() {
        let (mut session, id) = session();
        assert_eq!(session.repeat_last(), Err(CoreError::NothingToRepeat));
        let text = "Masa".to_owned();
        session
            .execute(Command::RenameObject { object: id, text })
            .unwrap();
        assert_eq!(session.repeat_last(), Err(CoreError::NothingSelected));
        let (objects, offset) = (vec![id], [1.0; 3]);
        session
            .execute(Command::MoveObjects { objects, offset })
            .unwrap();
        assert_eq!(session.repeat_last(), Err(CoreError::NothingSelected));
    }
}
