//! What belongs together. Objects in a group are chosen and handled as one. An object that is
//! attached to another one follows it, but can still be moved on its own.
//!
//! Every place and rotation stays in world space. That keeps queries and exports simple, and a
//! turned part of a stretched whole never gets skewed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::document::{Document, GroupId, Object, ObjectId, ObjectName};
use crate::error::CoreError;
use crate::image;
use crate::mesh::Bounds;
use crate::transform::Transform;

/// i18n key of the default name of a group.
pub(crate) const GROUP_NAME: &str = "object.group";

/// It exists only as long as something is in it, and it does not know its members: they name it.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub name: ObjectName,
    /// The group that this one is a part of.
    pub parent: Option<GroupId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct GroupInfo {
    pub id: GroupId,
    pub name: ObjectName,
    /// The group that this one is a part of.
    pub parent: Option<GroupId>,
}

impl Document {
    /// Oldest first.
    pub fn group_infos(&self) -> Vec<GroupInfo> {
        let info = |(id, group): (GroupId, &Arc<Group>)| GroupInfo {
            id,
            name: group.name.clone(),
            parent: group.parent,
        };
        self.groups().map(info).collect()
    }

    /// The groups around something in `group`, the innermost first.
    fn groups_from(&self, group: Option<GroupId>) -> impl Iterator<Item = GroupId> + '_ {
        std::iter::successors(group, |&id| self.group(id).ok()?.parent)
    }

    pub(crate) fn groups_around(&self, id: ObjectId) -> impl Iterator<Item = GroupId> + '_ {
        self.groups_from(self.object(id).ok().and_then(|object| object.group))
    }

    /// Everything in every group, however deep. Groups that nothing is in are missing.
    pub(crate) fn members(&self) -> BTreeMap<GroupId, BTreeSet<ObjectId>> {
        let mut members: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
        for id in self.object_ids() {
            for group in self.groups_around(id) {
                members.entry(group).or_default().insert(id);
            }
        }
        members
    }

    /// The groups of which `ids` has everything that can be seen. Hidden objects are never
    /// selected, so they cannot be asked for.
    pub(crate) fn whole_groups(&self, ids: &BTreeSet<ObjectId>) -> BTreeSet<GroupId> {
        let is_there = |id: &ObjectId| {
            ids.contains(id) || !self.object(*id).is_ok_and(|object| object.visible)
        };
        let members = self.members().into_iter();
        members
            .filter(|(_, members)| members.iter().all(is_there) && !members.is_disjoint(ids))
            .map(|(group, _)| group)
            .collect()
    }

    /// What a click on these objects selects: they and everything visible in the outermost
    /// groups around them, except for locked cards.
    pub fn with_groups(&self, ids: &[ObjectId]) -> Result<Vec<ObjectId>, CoreError> {
        let mut all = BTreeSet::new();
        let mut groups = BTreeSet::new();
        for &id in ids {
            self.object(id)?;
            all.insert(id);
            groups.extend(self.groups_around(id).last());
        }
        if !groups.is_empty() {
            let is_locked = |object: &Object| object.image.is_some_and(|card| card.look.locked);
            let there = self.visible_objects();
            let clickable = there.filter(|(_, object)| !is_locked(object));
            all.extend(clickable.map(|(id, _)| id).filter(|&id| {
                let outermost = self.groups_around(id).last();
                outermost.is_some_and(|group| groups.contains(&group))
            }));
        }
        Ok(all.into_iter().collect())
    }

    /// Adds what is attached to these objects, and what is attached to that.
    pub(crate) fn with_followers(&self, mut ids: BTreeSet<ObjectId>) -> BTreeSet<ObjectId> {
        let mut followers: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
        for (id, object) in self.objects() {
            if let Some(leader) = object.follows {
                followers.entry(leader).or_default().push(id);
            }
        }
        if followers.is_empty() {
            return ids;
        }
        let mut open: Vec<ObjectId> = ids.iter().copied().collect();
        while let Some(id) = open.pop() {
            let new = followers.get(&id).into_iter().flatten();
            open.extend(new.copied().filter(|&follower| ids.insert(follower)));
        }
        ids
    }

    /// Splits `ids` into what must keep its shape: a whole group is one unit, and so are an
    /// object and everything that follows it. The units include followers that are not in `ids`.
    pub(crate) fn units(&self, ids: &BTreeSet<ObjectId>) -> Vec<BTreeSet<ObjectId>> {
        let whole = self.whole_groups(ids);
        // Leads from every object to an older one of its unit; the oldest one leads to itself.
        let mut unit_of: BTreeMap<ObjectId, ObjectId> = ids.iter().map(|&id| (id, id)).collect();
        let mut first_in: BTreeMap<GroupId, ObjectId> = BTreeMap::new();
        for &id in ids {
            let group = self.groups_around(id).filter(|id| whole.contains(id));
            let same_group = group
                .last()
                .map(|group| *first_in.entry(group).or_insert(id));
            let mut leaders = self.leaders_from(id).skip(1);
            let leader = leaders.find(|leader| ids.contains(leader));
            for other in [same_group, leader].into_iter().flatten() {
                let (a, b) = (find(&unit_of, id), find(&unit_of, other));
                unit_of.insert(a.max(b), a.min(b));
            }
        }
        let mut units: BTreeMap<ObjectId, BTreeSet<ObjectId>> = BTreeMap::new();
        for &id in ids {
            units.entry(find(&unit_of, id)).or_default().insert(id);
        }
        let units = units.into_values();
        units.map(|unit| self.with_followers(unit)).collect()
    }

    /// The real extent of everything together; `None` without any points.
    pub(crate) fn exact_bounds_of(
        &self,
        ids: impl IntoIterator<Item = ObjectId>,
    ) -> Result<Option<Bounds>, CoreError> {
        let mut all: Option<Bounds> = None;
        for id in ids {
            if let Some(bounds) = self.exact_bounds(id)? {
                all = Some(all.map_or(bounds, |all| all.joined(bounds)));
            }
        }
        Ok(all)
    }

    /// Every way to give an object another size ends here: a card keeps its proportions.
    pub(crate) fn transform_object(
        &mut self,
        id: ObjectId,
        to: Transform,
    ) -> Result<(), CoreError> {
        let object = self.object_mut(id)?;
        object.transform = match object.image {
            Some(_) => image::in_proportion(object.transform, to),
            None => to,
        };
        Ok(())
    }

    /// Puts an object somewhere else and takes along what follows it.
    pub(crate) fn place(&mut self, id: ObjectId, to: Transform) -> Result<(), CoreError> {
        let from = self.object(id)?.transform;
        for follower in self.with_followers([id].into()) {
            let transform = match follower == id {
                true => to.restored()?,
                false => self.object(follower)?.transform.carried(from, to)?,
            };
            self.transform_object(follower, transform)?;
        }
        Ok(())
    }

    /// Makes a group inside the innermost group that has all of `ids` and more. Groups that are
    /// in `ids` as a whole stay together in it.
    pub(crate) fn make_group(
        &mut self,
        ids: &BTreeSet<ObjectId>,
        custom: Option<String>,
    ) -> Result<GroupId, CoreError> {
        if ids.len() < 2 {
            return Err(CoreError::TooFewSelected { needed: 2 });
        }
        let whole = self.whole_groups(ids);
        let outside = |id| self.groups_around(id).filter(|id| !whole.contains(id));
        let mut common: Option<Vec<GroupId>> = None;
        for &id in ids {
            let around: Vec<_> = outside(id).collect();
            common = Some(match common {
                Some(common) => common.into_iter().filter(|g| around.contains(g)).collect(),
                None => around,
            });
        }
        let parent = common.and_then(|common| common.first().copied());

        // Whole groups go in as they are; only the outermost ones, the others are inside them.
        let outermost = |id| {
            self.groups_around(id)
                .filter(|id| whole.contains(id))
                .last()
        };
        let groups: BTreeSet<_> = ids.iter().filter_map(|&id| outermost(id)).collect();
        let single: Vec<_> = ids.iter().filter(|&&id| outermost(id).is_none()).collect();
        if groups.len() + single.len() < 2 {
            return Err(CoreError::AlreadyGrouped);
        }
        let name = ObjectName::new(GROUP_NAME, custom);
        let new = self.add_group(Group { name, parent });
        for &id in single {
            self.object_mut(id)?.group = Some(new);
        }
        for id in groups {
            self.group_mut(id)?.parent = Some(new);
        }
        self.drop_empty_groups();
        Ok(new)
    }

    /// Takes the outermost groups apart of which `ids` has everything. Objects that are only a
    /// part of their group leave it.
    pub(crate) fn dissolve_groups(&mut self, ids: &BTreeSet<ObjectId>) -> Result<(), CoreError> {
        let whole = self.whole_groups(ids);
        let mut opened = BTreeSet::new();
        for &id in ids {
            let outermost = self
                .groups_around(id)
                .filter(|id| whole.contains(id))
                .last();
            match (outermost, self.object(id)?.group) {
                (Some(group), _) => {
                    opened.insert(group);
                }
                (None, Some(group)) => {
                    let outer = self.group(group)?.parent;
                    self.object_mut(id)?.group = outer;
                    opened.insert(group);
                }
                (None, None) => {}
            }
        }
        if opened.is_empty() {
            return Err(CoreError::NotGrouped);
        }
        for group in opened.intersection(&whole) {
            let outer = self.group(*group)?.parent;
            let objects: Vec<_> = self.object_ids().collect();
            for id in objects {
                if self.object(id)?.group == Some(*group) {
                    self.object_mut(id)?.group = outer;
                }
            }
            let inner: Vec<_> = self.groups().map(|(id, _)| id).collect();
            for id in inner {
                if self.group(id)?.parent == Some(*group) {
                    self.group_mut(id)?.parent = outer;
                }
            }
        }
        self.drop_empty_groups();
        Ok(())
    }

    pub(crate) fn attach(
        &mut self,
        ids: &BTreeSet<ObjectId>,
        to: ObjectId,
    ) -> Result<(), CoreError> {
        self.object(to)?;
        if self.with_followers(ids.clone()).contains(&to) {
            return Err(CoreError::FollowsItself);
        }
        for &id in ids {
            self.object_mut(id)?.follows = Some(to);
        }
        Ok(())
    }

    pub(crate) fn detach(&mut self, ids: &BTreeSet<ObjectId>) -> Result<(), CoreError> {
        let mut was_attached = false;
        for &id in ids {
            if self.object(id)?.follows.is_some() {
                self.object_mut(id)?.follows = None;
                was_attached = true;
            }
        }
        match was_attached {
            true => Ok(()),
            false => Err(CoreError::NotAttached),
        }
    }

    /// Joining objects could tie them in a circle in version 0.1.0, and what was saved then must
    /// still open. One of them lets go.
    pub(crate) fn untie_circles(&mut self) {
        let ids: Vec<_> = self.object_ids().collect();
        for &id in &ids {
            let mut leaders = self.leaders_from(id).skip(1).take(ids.len());
            let is_tied = leaders.any(|leader| leader == id);
            drop(leaders);
            if is_tied && let Ok(object) = self.object_mut(id) {
                object.follows = None;
            }
        }
    }

    /// Whether following from one to the next always comes to an end.
    pub(crate) fn has_no_circles(&self) -> bool {
        // A way that is longer than there are things comes by one of them twice.
        let limit = self.groups().count();
        let mut groups = self.groups().map(|(id, _)| self.groups_from(Some(id)));
        let groups_end = groups.all(|way| way.take(limit + 1).count() <= limit);
        let limit = self.object_ids().count();
        let mut leaders = self.object_ids().map(|id| self.leaders_from(id));
        groups_end && leaders.all(|way| way.take(limit + 1).count() <= limit)
    }

    /// The object itself, what it follows, what that follows…
    pub(crate) fn leaders_from(&self, id: ObjectId) -> impl Iterator<Item = ObjectId> + '_ {
        std::iter::successors(Some(id), |&id| self.object(id).ok()?.follows)
    }
}

