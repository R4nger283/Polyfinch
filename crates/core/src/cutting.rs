//! Objects that give others their shape. A hole cuts everything solid in its group, and an effect
//! can join an object with a partner, or cut the partner out of it.
//!
//! Nothing of that is stored in the geometry. What an object looks like follows from the others
//! whenever one of them changes (`evaluate.rs`), so that a hole can still be moved, and is gone
//! when the group is dissolved.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::document::{Document, Object, ObjectId};
use crate::edit::{Combining, Other};
use crate::error::CoreError;
use crate::image::ImageError;
use crate::material::{Mixing, Palette};
use crate::mesh::{Bounds, MeshData};
use crate::modifiers::{Around, Modifier, ModifierProblem, Stack};

/// What an object is there for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Role {
    /// A part of the model.
    Solid,
    /// It is meant to cut, but there is nothing solid in a group with it.
    Hole,
    /// It is at work: a hole that cuts something, or the partner of an effect. What it does is seen
    /// in the others. It is no part of the model itself, and is drawn only while nothing but such
    /// objects is selected.
    Tool,
}

/// Which objects have to be there before others can be calculated.
#[derive(Debug, Default)]
pub(crate) struct Influences {
    /// The holes in each object, oldest first.
    pub holes: BTreeMap<ObjectId, Vec<ObjectId>>,
    /// Every object with something to calculate, after all that it needs.
    pub order: Vec<ObjectId>,
    /// They need each other, which cannot be: between two of them nothing counts.
    circles: BTreeSet<ObjectId>,
}

impl Influences {
    pub fn is_circle(&self, id: ObjectId, needed: ObjectId) -> bool {
        self.circles.contains(&id) && self.circles.contains(&needed)
    }

    pub fn holes_in(&self, id: ObjectId) -> &[ObjectId] {
        self.holes.get(&id).map_or(&[], Vec::as_slice)
    }
}

impl Object {
    /// The partners of its active effects.
    pub(crate) fn partners(&self) -> impl Iterator<Item = ObjectId> + '_ {
        let active = self.modifiers.iter().filter(|step| step.enabled);
        active.filter_map(|step| step.modifier.partner())
    }
}

impl Document {
    /// A hole cuts what is solid in the innermost group around it that has something solid. So
    /// several holes can be a group of their own first.
    fn holes_by_object(&self) -> BTreeMap<ObjectId, Vec<ObjectId>> {
        let mut found: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let holes = self.objects().filter(|(_, object)| object.hole);
        let holes: Vec<_> = holes.map(|(id, _)| id).collect();
        if holes.is_empty() {
            return found;
        }
        let is_solid = |id: &ObjectId| {
            let object = self.object(*id);
            object.is_ok_and(|object| !object.hole && object.image.is_none())
        };
        let mut solids = self.members();
        for members in solids.values_mut() {
            members.retain(is_solid);
        }
        for hole in holes {
            let inside = self.groups_around(hole).filter_map(|id| solids.get(&id));
            let inside = inside.into_iter().find(|members| !members.is_empty());
            for &id in inside.into_iter().flatten() {
                found.entry(id).or_default().push(hole);
            }
        }
        found
    }

    pub(crate) fn influences(&self) -> Influences {
        let holes = self.holes_by_object();
        let has_work = |(id, object): &(ObjectId, &Arc<Object>)| {
            object.modifiers.iter().any(|step| step.enabled) || holes.contains_key(id)
        };
        // What each of them still waits for.
        let mut open: BTreeMap<ObjectId, BTreeSet<ObjectId>> = self
            .objects()
            .filter(has_work)
            .map(|(id, object)| {
                let cuts = holes.get(&id).into_iter().flatten().copied();
                (id, object.partners().chain(cuts).collect())
            })
            .collect();
        if open.values().all(BTreeSet::is_empty) {
            let order = open.into_keys().collect();
            return Influences {
                holes,
                order,
                ..Influences::default()
            };
        }

        let with_work: BTreeSet<_> = open.keys().copied().collect();
        let mut needed_by: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
        for (&id, needs) in &mut open {
            needs.retain(|other| with_work.contains(other));
            for &other in &*needs {
                needed_by.entry(other).or_default().push(id);
            }
        }
        let (mut order, mut circles) = (vec![], BTreeSet::new());
        loop {
            let ready = open.iter().filter(|(_, needs)| needs.is_empty());
            let mut ready: BTreeSet<_> = ready.map(|(&id, _)| id).collect();
            while let Some(id) = ready.pop_first() {
                order.push(id);
                open.remove(&id);
                for user in needed_by.get(&id).into_iter().flatten() {
                    if let Some(needs) = open.get_mut(user) {
                        needs.remove(&id);
                        if needs.is_empty() {
                            ready.insert(*user);
                        }
                    }
                }
            }
            if open.is_empty() {
                break;
            }
            // Everybody waits for somebody else.
            let tied = without_ends(&open);
            for id in &tied {
                if let Some(needs) = open.get_mut(id) {
                    needs.retain(|other| !tied.contains(other));
                }
            }
            circles.extend(tied);
        }
        Influences {
            holes,
            order,
            circles,
        }
    }

