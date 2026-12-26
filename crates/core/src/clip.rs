//! Objects taken out of a document, to be put into this one or another one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

use crate::document::{Document, GroupId, ImageId, MeshId, Object, ObjectId};
use crate::error::CoreError;
use crate::image::{Card, ImageError};
use crate::journal::Patch;
use crate::relations::Group;

/// A small document of its own: the objects with their geometry, their groups and what is
/// attached to what. As JSON it looks like the difference to an empty document.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Clip(Arc<Document>);

impl Clip {
    pub fn document(&self) -> &Document {
        &self.0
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
            session
                .execute(Command::AddObject { shape, position })
                .unwrap();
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
}
