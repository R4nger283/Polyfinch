//! Objects taken out of a document, to be put into this one or another one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

use crate::document::{Document, GroupId, ImageId, MeshId, Object, ObjectId, ObjectName};
use crate::error::CoreError;
use crate::evaluate::Patience;
use crate::image::{Card, ImageError};
use crate::io::ImportError;
use crate::journal::Patch;
use crate::material::{Material, MaterialId};
use crate::relations::Group;

/// A small document of its own: the objects with their geometry, their groups and what is
/// attached to what. As JSON it looks like the difference to an empty document.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Clip(Arc<Document>);

impl Clip {
    pub fn document(&self) -> &Document {
        &self.0
    }

    /// What is seen in a `.polyfinch` file. It may be a whole project.
    pub(crate) fn from_file(file: &[u8], patience: Patience) -> Result<Self, CoreError> {
        let document = Document::from_file_with(file, patience)?;
        let seen: BTreeSet<_> = document.visible_objects().map(|(id, _)| id).collect();
        if seen.is_empty() {
            return Err(ImportError::Empty.into());
        }
        Ok(document.part(&seen).into())
    }
}

impl From<Document> for Clip {
    fn from(document: Document) -> Self {
        Self(Arc::new(document))
    }
}

impl Serialize for Clip {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Patch::between(&Document::default(), &self.0).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Clip {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let patch = Patch::deserialize(deserializer)?;
        let document = patch.applied_to(&Document::default());
        Ok(document.map_err(D::Error::custom)?.into())
    }
}

/// How copies get their geometry.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Geometry {
    /// Each copy its own; nothing is really copied until one of them changes.
    Own,
    /// The same as the original: editing one edits all.
    Linked,
}

impl Document {
    /// Only these objects, with the groups of which everything is there.
    pub(crate) fn part(&self, ids: &BTreeSet<ObjectId>) -> Self {
        let whole = self.whole_groups(ids);
        let mut part = self.clone();
        part.keep_only(ids);
        for &id in ids {
            let Ok(object) = part.object_mut(id) else {
                continue;
            };
            object.follows = object.follows.filter(|leader| ids.contains(leader));
            object.group = object.group.filter(|group| whole.contains(group));
        }
        let groups: Vec<GroupId> = part.groups().map(|(id, _)| id).collect();
        for id in groups {
            if let Ok(group) = part.group_mut(id) {
                group.parent = group.parent.filter(|parent| whole.contains(parent));
            }
        }
        // Only now: a group around a whole one had something in it until then.
        part.drop_empty_groups();
        part.drop_unused_materials();
        part.drop_unused_images();
        part.select(BTreeSet::new());
        // Nothing new is calculated for this; only the numbers of the results may be others.
        part.refresh_results();
        part
    }

    /// Copies of some of its own objects. Copies of a whole group are a new group; otherwise a
    /// copy joins the group of its original and follows what the original follows.
    pub(crate) fn duplicate(
        &mut self,
        ids: &BTreeSet<ObjectId>,
        offset: [f32; 3],
        geometry: Geometry,
    ) -> Result<BTreeSet<ObjectId>, CoreError> {
        let source = self.clone();
        let whole = source.whole_groups(ids);
        let groups = self.copy_groups(&source, &whole, Some)?;
        let mut copies = BTreeMap::new();
        for &id in ids {
            let original = Object::clone(source.object(id)?);
            let mesh = match geometry {
                Geometry::Linked => original.mesh,
                Geometry::Own => self.add_mesh(Arc::clone(source.mesh(original.mesh)?)),
            };
            let group = original.group.map(|id| *groups.get(&id).unwrap_or(&id));
            let copy = self.add_object(Object {
                transform: original.transform.moved(offset)?,
                mesh,
                group,
                ..original
            });
            copies.insert(id, copy);
        }
        self.follow_like(&copies)?;
        Ok(copies.into_values().collect())
    }

