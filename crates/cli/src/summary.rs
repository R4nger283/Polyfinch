//! The scene in names and real measures, for somebody who cannot see it.

use std::collections::{BTreeMap, BTreeSet};

use polyfinch_core::{
    Bounds, CoreError, Document, EditPart, ElementKind, MaterialId, MaterialInfo, MaterialLook,
    ModifierProblem, Object, ObjectId, PartName, Role, StackedModifier,
};
use serde::Serialize;
use serde_json::Value;

use crate::texts::Texts;

/// More than this is cut, with a note. Whoever needs the rest asks for objects by name.
const MOST_LISTED: usize = 150;

/// Points, edges or faces of the object that is being edited.
const MOST_PARTS: usize = 100;

/// Comparing everything with everything takes too long beyond this.
const MOST_COMPARED: usize = 3000;

type Vector = [f64; 3];

/// Hundredths of a millimetre are enough for everything of normal size, and nobody wants to read
/// the noise behind them.
pub fn tidy(value: f32) -> f64 {
    let value = f64::from(value);
    let digits = match value.abs() {
        ..1e-7 => return 0.0,
        ..1e-2 => 1e8,
        _ => 1e5,
    };
    (value * digits).round() / digits
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectView {
    name: String,
    id: ObjectId,
    /// Width, depth and height along the object's own axes.
    size: Vector,
    /// Of its origin; for shapes the middle of the base.
    position: Vector,
    #[serde(skip_serializing_if = "Option::is_none")]
    degrees: Option<Vector>,
    /// The box around it in the world.
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<Vector>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<Vector>,
    #[serde(skip_serializing_if = "Option::is_none")]
    group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attached_to: Option<String>,
    /// What a text says. Gone as soon as its parts have been changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    words: Option<String>,
    /// Names of its materials. Without any it is plain grey.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    materials: Vec<String>,
    /// In the order in which they are applied; the size and the box are those of the result.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    effects: Vec<EffectView>,
    /// `hole`: meant to cut, but in no group with something solid. `tool`: at work in others, as a
    /// hole or in one of their effects, and no part of the model itself. Left out for all others.
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<Role>,
    /// Why effects do nothing at the moment, and why holes are not cut out of it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    problems: Vec<ModifierProblem>,
    #[serde(skip_serializing_if = "is_false")]
    hidden: bool,
    /// A photo or drawing to look at while modelling, not a part of the model.
    #[serde(skip_serializing_if = "is_false")]
    reference_picture: bool,
}

#[derive(Serialize)]
struct EffectView {
    #[serde(flatten)]
    step: StackedModifier,
    /// The object that `with` means.
    #[serde(skip_serializing_if = "Option::is_none")]
    partner: Option<String>,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde wants a reference")]
fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Serialize)]
pub struct GroupView {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    inside: Option<String>,
    members: Vec<String>,
}

#[derive(Serialize)]
pub struct MaterialView {
    name: String,
    id: MaterialId,
    look: Value,
    /// How many objects have it.
    objects: u32,
}

/// The object whose parts are being changed.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditingView {
    object: String,
    kind: ElementKind,
    selected: u32,
    /// Of what is selected.
    #[serde(skip_serializing_if = "Option::is_none")]
    middle: Option<Vector>,
    /// Edges at which the surface ends. A closed body has none.
    open_edges: u32,
    /// The selected ones first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    parts: Vec<PartView>,
    #[serde(skip_serializing_if = "is_zero")]
    parts_not_listed: usize,
}

#[derive(Serialize)]
struct PartView {
    /// For `edit.select`.
    part: PartName,
    middle: Vector,
    /// Of the box around it. A point has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<Vector>,
    #[serde(skip_serializing_if = "Option::is_none")]
    facing: Option<Vector>,
    /// Of a face that is painted.
    #[serde(skip_serializing_if = "Option::is_none")]
    material: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    selected: bool,
}

impl From<EditPart> for PartView {
    fn from(part: EditPart) -> Self {
        let size = part.size.map(tidy);
        Self {
            part: part.name,
            middle: part.middle.map(tidy),
            size: (size != [0.0; 3]).then_some(size),
            facing: part.facing.map(|way| way.map(tidy)),
            material: None,
            selected: part.selected,
        }
    }
}