    /// Like the next one, with everything as it is shown now.
    pub(crate) fn stack(&self, id: ObjectId) -> Result<Stack, CoreError> {
        let (stack, _) = self.stack_of(id, &self.influences(), |id| self.shown(id))?;
        Ok(stack)
    }

    /// The geometry of an object and what its faces are painted with, as it is shown now.
    pub(crate) fn shown(&self, id: ObjectId) -> Option<(Arc<MeshData>, &Palette)> {
        Some((
            Arc::clone(self.mesh_of(id).ok()?),
            self.palette_of(id).ok()?,
        ))
    }

    /// The active effects of an object, with everything else that they and its holes need.
    /// `shown` says what the other objects look like. The second answer is what the faces of the
    /// result are painted with: the materials of the object, and then what others bring along.
    pub(crate) fn stack_of<'a>(
        &'a self,
        id: ObjectId,
        influences: &Influences,
        shown: impl Fn(ObjectId) -> Option<(Arc<MeshData>, &'a Palette)>,
    ) -> Result<(Stack, Palette), CoreError> {
        let object = self.object(id)?;
        let mut mixing = Mixing::of(&object.palette, self.mesh(object.mesh)?);
        let active = object.modifiers.iter().filter(|step| step.enabled);
        let steps: Vec<_> = active.map(|step| step.modifier).collect();
        let mut other = |other: ObjectId, cuts: bool| {
            if influences.is_circle(id, other) {
                return Err(ModifierProblem::Circle);
            }
            let transform = self.object(other).map(|object| object.transform);
            let (Some((mesh, palette)), Ok(transform)) = (shown(other), transform) else {
                return Err(ModifierProblem::NoPartner);
            };
            // A wall that somebody cuts looks like the object, and not like the tool.
            let slots = match cuts {
                true => vec![],
                false => mixing.add(palette, &mesh).map_err(CoreError::from)?,
            };
            Ok(Other {
                mesh,
                transform,
                slots,
            })
        };
        let combining = steps.iter().filter_map(|step| match step {
            Modifier::Combine { with, how } => Some((*with, *how == Combining::Cut)),
            _ => None,
        });
        let partners = combining.map(|(with, cuts)| {
            let with = with.ok_or(ModifierProblem::NoPartner);
            with.and_then(|with| other(with, cuts))
        });
        let partners = partners.collect();
        let holes = influences.holes_in(id).iter();
        let around = Around {
            transform: object.transform,
            partners,
            holes: holes.map(|&hole| other(hole, true)).collect(),
        };
        let stack = Stack::new(steps, object.transform.scale).with(around);
        Ok((stack, mixing.into_palette()))
    }

    /// Those that are only there for others.
    pub(crate) fn tools(&self) -> BTreeSet<ObjectId> {
        let partners = self.objects().flat_map(|(_, object)| object.partners());
        let holes = self.holes_by_object().into_values().flatten();
        partners.chain(holes).collect()
    }

    /// What every object is there for.
    pub fn roles(&self) -> BTreeMap<ObjectId, Role> {
        let tools = self.tools();
        let role = |id: ObjectId, object: &Object| match (tools.contains(&id), object.hole) {
            (true, _) => Role::Tool,
            (false, true) => Role::Hole,
            (false, false) => Role::Solid,
        };
        let roles = self.objects().map(|(id, object)| (id, role(id, object)));
        roles.collect()
    }

    /// Whether an object that is none of these needs this one for its shape.
    pub(crate) fn is_needed_outside(&self, id: ObjectId, ids: &BTreeSet<ObjectId>) -> bool {
        let holes = self.holes_by_object();
        let others = self.objects().filter(|(other, _)| !ids.contains(other));
        let mut others = others.map(|(other, object)| (holes.get(&other), object));
        others.any(|(holes, object)| {
            holes.is_some_and(|holes| holes.contains(&id)) || object.partners().any(|it| it == id)
        })
    }