    /// Adds everything that is in `other`. Its linked copies stay linked with each other.
    pub(crate) fn insert(
        &mut self,
        other: &Self,
        offset: [f32; 3],
    ) -> Result<BTreeSet<ObjectId>, CoreError> {
        let all = other.groups().map(|(id, _)| id).collect();
        let groups = self.copy_groups(other, &all, |_| None)?;
        let mut meshes: BTreeMap<MeshId, MeshId> = BTreeMap::new();
        for (id, mesh) in other.meshes() {
            meshes.insert(id, self.add_mesh(Arc::clone(mesh)));
        }
        let mut images: BTreeMap<ImageId, ImageId> = BTreeMap::new();
        for (id, image) in other.images() {
            images.insert(id, self.add_image(Arc::clone(image)));
        }
        let mut materials: BTreeMap<MaterialId, MaterialId> = BTreeMap::new();
        for (id, material) in other.materials() {
            let mut material = Material::clone(material);
            if let Some(texture) = &mut material.look.texture {
                let copied = |id| images.get(&id).copied().ok_or(ImageError::NotFound { id });
                *texture = texture.with_images(copied)?;
            }
            materials.insert(id, self.find_or_add_material(&material));
        }
        let mut added = Vec::new();
        for (id, object) in other.objects() {
            let mesh = meshes.get(&object.mesh);
            let image = object.image.map(|card| {
                let id = card.image;
                let image = images.get(&id).ok_or(ImageError::NotFound { id })?;
                Ok::<_, ImageError>(Card {
                    image: *image,
                    ..card
                })
            });
            added.push((
                id,
                Object {
                    transform: object.transform.moved(offset)?,
                    mesh: *mesh.ok_or(CoreError::MeshNotFound(object.mesh))?,
                    image: image.transpose()?,
                    palette: object.palette.map(|id| materials.get(&id).copied()),
                    group: object.group.and_then(|id| groups.get(&id).copied()),
                    ..Object::clone(object)
                },
            ));
        }
        let (old, objects): (Vec<_>, Vec<_>) = added.into_iter().unzip();
        let new = self.add_objects(objects);
        self.follow_like(&old.into_iter().zip(new.iter().copied()).collect())?;
        Ok(new)
    }

    /// The same as one thing with a name: its only object or group is called so, and several
    /// become a group. Not if a hole lies beside them: in a group it would begin to cut.
    pub(crate) fn insert_as(
        &mut self,
        other: &Self,
        offset: [f32; 3],
        name: Option<String>,
    ) -> Result<BTreeSet<ObjectId>, CoreError> {
        let ids = self.insert(other, offset)?;
        if ids.is_empty() {
            return Err(ImportError::Empty.into());
        }
        if name.is_none() {
            return Ok(ids);
        }
        let outermost = |&id: &ObjectId| self.groups_around(id).last().ok_or(id);
        let things: BTreeSet<_> = ids.iter().map(outermost).collect();
        let is_hole = |id: &ObjectId| self.object(*id).is_ok_and(|object| object.hole);
        let has_hole = things
            .iter()
            .filter_map(|it| it.as_ref().err())
            .any(is_hole);
        let named = |old: &ObjectName| ObjectName::new(&old.key, name.clone());
        match (things.first().copied(), things.len()) {
            (Some(Ok(group)), 1) => {
                let mut name = named(&self.group(group)?.name);
                name.number = self.free_number(&name, Some(group.0));
                self.group_mut(group)?.name = name;
            }
            (Some(Err(id)), 1) => {
                let mut name = named(&self.object(id)?.name);
                name.number = self.free_number(&name, Some(id.0));
                self.object_mut(id)?.name = name;
            }
            _ if has_hole => {}
            _ => {
                self.make_group(&ids, name)?;
            }
        }
        Ok(ids)
    }