/// Everything visible taken together, and what is probably a mistake. Without reference
/// pictures: they stand beside the model and carry nothing.
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    objects: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<Vector>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<Vector>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<Vector>,
    /// Neither on the ground nor touching something that stands there. Judged by the boxes
    /// around the objects.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    floating: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    below_ground: Vec<String>,
}

/// What differs between two moments. The selection does not count.
#[derive(Serialize, Default)]
pub struct Changes {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    added: Vec<ObjectView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    changed: Vec<ObjectView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
    /// New ones, and those with another name or place among the groups.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    groups: Vec<GroupView>,
    /// New ones, and those that look different or have another name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    materials: Vec<MaterialView>,
    /// Added or changed objects that are not listed here because there are too many.
    #[serde(skip_serializing_if = "is_zero")]
    not_listed: usize,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde wants a reference")]
fn is_zero(value: &usize) -> bool {
    *value == 0
}

/// Reads a document with the names that people see.
pub struct Reader<'a> {
    document: &'a Document,
    texts: &'a Texts,
}

impl<'a> Reader<'a> {
    pub fn new(document: &'a Document, texts: &'a Texts) -> Self {
        Self { document, texts }
    }

    pub fn name(&self, id: ObjectId) -> String {
        let object = self.document.object(id);
        object.map_or_else(
            |_| id.0.to_string(),
            |object| self.texts.shown(&object.name),
        )
    }

    fn words(&self, object: &Object) -> Option<String> {
        let text = self.document.mesh(object.mesh).ok()?.text()?;
        Some(text.words.clone())
    }

    fn material(&self, id: MaterialId) -> String {
        let material = self.document.material(id);
        material.map_or_else(|_| id.0.to_string(), |it| self.texts.shown(&it.name))
    }

    /// Those with these ids, or all.
    pub fn materials(&self, wanted: Option<&BTreeSet<MaterialId>>) -> Vec<MaterialView> {
        let infos = self.document.material_infos().into_iter();
        let infos = infos.filter(|info| wanted.is_none_or(|ids| ids.contains(&info.id)));
        let view = |info: MaterialInfo| MaterialView {
            name: self.texts.shown(&info.name),
            id: info.id,
            look: tidy_look(info.look),
            objects: info.objects,
        };
        infos.map(view).collect()
    }

    /// Of what is shown, each once.
    fn materials_of(&self, id: ObjectId) -> Result<Vec<String>, CoreError> {
        let ids: BTreeSet<_> = self.document.palette_of(id)?.materials().collect();
        Ok(ids.into_iter().map(|id| self.material(id)).collect())
    }

    fn effects(&self, object: &Object) -> Vec<EffectView> {
        let steps = object.modifiers.iter().cloned();
        let view = |step: StackedModifier| EffectView {
            partner: step.modifier.partner().map(|id| self.name(id)),
            step,
        };
        steps.map(view).collect()
    }

    /// These objects as far as they exist, and how many were left out.
    pub fn views(
        &self,
        wanted: &BTreeSet<ObjectId>,
    ) -> Result<(Vec<ObjectView>, usize), CoreError> {
        let mut views = Vec::new();
        let roles = self.document.roles();
        for &id in wanted.iter().take(MOST_LISTED) {
            let object = self.document.object(id)?;
            let transform = object.transform;
            let bounds = self.document.exact_bounds(id)?;
            let local = self.document.mesh_of(id)?.bounds().unwrap_or_default();
            let mut size = local.size();
            for (side, factor) in size.iter_mut().zip(transform.scale) {
                *side *= factor;
            }
            // Half a turn is the same in both directions.
            let half_turn = |angle: f64| if angle == -180.0 { 180.0 } else { angle };
            let degrees = transform.degrees().map(tidy).map(half_turn);
            let group = object.group.and_then(|id| self.document.group(id).ok());
            views.push(ObjectView {
                name: self.texts.shown(&object.name),
                id,
                words: self.words(object),
                size: size.map(tidy),
                position: transform.position.map(tidy),
                degrees: (degrees != [0.0; 3]).then_some(degrees),
                min: bounds.map(|bounds| bounds.min.map(tidy)),
                max: bounds.map(|bounds| bounds.max.map(tidy)),
                group: group.map(|group| self.texts.shown(&group.name)),
                attached_to: object.follows.map(|id| self.name(id)),
                materials: self.materials_of(id)?,
                effects: self.effects(object),
                role: roles.get(&id).copied().filter(|role| *role != Role::Solid),
                problems: self.document.problems(id)?,
                hidden: !object.visible,
                reference_picture: object.image.is_some(),
            });
        }
        Ok((views, wanted.len().saturating_sub(MOST_LISTED)))
    }