    /// Those tools that have an effect on what is seen. One that touches nothing has none, and
    /// whoever wants to move it to the right place must find it.
    fn tools_at_work(&self) -> BTreeSet<ObjectId> {
        let missed = Some(ModifierProblem::NotTouching);
        let holes = self.holes_by_object().into_iter();
        let holes = holes.filter(|(id, _)| self.hole_problem(*id) != missed);
        let mut found: BTreeSet<_> = holes.flat_map(|(_, holes)| holes).collect();
        for (id, object) in self.objects() {
            if object.partners().next().is_none() {
                continue;
            }
            let reports = self.modifier_reports(id).unwrap_or_default();
            let steps = object.modifiers.iter().zip(reports);
            let steps = steps.filter(|(step, report)| step.enabled && report.problem != missed);
            found.extend(steps.filter_map(|(step, _)| step.modifier.partner()));
        }
        found
    }

    /// Everything that can be seen, clicked and snapped to. What shapes others would hide what it
    /// makes of them, so it is seen only while nothing but such objects is selected.
    pub(crate) fn seen_objects(&self) -> impl Iterator<Item = (ObjectId, &Object)> {
        let tools = self.tools_at_work();
        let selection = self.selection();
        let shows_tools = selection.iter().all(|id| tools.contains(id));
        self.visible_objects()
            .filter(move |(id, _)| !tools.contains(id) || shows_tools && selection.contains(id))
    }

    /// Whether an object is part of the model, so that it is exported and measured.
    pub(crate) fn solids(&self) -> impl Fn(ObjectId) -> bool + '_ {
        let tools = self.tools();
        move |id| !tools.contains(&id) && self.object(id).is_ok_and(|object| !object.hole)
    }

    /// The real extent of what is solid among these objects, or of all of them if nothing is.
    /// `is_solid`: from [`Document::solids`].
    pub(crate) fn exact_bounds_of_model(
        &self,
        ids: &BTreeSet<ObjectId>,
        is_solid: impl Fn(ObjectId) -> bool,
    ) -> Result<Option<Bounds>, CoreError> {
        let solid: Vec<_> = ids.iter().copied().filter(|&id| is_solid(id)).collect();
        match solid.is_empty() {
            true => self.exact_bounds_of(ids.iter().copied()),
            false => self.exact_bounds_of(solid),
        }
    }

    /// How much room these objects take together: like the other sizes, without holes and partners
    /// as long as there is anything else. What has been deleted takes none.
    pub fn room_of(&self, objects: &[ObjectId]) -> Result<[f32; 3], CoreError> {
        let ids = objects.iter().copied();
        let ids = ids.filter(|&id| self.object(id).is_ok()).collect();
        let bounds = self.exact_bounds_of_model(&ids, self.solids())?;
        Ok(bounds.unwrap_or_default().size())
    }

    /// Whether an effect may have this partner; `ids` have the effect already.
    pub(crate) fn check_partner(
        &self,
        ids: &BTreeSet<ObjectId>,
        modifier: Modifier,
    ) -> Result<(), CoreError> {
        let Some(partner) = modifier.partner() else {
            return Ok(());
        };
        if self.object(partner)?.image.is_some() {
            return Err(ImageError::NoGeometry.into());
        }
        let circles = self.influences().circles;
        match ids.contains(&partner) || ids.iter().any(|id| circles.contains(id)) {
            true => Err(CoreError::ShapesItself),
            false => Ok(()),
        }
    }
}

/// What is left when everybody goes whom nobody left waits for: the circles, and what lies between
/// two of them.
fn without_ends(open: &BTreeMap<ObjectId, BTreeSet<ObjectId>>) -> BTreeSet<ObjectId> {
    let mut users: BTreeMap<ObjectId, usize> = open.keys().map(|&id| (id, 0)).collect();
    for id in open.values().flatten() {
        *users.entry(*id).or_default() += 1;
    }
    let ends = users.iter().filter(|(_, count)| **count == 0);
    let mut ends: Vec<ObjectId> = ends.map(|(&id, _)| id).collect();
    while let Some(id) = ends.pop() {
        users.remove(&id);
        for needed in open.get(&id).into_iter().flatten() {
            if let Some(count) = users.get_mut(needed) {
                *count -= 1;
                if *count == 0 {
                    ends.push(*needed);
                }
            }
        }
    }
    users.into_keys().collect()
}

#[cfg(test)]
#[path = "cutting_tests.rs"]
mod tests;