fn find(unit_of: &BTreeMap<ObjectId, ObjectId>, mut id: ObjectId) -> ObjectId {
    while let Some(&next) = unit_of.get(&id).filter(|&&next| next != id) {
        id = next;
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::document::ObjectInfo;
    use crate::shapes::Shape;

    fn run(document: &mut Document, command: Command) {
        command.apply(document).unwrap();
    }

    fn try_out(document: &Document, command: &Command) -> Result<(), CoreError> {
        command.apply(&mut document.clone())
    }

    /// Cubes of 1 m side by side, 2 m from middle to middle.
    fn row(count: usize) -> (Document, Vec<ObjectId>) {
        let mut document = Document::default();
        let mut ids = vec![];
        for index in 0..count {
            let shape = Shape::Cube { size: 1.0 };
            let position = [index as f32 * 2.0, 0.0, 0.0];
            run(&mut document, Command::add(shape, position));
            ids.extend(document.selection().iter().copied());
        }
        (document, ids)
    }

    fn group(document: &mut Document, ids: &[ObjectId]) -> GroupId {
        let (objects, text) = (ids.to_vec(), String::new());
        run(document, Command::CreateGroup { objects, text });
        GroupId(document.last_id())
    }

    fn attach(document: &mut Document, objects: &[ObjectId], to: ObjectId) {
        let objects = objects.to_vec();
        run(document, Command::AttachObjects { objects, to });
    }

    fn info(document: &Document, id: ObjectId) -> ObjectInfo {
        let mut infos = document.object_infos().unwrap().into_iter();
        infos.find(|info| info.id == id).unwrap()
    }

    fn place(document: &Document, id: ObjectId) -> [f32; 3] {
        let place = info(document, id).transform.position;
        place.map(|value| (value * 1e4).round() / 1e4)
    }

    fn parents(document: &Document) -> Vec<Option<GroupId>> {
        let infos = document.group_infos().into_iter();
        infos.map(|group| group.parent).collect()
    }

    #[test]
    fn joining_never_ties_an_object_to_itself() {
        // 0 hangs on 1, 1 on 2, 2 on 3, 3 on 4.
        for joined in [[0, 2], [0, 3], [1, 3], [0, 1], [2, 4]] {
            for into in joined {
                let (mut document, ids) = row(5);
                for pair in ids.windows(2) {
                    attach(&mut document, &pair[..1], pair[1]);
                }
                let objects = joined.map(|it| ids[it]).to_vec();
                let into = ids[into];
                run(&mut document, Command::JoinObjects { objects, into });
                assert!(document.has_no_circles(), "{joined:?} {into:?}");
                // The whole still goes where the outermost of them went.
                let leader = ids.get(joined[1] + 1).copied();
                assert_eq!(document.object(into).unwrap().follows, leader);
            }
        }
    }

    #[test]
    fn a_click_selects_the_outermost_group() {
        let (mut document, ids) = row(5);
        group(&mut document, &ids[..2]);
        group(&mut document, &ids[..3]);
        assert_eq!(document.with_groups(&ids[1..2]).unwrap(), ids[..3]);
        assert_eq!(document.with_groups(&ids[3..4]).unwrap(), ids[3..4]);
        assert_eq!(document.with_groups(&[ids[0], ids[4]]).unwrap().len(), 4);
        // What cannot be seen is not selected along with the rest.
        let (objects, visible) = (vec![ids[0]], false);
        run(&mut document, Command::SetVisible { objects, visible });
        assert_eq!(document.with_groups(&ids[1..2]).unwrap(), ids[1..3]);
        let missing = CoreError::ObjectNotFound(ObjectId(99));
        assert_eq!(document.with_groups(&[ObjectId(99)]), Err(missing));
    }

    #[test]
    fn groups_go_into_groups_and_come_out_again() {
        let (mut document, ids) = row(5);
        let inner = group(&mut document, &ids[..2]);
        let outer = group(&mut document, &ids[..4]);
        assert_eq!(parents(&document), [Some(outer), None]);
        assert_eq!(info(&document, ids[0]).group, Some(inner));
        assert_eq!(info(&document, ids[2]).group, Some(outer));

        // Two things out of one group make a group inside it.
        let new = group(&mut document, &ids[2..4]);
        assert_eq!(document.group(new).unwrap().parent, Some(outer));
        // Out of two different groups they meet in the one around both.
        let mixed = group(&mut document, &[ids[1], ids[2]]);
        assert_eq!(document.group(mixed).unwrap().parent, Some(outer));
        assert_eq!(info(&document, ids[0]).group, Some(inner));

        let dissolve = |ids: &[ObjectId]| Command::DissolveGroups {
            objects: ids.to_vec(),
        };
        run(&mut document, dissolve(&ids[..4]));
        assert_eq!(parents(&document), [None, None, None]);
        run(&mut document, dissolve(&ids[1..3]));
        assert_eq!(info(&document, ids[1]).group, None);
        // A part leaves; the group of the other one goes when nothing is in it any more.
        run(&mut document, dissolve(&ids[..1]));
        run(&mut document, dissolve(&ids[3..4]));
        assert_eq!(document.group_infos(), []);
        assert_eq!(
            try_out(&document, &dissolve(&ids)),
            Err(CoreError::NotGrouped)
        );
    }

    #[test]
    fn a_part_of_an_inner_group_goes_one_level_up() {
        let (mut document, ids) = row(4);
        group(&mut document, &ids[..2]);
        let outer = group(&mut document, &ids[..3]);
        let objects = vec![ids[0]];
        run(&mut document, Command::DissolveGroups { objects });
        assert_eq!(info(&document, ids[0]).group, Some(outer));
    }

    #[test]
    fn a_group_needs_two_things() {
        let (mut document, ids) = row(3);
        group(&mut document, &ids[..2]);
        let create = |ids: &[ObjectId]| Command::CreateGroup {
            objects: ids.to_vec(),
            text: String::new(),
        };
        assert_eq!(
            try_out(&document, &create(&ids[2..])),
            Err(CoreError::TooFewSelected { needed: 2 })
        );
        assert_eq!(
            try_out(&document, &create(&ids[..2])),
            Err(CoreError::AlreadyGrouped)
        );
        assert_eq!(try_out(&document, &create(&ids)), Ok(()));
    }

    #[test]
    fn a_name_belongs_to_one_object_or_one_group() {
        let (mut document, ids) = row(4);
        let rename = Command::RenameObject {
            object: ids[0],
            text: "Masa".into(),
        };
        run(&mut document, rename);
        let first = group(&mut document, &ids[..2]);
        let (objects, text) = (ids[2..].to_vec(), "Masa".to_owned());
        run(&mut document, Command::CreateGroup { objects, text });
        let shown = |document: &Document| {
            let infos = document.group_infos().into_iter();
            let shown = infos.map(|group| (group.name.custom, group.name.number));
            shown.collect::<Vec<_>>()
        };
        let table = || Some("Masa".to_owned());
        assert_eq!(shown(&document), [(None, 1), (table(), 2)]);
        let text = " Masa ".into();
        run(&mut document, Command::RenameGroup { group: first, text });
        assert_eq!(shown(&document), [(table(), 3), (table(), 2)]);
        let (group, text) = (GroupId(99), String::new());
        assert_eq!(
            try_out(&document, &Command::RenameGroup { group, text }),
            Err(CoreError::GroupNotFound(GroupId(99)))
        );
    }

    #[test]
    fn deleting_the_last_member_ends_the_group() {
        let (mut document, ids) = row(3);
        group(&mut document, &ids[..2]);
        group(&mut document, &ids);
        let objects = ids[..2].to_vec();
        run(&mut document, Command::DeleteObjects { objects });
        assert_eq!(document.group_infos().len(), 1);
        let objects = ids[2..].to_vec();
        run(&mut document, Command::DeleteObjects { objects });
        assert_eq!(document.group_infos(), []);
    }

    #[test]
    fn followers_come_along_but_can_go_alone() {
        let (mut document, ids) = row(4);
        attach(&mut document, &[ids[1]], ids[0]);
        attach(&mut document, &[ids[2]], ids[1]);
        let shift = |id: ObjectId, y: f32| Command::MoveObjects {
            objects: vec![id],
            offset: [0.0, y, 0.0],
        };
        run(&mut document, shift(ids[0], 1.0));
        run(&mut document, shift(ids[1], 1.0));
        // Chosen together with what it follows it still moves only once.
        let (objects, offset) = (ids[..2].to_vec(), [0.0, 0.0, 1.0]);
        run(&mut document, Command::MoveObjects { objects, offset });
        let places: Vec<_> = ids.iter().map(|&id| place(&document, id)).collect();
        assert_eq!(places[0], [0.0, 1.0, 1.0]);
        assert_eq!(places[1], [2.0, 2.0, 1.0]);
        assert_eq!(places[2], [4.0, 2.0, 1.0]);
        assert_eq!(places[3], [6.0, 0.0, 0.0]);
    }

    #[test]
    fn exact_values_take_followers_along() {
        let (mut document, ids) = row(2);
        attach(&mut document, &ids[1..], ids[0]);
        let object = ids[0];
        let position = [0.0, 5.0, 0.0];
        run(&mut document, Command::SetPosition { object, position });
        assert_eq!(place(&document, ids[1]), [2.0, 5.0, 0.0]);
        let degrees = [0.0, 0.0, 90.0];
        run(&mut document, Command::SetRotation { object, degrees });
        assert_eq!(place(&document, ids[1]), [0.0, 7.0, 0.0]);
        let turned = info(&document, ids[1]).degrees;
        assert!((turned[2] - 90.0).abs() < 1e-3, "{turned:?}");
        // Twice as wide along its own X axis, which points along Y now.
        let size = [2.0, 1.0, 1.0];
        run(&mut document, Command::SetSize { object, size });
        assert_eq!(place(&document, ids[1]), [0.0, 9.0, 0.0]);
        assert_eq!(info(&document, ids[1]).size, [2.0, 1.0, 1.0]);

        let transform = Transform::default();
        let back = Command::SetTransform { object, transform };
        run(&mut document, back);
        assert_eq!(place(&document, ids[1]), [2.0, 0.0, 0.0]);
        assert_eq!(info(&document, ids[1]).size, [1.0; 3]);
    }

    #[test]
    fn nothing_can_follow_itself() {
        let (mut document, ids) = row(3);
        attach(&mut document, &[ids[1]], ids[0]);
        attach(&mut document, &[ids[2]], ids[1]);
        for (objects, to) in [(vec![ids[0]], ids[2]), (ids.clone(), ids[0])] {
            let command = Command::AttachObjects { objects, to };
            assert_eq!(try_out(&document, &command), Err(CoreError::FollowsItself));
        }
        let detach = |id: ObjectId| Command::DetachObjects { objects: vec![id] };
        run(&mut document, detach(ids[1]));
        assert_eq!(info(&document, ids[1]).follows, None);
        assert_eq!(
            try_out(&document, &detach(ids[1])),
            Err(CoreError::NotAttached)
        );
        // Whoever is left alone stays where it is.
        let objects = vec![ids[1]];
        run(&mut document, Command::DeleteObjects { objects });
        assert_eq!(info(&document, ids[2]).follows, None);
    }

    /// A table must not fall apart into a top and legs that all lie on the ground.
    #[test]
    fn a_group_drops_and_lines_up_as_one() {
        let (mut document, ids) = row(3);
        for (id, z) in [(ids[0], 1.0), (ids[1], 2.0), (ids[2], 5.0)] {
            let (objects, offset) = (vec![id], [0.0, 0.0, z]);
            run(&mut document, Command::MoveObjects { objects, offset });
        }
        group(&mut document, &ids[..2]);
        let objects = ids.clone();
        run(&mut document, Command::DropToGround { objects });
        let heights = ids.iter().map(|&id| place(&document, id)[2]);
        assert_eq!(heights.collect::<Vec<_>>(), [0.0, 1.0, 0.0]);

        let align = Command::AlignObjects {
            objects: ids.clone(),
            axis: crate::Axis::X,
            to: crate::AlignTo::Max,
            anchor: None,
        };
        run(&mut document, align);
        let rows = ids.iter().map(|&id| place(&document, id)[0]);
        assert_eq!(rows.collect::<Vec<_>>(), [2.0, 4.0, 4.0]);

        // Only a part of the group: then it is nothing special.
        let objects = vec![ids[1]];
        run(&mut document, Command::DropToGround { objects });
        assert_eq!(place(&document, ids[1])[2], 0.0);
    }

    #[test]
    fn a_follower_drops_together_with_its_leader() {
        let (mut document, ids) = row(3);
        for (id, z) in [(ids[0], 3.0), (ids[1], 1.0)] {
            let (objects, offset) = (vec![id], [0.0, 0.0, z]);
            run(&mut document, Command::MoveObjects { objects, offset });
        }
        attach(&mut document, &[ids[1]], ids[0]);
        let objects = vec![ids[0]];
        run(&mut document, Command::DropToGround { objects });
        let heights = ids.iter().map(|&id| place(&document, id)[2]);
        assert_eq!(heights.collect::<Vec<_>>(), [2.0, 0.0, 0.0]);
    }
}