    /// `None` while no object is being edited.
    pub fn editing(&self, with_parts: bool) -> Result<Option<EditingView>, CoreError> {
        let Some(info) = self.document.edit_info()? else {
            return Ok(None);
        };
        let count = match info.kind {
            ElementKind::Points => info.points,
            ElementKind::Edges => info.edges,
            ElementKind::Faces => info.faces,
        } as usize;
        let most = if with_parts { MOST_PARTS } else { 0 };
        let parts = self.document.edit_parts(most)?;
        let object = self.document.object(info.object)?;
        let mesh = self.document.mesh(object.mesh)?;
        let painted = |part: EditPart| {
            let material = match part.name {
                PartName::Number(face) if info.kind == ElementKind::Faces => {
                    object.palette.material(mesh.slot(face as usize))
                }
                _ => None,
            };
            PartView {
                material: material.map(|id| self.material(id)),
                ..PartView::from(part)
            }
        };
        Ok(Some(EditingView {
            object: self.name(info.object),
            kind: info.kind,
            selected: info.selected,
            middle: info.middle.map(|middle| middle.map(tidy)),
            open_edges: info.open_edges,
            parts_not_listed: if with_parts { count - parts.len() } else { 0 },
            parts: parts.into_iter().map(painted).collect(),
        }))
    }

    pub fn groups(&self) -> Vec<GroupView> {
        let infos = self.document.group_infos();
        let shown: BTreeMap<_, _> = infos
            .iter()
            .map(|group| (group.id, self.texts.shown(&group.name)))
            .collect();
        let mut members: BTreeMap<_, Vec<String>> = BTreeMap::new();
        for id in self.document.object_ids() {
            let group = self
                .document
                .object(id)
                .ok()
                .and_then(|object| object.group);
            if let Some(group) = group {
                members.entry(group).or_default().push(self.name(id));
            }
        }
        let view = |group: &polyfinch_core::GroupInfo| GroupView {
            name: shown.get(&group.id).cloned().unwrap_or_default(),
            inside: group.parent.and_then(|id| shown.get(&id).cloned()),
            members: members.remove(&group.id).unwrap_or_default(),
        };
        infos.iter().map(view).collect()
    }

    pub fn totals(&self) -> Result<Totals, CoreError> {
        let mut boxes = Vec::new();
        for (id, role) in self.document.roles() {
            let object = self.document.object(id)?;
            if object.visible
                && object.image.is_none()
                && role == Role::Solid
                && let Some(bounds) = self.document.exact_bounds(id)?
            {
                boxes.push((id, bounds));
            }
        }
        let Some(all) = boxes.iter().map(|(_, b)| *b).reduce(Bounds::joined) else {
            return Ok(Totals::default());
        };
        let names = |ids: Vec<ObjectId>| ids.into_iter().take(20).map(|id| self.name(id)).collect();
        // A thousandth of the scene, but never more than a millimetre.
        let largest = all.size().into_iter().fold(0.0, f32::max);
        let gap = (largest * 1e-3).min(1e-3);
        let below = boxes.iter().filter(|(_, bounds)| bounds.min[2] < -gap);
        Ok(Totals {
            objects: boxes.len(),
            size: Some(all.size().map(tidy)),
            min: Some(all.min.map(tidy)),
            max: Some(all.max.map(tidy)),
            below_ground: names(below.map(|(id, _)| *id).collect()),
            floating: names(floating(&boxes, gap)),
        })
    }