    /// Answers which group became which. `outside` says what to do with a parent that is not
    /// copied.
    fn copy_groups(
        &mut self,
        source: &Self,
        ids: &BTreeSet<GroupId>,
        outside: impl Fn(GroupId) -> Option<GroupId>,
    ) -> Result<BTreeMap<GroupId, GroupId>, CoreError> {
        let mut copies = BTreeMap::new();
        for &id in ids {
            copies.insert(id, self.add_group(Group::clone(source.group(id)?)));
        }
        for &copy in copies.values() {
            let group = self.group_mut(copy)?;
            let parent = group.parent;
            group.parent = parent.and_then(|id| copies.get(&id).copied().or(outside(id)));
        }
        Ok(copies)
    }

    /// Copies, which still refer to what their originals refer to, refer to each other if they can:
    /// what they follow, and the partners of their effects.
    fn follow_like(&mut self, copies: &BTreeMap<ObjectId, ObjectId>) -> Result<(), CoreError> {
        let copy_of = |id: Option<ObjectId>| id.and_then(|id| copies.get(&id)).copied();
        for &copy in copies.values() {
            let object = self.object(copy)?;
            let leader = copy_of(object.follows);
            let partners = object.modifiers.iter();
            let partners: Vec<_> = partners.map(|it| copy_of(it.modifier.partner())).collect();
            if leader.is_some() || partners.iter().any(Option::is_some) {
                let object = self.object_mut(copy)?;
                object.follows = leader.or(object.follows);
                for (step, partner) in object.modifiers.iter_mut().zip(partners) {
                    if partner.is_some() {
                        step.modifier.set_partner(partner);
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::session::Session;
    use crate::shapes::Shape;

    /// A lamp: base and arm are a group, the shade follows the arm, a cube stands beside it.
    /// Base and shade are linked copies.
    fn lamp() -> (Session, Vec<ObjectId>) {
        let mut session = Session::default();
        let mut ids = vec![];
        for x in [0.0, 1.0, 5.0] {
            let shape = Shape::Cube { size: 1.0 };
            let position = [x, 0.0, 0.0];
            session.execute(Command::add(shape, position)).unwrap();
            ids.extend(session.document().selection().iter().copied());
        }
        let copy = Command::DuplicateObjects {
            objects: vec![ids[0]],
            offset: [0.0, 0.0, 2.0],
            linked: true,
        };
        session.execute(copy).unwrap();
        ids.extend(session.document().selection().iter().copied());
        let (objects, text) = (ids[..2].to_vec(), "Lamba".to_owned());
        session
            .execute(Command::CreateGroup { objects, text })
            .unwrap();
        let (objects, to) = (vec![ids[3]], ids[1]);
        session
            .execute(Command::AttachObjects { objects, to })
            .unwrap();
        (session, ids)
    }

    fn paste(session: &mut Session, clip: &Clip) -> Vec<ObjectId> {
        let command = Command::PasteObjects {
            clip: clip.clone(),
            offset: session.document().offset_for_clip(clip).unwrap(),
        };
        // It has to survive the journal.
        let json = serde_json::to_string(&command).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), command);
        session.execute(command).unwrap();
        session.document().selection().iter().copied().collect()
    }

    #[test]
    fn a_copy_keeps_everything_that_belongs_together() {
        let (mut session, ids) = lamp();
        let clip = session.copy(&[ids[0], ids[1], ids[3]]).unwrap();
        // Copied is copied, whatever happens to the original.
        let objects = ids.clone();
        session.execute(Command::DeleteObjects { objects }).unwrap();
        let new = paste(&mut session, &clip);
        let document = session.document();
        let object = |index: usize| document.object(new[index]).unwrap();
        // The place is free again.
        assert_eq!(object(1).transform.position, [1.0, 0.0, 0.0]);
        assert_eq!(object(0).group, object(1).group);
        let group = document.group(object(0).group.unwrap()).unwrap();
        assert_eq!(group.name.custom.as_deref(), Some("Lamba"));
        assert_eq!((object(2).group, object(2).follows), (None, Some(new[1])));
        assert_eq!(object(0).mesh, object(2).mesh, "still linked");
        assert_ne!(object(0).mesh, object(1).mesh);
    }

    #[test]
    fn a_group_leaves_the_one_around_it_behind() {
        let (mut session, ids) = lamp();
        // Around the lamp and the cube beside it.
        let (objects, text) = (ids[..3].to_vec(), "Masa".to_owned());
        session
            .execute(Command::CreateGroup { objects, text })
            .unwrap();
        let clip = session.copy(&ids[..2]).unwrap();
        assert_eq!(clip.document().groups().count(), 1);
        paste(&mut session, &clip);
        assert_eq!(session.document().groups().count(), 3);
    }

    #[test]
    fn the_second_copy_gets_its_own_names_and_place() {
        let (mut session, ids) = lamp();
        let clip = session.copy(&ids[..2]).unwrap();
        let new = paste(&mut session, &clip);
        let document = session.document();
        assert_eq!(document.group_infos().len(), 2);
        assert_eq!(document.group_infos()[1].name.number, 2);
        let (old, new) = (document.object(ids[0]), document.object(new[0]));
        let (old, new) = (old.unwrap(), new.unwrap());
        assert_ne!(old.transform.position, new.transform.position);
        assert_ne!(old.mesh, new.mesh);
    }

    #[test]
    fn half_a_group_is_copied_without_the_group() {
        let (session, ids) = lamp();
        let clip = session.copy(&[ids[1], ids[3]]).unwrap();
        let document = clip.document();
        assert_eq!(document.group_infos(), []);
        assert_eq!(document.object(ids[3]).unwrap().follows, Some(ids[1]));
        let clip = session.copy(&ids[3..]).unwrap();
        assert_eq!(clip.document().object(ids[3]).unwrap().follows, None);
        assert_eq!(session.copy(&[]), Err(CoreError::NothingSelected));
    }

    #[test]
    fn duplicates_make_new_groups_and_follow_each_other() {
        let (mut session, ids) = lamp();
        let duplicate = |ids: &[ObjectId]| Command::DuplicateObjects {
            objects: ids.to_vec(),
            offset: [0.0, 3.0, 0.0],
            linked: false,
        };
        session
            .execute(duplicate(&[ids[0], ids[1], ids[3]]))
            .unwrap();
        let document = session.document();
        let new: Vec<_> = document.selection().iter().copied().collect();
        let object = |id: ObjectId| document.object(id).unwrap();
        assert_eq!(document.group_infos().len(), 2);
        assert_ne!(object(new[0]).group, object(ids[0]).group);
        assert_eq!(object(new[2]).follows, Some(new[1]));

        // A single part joins its original.
        let (group, leader) = (object(ids[0]).group, object(ids[3]).follows);
        session.execute(duplicate(&[ids[0], ids[3]])).unwrap();
        let document = session.document();
        let new: Vec<_> = document.selection().iter().copied().collect();
        assert_eq!(document.object(new[0]).unwrap().group, group);
        assert_eq!(document.object(new[1]).unwrap().follows, leader);
    }

    fn selected(session: &Session) -> Vec<ObjectId> {
        session.document().selection().iter().copied().collect()
    }

    fn group_names(session: &Session) -> Vec<Option<String>> {
        let groups = session.document().group_infos().into_iter();
        groups.map(|group| group.name.custom).collect()
    }

    #[test]
    fn a_kept_shape_comes_into_another_project_as_one_named_thing() {
        let (session, ids) = lamp();
        let file = session.saved_shape(&ids[..2], None).unwrap();
        let mut other = Session::default();
        other
            .add_saved(&file, " Okuma lambası ", [3.2, -1.1])
            .unwrap();
        assert_eq!(group_names(&other), [Some("Okuma lambası".to_owned())]);
        assert_eq!(selected(&other).len(), 2);
        // Its middle is on a round place near the wanted one.
        let place = |index: usize| {
            let object = other.document().object(selected(&other)[index]);
            object.unwrap().transform.position
        };
        assert_eq!((place(0), place(1)), ([2.5, -1.0, 0.0], [3.5, -1.0, 0.0]));
        // Once more: beside the first one, under a name of its own.
        other.repeat_last().unwrap();
        let second = other.document().object(selected(&other)[0]).unwrap();
        assert_ne!(second.transform.position, [2.5, -1.0, 0.0]);
        assert_eq!(other.document().group_infos()[1].name.number, 2);
        other.undo().unwrap();
        other.undo().unwrap();
        assert_eq!(other.document().object_ids().count(), 0);
    }

    #[test]
    fn a_kept_object_stands_on_the_ground_and_stays_what_it_was() {
        let mut session = Session::default();
        let shape = Shape::Cube { size: 1.0 };
        let position = [0.3, 0.0, -7.0];
        session.execute(Command::add(shape, position)).unwrap();
        let objects = selected(&session);
        let modifier = crate::examples::TWIN;
        session
            .execute(Command::AddModifier { objects, modifier })
            .unwrap();
        let hole = Command::SetHole {
            objects: selected(&session),
            hole: true,
        };
        session.execute(hole).unwrap();
        let id = selected(&session)[0];
        let kept = session.document().object(id).unwrap().clone();
        let file = session.saved_shape(&[id], None).unwrap();

        let mut other = Session::default();
        other.add_saved(&file, "Kalıp", [0.0; 2]).unwrap();
        let id = selected(&other)[0];
        let object = other.document().object(id).unwrap();
        assert_eq!(object.name.custom.as_deref(), Some("Kalıp"));
        assert_eq!((object.hole, &object.modifiers), (true, &kept.modifiers));
        let bounds = other.document().box_around([id]).unwrap().unwrap();
        assert_eq!(bounds.min[2], 0.0);
        assert_eq!(bounds.min[0], -bounds.max[0]);
    }

    #[test]
    fn several_things_become_a_group_unless_a_hole_would_begin_to_cut() {
        let (mut session, ids) = lamp();
        // The group, the shade that belongs to it and the cube.
        let file = session.saved_shape(&ids, None).unwrap();
        let mut other = Session::default();
        other.add_saved(&file, "Köşe", [0.0; 2]).unwrap();
        let mut names = group_names(&other);
        names.sort();
        assert_eq!(names, [Some("Köşe".to_owned()), Some("Lamba".to_owned())]);
        let groups = other.document().group_infos();
        assert_eq!(groups.iter().filter(|it| it.parent.is_none()).count(), 1);

        let hole = Command::SetHole {
            objects: vec![ids[2]],
            hole: true,
        };
        session.execute(hole).unwrap();
        let file = session.saved_shape(&ids, None).unwrap();
        let mut other = Session::default();
        other.add_saved(&file, "Köşe", [0.0; 2]).unwrap();
        assert_eq!(group_names(&other), [Some("Lamba".to_owned())]);
        assert_eq!(selected(&other).len(), 4);
    }

    #[test]
    fn of_a_whole_project_only_what_is_seen_is_added() {
        let (mut session, ids) = lamp();
        let hide = Command::SetVisible {
            objects: vec![ids[2]],
            visible: false,
        };
        session.execute(hide).unwrap();
        let file = session.save_copy(None).unwrap();
        let mut other = Session::default();
        other.add_saved(&file, "", [0.0; 2]).unwrap();
        assert_eq!(other.document().object_ids().count(), 3);
        // Without a name everything keeps its own.
        assert_eq!(group_names(&other), [Some("Lamba".to_owned())]);

        let before = other.document().clone();
        let empty = Session::default().save_copy(None).unwrap();
        for (file, code) in [
            (&empty[..], "import.empty"),
            (&file[..file.len() / 2], "file.unreadable"),
            (b"nothing", "file.notPolyfinch"),
        ] {
            let refused = other.add_saved(file, "x", [0.0; 2]).unwrap_err();
            assert_eq!(refused.report().code, code);
        }
        assert_eq!(other.document(), &before);
        assert_eq!(
            session.saved_shape(&[], None),
            Err(CoreError::NothingSelected)
        );
    }
}