    pub fn changes_since(&self, before: &Self) -> Result<Changes, CoreError> {
        let difference = self.document.difference(before.document);
        let (mut added, mut changed, mut removed) = (BTreeSet::new(), BTreeSet::new(), vec![]);
        for id in difference.objects {
            match (before.document.object(id), self.document.object(id)) {
                (Err(_), Ok(_)) => drop(added.insert(id)),
                (Ok(_), Err(_)) => removed.push(before.name(id)),
                // Being selected is no change of the object.
                (Ok(old), Ok(new)) if old != new => drop(changed.insert(id)),
                _ => {}
            }
        }
        for id in self.document.object_ids() {
            let mesh = self.document.object(id)?.mesh;
            if difference.meshes.contains(&mesh) && !added.contains(&id) {
                changed.insert(id);
            }
        }
        let new_groups: BTreeSet<_> = difference.groups.into_iter().collect();
        let groups = self.document.group_infos().into_iter().zip(self.groups());
        let groups = groups.filter(|(info, _)| new_groups.contains(&info.id));
        let new_materials: BTreeSet<_> = difference.materials.into_iter().collect();
        let (added, more_added) = self.views(&added)?;
        let (changed, more_changed) = self.views(&changed)?;
        Ok(Changes {
            added,
            changed,
            removed,
            groups: groups.map(|(_, view)| view).collect(),
            materials: self.materials(Some(&new_materials)),
            not_listed: more_added + more_changed,
        })
    }
}

/// Without what is as usual, and with short numbers.
fn tidy_look(look: MaterialLook) -> Value {
    let usual = serde_json::to_value(MaterialLook::default()).unwrap_or_default();
    let mut look = serde_json::to_value(look).unwrap_or_default();
    if let Value::Object(fields) = &mut look {
        fields.retain(|name, value| name == "color" || usual[name] != *value);
        for value in fields.values_mut() {
            if let Some(number) = value.as_f64() {
                *value = tidy(number as f32).into();
            }
        }
    }
    look
}

/// What the ground does not carry, not even through other objects.
fn floating(boxes: &[(ObjectId, Bounds)], gap: f32) -> Vec<ObjectId> {
    if boxes.len() > MOST_COMPARED {
        return vec![];
    }
    let touch = |a: &Bounds, b: &Bounds| {
        (0..3).all(|axis| a.min[axis] <= b.max[axis] + gap && b.min[axis] <= a.max[axis] + gap)
    };
    let boxes = boxes.iter().copied();
    let (mut carried, mut open): (Vec<_>, Vec<_>) = boxes.partition(|(_, it)| it.min[2] <= gap);
    while let Some((_, below)) = carried.pop() {
        let (next, rest): (Vec<_>, Vec<_>) =
            open.into_iter().partition(|(_, it)| touch(&below, it));
        carried.extend(next);
        open = rest;
    }
    open.into_iter().map(|(id, _)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short_but_small_things_keep_their_size() {
        let cases = [
            (0.1, "0.1"),
            (0.700_000_05, "0.7"),
            (-1.2e-9, "0.0"),
            (0.000_123_4, "0.0001234"),
            (1234.5, "1234.5"),
        ];
        for (value, expected) in cases {
            assert_eq!(serde_json::to_string(&tidy(value)).unwrap(), expected);
        }
    }

    #[test]
    fn something_floats_when_nothing_below_leads_to_the_ground() {
        let slab = |z: f32| Bounds {
            min: [0.0, 0.0, z],
            max: [1.0, 1.0, z + 1.0],
        };
        let far = Bounds {
            min: [5.0, 0.0, 1.0],
            max: [6.0, 1.0, 2.0],
        };
        // The third one stands on the second one, the fifth one on the fourth one, which floats.
        let boxes = [slab(0.0), slab(1.0), slab(2.0), slab(3.5), slab(4.5), far];
        let boxes: Vec<_> = (1..).map(ObjectId).zip(boxes).collect();
        assert_eq!(floating(&boxes, 1e-3), [4, 5, 6].map(ObjectId));
    }
}
