//! What surfaces look like: their colour, and how they shine. A material is a block of the document
//! like a picture. Changing one changes everything that has it.
//!
//! An object has a [`Palette`], and each of its faces only the number of a place in it
//! ([`crate::mesh::FaceLook`]). So linked copies can have the same shape in other colours, and the
//! shape is on the graphics card once. Without materials everything is plain, and nothing of all
//! this is stored.
//!
//! A material without a name belongs to those who have it: it goes with the last of them
//! ([`Document::drop_abandoned`]). One with a name stays until somebody removes it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::coat::{BARE, over};
use crate::document::{Document, ObjectId, ObjectName};
use crate::edit::{Space, coat_at};
use crate::error::CoreError;
use crate::io::PLAIN_COLOR;
use crate::mesh::{MeshData, MeshError};
use crate::patterns::Pattern;
use crate::picking::Ray;
use crate::texture::{Texture, TextureChange};

/// i18n key of the default name.
pub(crate) const MATERIAL_NAME: &str = "material.color";
/// The same for one that was kept for all projects. It has the name under which it was kept, and
/// not one that somebody gave it here.
pub(crate) const SAVED_NAME: &str = "material.saved";

/// A surface that glows a hundred times as bright as white paper is a lamp.
const MAX_GLOW: f32 = 100.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, type = "number"))]
pub struct MaterialId(pub u64);

/// A colour as a screen shows it (sRGB): red, green and blue. Written like `#d0342c`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, type = "string"))]
pub struct Color(pub [u8; 3]);

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [red, green, blue] = self.0;
        write!(f, "#{red:02x}{green:02x}{blue:02x}")
    }
}

impl Color {
    fn read(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6)?;
        let is_written_so = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
        let number = u32::from_str_radix(digits, 16).ok()?;
        let [_, red, green, blue] = number.to_be_bytes();
        is_written_so.then_some(Self([red, green, blue]))
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let wrong = || {
            let reason = format!("{text:?} is no colour; write it like \"#d0342c\"");
            de::Error::custom(reason)
        };
        Self::read(&text).ok_or_else(wrong)
    }
}

#[cfg(feature = "catalog")]
impl schemars::JsonSchema for Color {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Color".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string", "pattern": "^#[0-9a-fA-F]{6}$" })
    }
}

/// What a surface looks like. Whatever is left out is as in new grey paint.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct MaterialLook {
    /// As the screen shows it, like `#d0342c`.
    pub color: Color,
    /// 0 for paint, plastic, wood and stone, 1 for bare metal. In between only for dirty metal.
    pub metallic: f32,
    /// 0 is a mirror, 1 as dull as chalk.
    pub roughness: f32,
    /// How bright it shines by itself: 0 not at all, 1 like white paper in the light, up to 100.
    pub glow: f32,
    /// In which colour it shines, if not in its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub glow_color: Option<Color>,
    /// 0 is solid, 1 lets everything through. Glass is transparent and has little roughness.
    pub transparency: f32,
    /// A picture on it, tinted by the colour: on white it looks as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    pub texture: Option<Texture>,
}

impl Default for MaterialLook {
    fn default() -> Self {
        Self {
            color: Color([0xcc; 3]),
            metallic: 0.0,
            roughness: 0.5,
            glow: 0.0,
            glow_color: None,
            transparency: 0.0,
            texture: None,
        }
    }
}

impl MaterialLook {
    pub(crate) fn checked(self) -> Result<Self, CoreError> {
        let within = |value: f32, max: f32| match (0.0..=max).contains(&value) {
            true => Ok(()),
            false => Err(CoreError::ValueOutOfRange { min: 0.0, max }),
        };
        for value in [self.metallic, self.roughness, self.transparency] {
            within(value, 1.0)?;
        }
        within(self.glow, MAX_GLOW)?;
        self.texture.map(Texture::checked).transpose()?;
        Ok(self)
    }
}

/// What becomes different about a surface. Whatever is left out stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, optional_fields))]
pub struct LookChange {
    /// As the screen shows it, like `#d0342c`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// 0 for paint, plastic, wood and stone, 1 for bare metal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metallic: Option<f32>,
    /// 0 is a mirror, 1 as dull as chalk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roughness: Option<f32>,
    /// How bright it shines by itself, from 0 to 100. Once it is 0, the colour of its light is
    /// forgotten.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glow: Option<f32>,
    /// In which colour it shines, if not in its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glow_color: Option<Color>,
    /// 0 is solid, 1 lets everything through.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transparency: Option<f32>,
    /// The picture on it. A new one comes with `object.setTexture` or `mesh.setTexture`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    pub texture: Option<TextureChange>,
}

impl LookChange {
    /// Only changes the picture that is there.
    fn is_about_its_texture(self) -> bool {
        let is_new = matches!(self.texture, Some(TextureChange::Put(_)));
        let rest = Self {
            texture: None,
            ..self
        };
        !is_new && rest == Self::default()
    }

    fn of(self, look: MaterialLook) -> MaterialLook {
        let texture = match self.texture {
            Some(change) => change.of(look.texture),
            None => look.texture,
        };
        // Beside a picture that says where there is metal, the number is 1. Without it everything
        // would be metal, so it is again what it usually is.
        let maps = |texture: Option<Texture>| texture.map(|it| it.maps).unwrap_or_default();
        let (had, has) = (maps(look.texture), maps(texture));
        let usual = MaterialLook::default();
        let without =
            |is_there: bool, is_left: bool, usual: f32| (is_there && !is_left).then_some(usual);
        let metallic = without(
            had.metallic.is_some(),
            has.metallic.is_some(),
            usual.metallic,
        );
        let roughness = without(
            had.roughness.is_some(),
            has.roughness.is_some(),
            usual.roughness,
        );
        let glow = (self.glow).or(without(had.glow.is_some(), has.glow.is_some(), usual.glow));
        MaterialLook {
            color: self.color.unwrap_or(look.color),
            metallic: self.metallic.or(metallic).unwrap_or(look.metallic),
            roughness: self.roughness.or(roughness).unwrap_or(look.roughness),
            glow: glow.unwrap_or(look.glow),
            glow_color: match glow {
                Some(0.0) => self.glow_color,
                _ => self.glow_color.or(look.glow_color),
            },
            transparency: self.transparency.unwrap_or(look.transparency),
            texture,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    /// No two materials show the same name with the same number.
    pub name: ObjectName,
    pub look: MaterialLook,
}

impl Material {
    /// Gets its number when it enters a document.
    fn new(name: Option<String>, look: MaterialLook) -> Self {
        Self {
            name: ObjectName::new(MATERIAL_NAME, name),
            look,
        }
    }

    /// Whether one can stand for the other. The numbers of their names make no difference.
    fn is_like(&self, other: &Self) -> bool {
        let names = [self, other].map(|it| (&it.name.key, &it.name.custom));
        names[0] == names[1] && self.look == other.look
    }
}

/// What the window needs to know to list a material.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct MaterialInfo {
    pub id: MaterialId,
    pub name: ObjectName,
    pub look: MaterialLook,
    /// How many objects have it.
    pub objects: u32,
    /// The ready pattern that it shows, perhaps in another size or colour.
    pub pattern: Option<Pattern>,
}

/// What [`Document::paint_query`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PaintHit {
    pub object: ObjectId,
    /// `null` where it is plain.
    pub material: Option<MaterialId>,
    /// What can be seen there if somebody has painted over the material by hand; else `null`.
    /// A picture of the material is not looked at.
    pub painted: Option<Color>,
}

/// What something is painted with.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Paint {
    /// With nothing: it is plain again.
    Plain,
    /// With a material that is there. Changing it with `material.set` changes everything that has
    /// it.
    Material(MaterialId),
    /// With a colour of its own. Nothing has to be added before.
    Look(MaterialLook),
    /// With what it has already, except for what is mentioned here: a car that becomes shiny
    /// keeps its black tyres. What is plain gets new grey paint first.
    Change(LookChange),
    /// With a ready pattern of pictures, in its real size, or smaller on what is smaller than that.
    Pattern(Pattern),
}

/// The materials of an object, by the slots of its faces. `None` is plain. Empty when everything
/// is: then its faces may have any slot, otherwise there is a place for each.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "Vec<Option<MaterialId>>", into = "Vec<Option<MaterialId>>")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, type = "Array<number | null>"))]
pub struct Palette(Vec<Option<MaterialId>>);

impl From<Vec<Option<MaterialId>>> for Palette {
    fn from(slots: Vec<Option<MaterialId>>) -> Self {
        let is_plain = slots.iter().all(Option::is_none);
        Self(if is_plain { vec![] } else { slots })
    }
}

impl From<Palette> for Vec<Option<MaterialId>> {
    fn from(palette: Palette) -> Self {
        palette.0
    }
}

impl Palette {
    /// Without any material.
    pub fn is_plain(&self) -> bool {
        self.0.is_empty()
    }

    pub fn material(&self, slot: u16) -> Option<MaterialId> {
        self.0.get(usize::from(slot)).copied().flatten()
    }

    /// Whether there is a place for each slot of the mesh.
    pub(crate) fn fits(&self, mesh: &MeshData) -> bool {
        self.is_plain() || self.0.len() >= mesh.slot_count()
    }

    /// What there is in each slot of the mesh.
    fn slots(&self, mesh: &MeshData) -> Vec<Option<MaterialId>> {
        let mut slots = self.0.clone();
        slots.resize(mesh.slot_count(), None);
        slots
    }

    /// In the order of the slots. One can be there twice.
    pub fn materials(&self) -> impl Iterator<Item = MaterialId> {
        self.0.iter().copied().flatten()
    }

    /// With other materials in their places.
    pub(crate) fn map(&self, new: impl Fn(MaterialId) -> Option<MaterialId>) -> Self {
        let slots = self.0.iter().map(|material| material.and_then(&new));
        slots.collect::<Vec<_>>().into()
    }
}

/// The palettes of several objects that become one.
pub(crate) struct Mixing(Vec<Option<MaterialId>>);

impl Mixing {
    /// The first one, whose faces keep their slots.
    pub fn of(palette: &Palette, mesh: &MeshData) -> Self {
        let mut slots = palette.0.clone();
        slots.resize(slots.len().max(mesh.slot_count()), None);
        Self(slots)
    }

    /// Adds what is missing for the faces of another one. Answers which slot each of its slots
    /// becomes; empty if all of them become the first.
    pub fn add(&mut self, palette: &Palette, mesh: &MeshData) -> Result<Vec<u16>, MeshError> {
        let mut new = vec![];
        for slot in 0..mesh.slot_count() {
            let material = palette.0.get(slot).copied().flatten();
            let place = self.0.iter().position(|it| *it == material);
            let place = place.unwrap_or_else(|| {
                self.0.push(material);
                self.0.len() - 1
            });
            new.push(u16::try_from(place).map_err(|_| MeshError::TooLarge)?);
        }
        let is_first = new.iter().all(|&slot| slot == 0);
        Ok(if is_first { vec![] } else { new })
    }

    pub fn into_palette(self) -> Palette {
        self.0.into()
    }
}

impl Document {
    pub fn material_infos(&self) -> Vec<MaterialInfo> {
        let mut counts = BTreeMap::new();
        if self.materials().next().is_some() {
            for (_, object) in self.objects() {
                // One can be in several slots.
                for id in object.palette.materials().collect::<BTreeSet<_>>() {
                    *counts.entry(id).or_insert(0) += 1;
                }
            }
        }
        let info = |(id, material): (MaterialId, &Arc<Material>)| MaterialInfo {
            id,
            name: material.name.clone(),
            look: material.look,
            objects: counts.get(&id).copied().unwrap_or(0),
            pattern: self.pattern_of(&material.look),
        };
        self.materials().map(info).collect()
    }

    /// The material of the first face that the ray meets, seen from either side, for somebody who
    /// takes a colour from the model. `None` if there is no face, or only a reference picture.
    pub fn paint_query(&self, ray: Ray) -> Result<Option<PaintHit>, CoreError> {
        let Some(hit) = self.ray_query(ray)? else {
            return Ok(None);
        };
        if self.object(hit.object)?.image.is_some() {
            return Ok(None);
        }
        let mesh = self.evaluated(hit.object)?.mesh;
        let material = (self.palette_of(hit.object)?).material(mesh.slot(hit.face as usize));
        let space = Space::of(self.object(hit.object)?.transform);
        let place = space.to_local_exact(hit.point.into());
        let coat = coat_at(mesh, hit.face as usize, place);
        let below = match material {
            Some(id) => self.material(id)?.look.color,
            None => PLAIN_COLOR,
        };
        Ok(Some(PaintHit {
            object: hit.object,
            material,
            painted: (coat != BARE).then(|| Color(over(below.0, coat))),
        }))
    }

    fn objects_with(&self, id: MaterialId) -> impl Iterator<Item = ObjectId> {
        let has_it = move |palette: &Palette| palette.materials().any(|it| it == id);
        let objects = self.objects();
        let objects = objects.filter(move |(_, object)| has_it(&object.palette));
        objects.map(|(id, _)| id)
    }

    /// Those that objects have.
    pub(crate) fn materials_in_use(&self) -> BTreeSet<MaterialId> {
        if self.materials().next().is_none() {
            return BTreeSet::new();
        }
        let objects = self.objects();
        let materials = objects.flat_map(|(_, object)| object.palette.materials());
        materials.collect()
    }

    /// For a part of a document: what nothing in it has belongs to the rest.
    pub(crate) fn drop_unused_materials(&mut self) {
        let in_use = self.materials_in_use();
        let unused = self.materials().map(|(id, _)| id);
        let unused: Vec<_> = unused.filter(|id| !in_use.contains(id)).collect();
        for id in unused {
            self.forget_material(id);
        }
    }

    /// Materials that nobody has given a name here go with the last object that has them. `before`
    /// were in use when the command began.
    pub(crate) fn drop_abandoned(&mut self, before: &BTreeSet<MaterialId>) {
        if before.is_empty() {
            return;
        }
        let now = self.materials_in_use();
        for &id in before.difference(&now) {
            let has_name =
                |it: &Arc<Material>| it.name.custom.is_some() && it.name.key != SAVED_NAME;
            if !self.material(id).is_ok_and(has_name) {
                self.forget_material(id);
            }
        }
    }

    pub(crate) fn new_material(
        &mut self,
        name: Option<String>,
        look: MaterialLook,
    ) -> Result<MaterialId, CoreError> {
        Ok(self.add_material(Material::new(name, self.checked_look(look)?)))
    }

    /// Answers with one that is there already if it can stand for this one.
    pub(crate) fn find_or_add_material(&mut self, material: &Material) -> MaterialId {
        let known = self.materials().find(|(_, it)| it.is_like(material));
        match known.map(|(id, _)| id) {
            Some(id) => id,
            None => self.add_material(material.clone()),
        }
    }

    pub(crate) fn remove_material(&mut self, id: MaterialId) -> Result<(), CoreError> {
        self.material(id)?;
        let objects: Vec<_> = self.objects_with(id).collect();
        for object in objects {
            let object = self.object_mut(object)?;
            object.palette = object.palette.map(|it| (it != id).then_some(it));
        }
        self.forget_material(id);
        Ok(())
    }

    /// What a surface with this material becomes.
    fn painted(
        &mut self,
        before: Option<MaterialId>,
        paint: Paint,
    ) -> Result<Option<MaterialId>, CoreError> {
        let look = match paint {
            Paint::Plain => return Ok(None),
            Paint::Material(id) => return self.material(id).map(|_| Some(id)),
            Paint::Look(look) => look,
            // Where nobody knows how large the surface is.
            Paint::Pattern(pattern) => self.look_of_pattern(pattern, pattern.width())?,
            Paint::Change(change) if change == LookChange::default() => return Ok(before),
            // Where there is no picture none can be larger.
            Paint::Change(change) if before.is_none() && change.is_about_its_texture() => {
                return Ok(None);
            }
            Paint::Change(change) => {
                let Some(id) = before else {
                    let look = change.of(MaterialLook::default());
                    return self.painted(None, Paint::Look(look));
                };
                let look = self.material(id)?.look;
                if change.of(look) == look {
                    // Also if it has a name, which a new one would not have.
                    return Ok(before);
                }
                change.of(look)
            }
        };
        let material = Material::new(None, self.checked_look(look)?);
        Ok(Some(self.find_or_add_material(&material)))
    }

    /// What each slot of an object looks like from now on. Other objects with the same materials
    /// keep them.
    pub(crate) fn change_looks(
        &mut self,
        id: ObjectId,
        new: impl Fn(&Self, u16, MaterialLook) -> Result<MaterialLook, CoreError>,
    ) -> Result<(), CoreError> {
        let object = self.object(id)?;
        let mut slots = object.palette.slots(self.mesh(object.mesh)?);
        for (number, slot) in (0_u16..).zip(&mut slots) {
            let Some(before) = *slot else {
                continue;
            };
            let look = self.material(before)?.look;
            let new = new(self, number, look)?;
            if new != look {
                *slot = self.painted(None, Paint::Look(new))?;
            }
        }
        let palette = Palette::from(slots);
        if self.object(id)?.palette != palette {
            self.object_mut(id)?.palette = palette;
        }
        Ok(())
    }

    /// Whole objects. Their geometry stays as it is, so linked copies keep their own colours.
    pub(crate) fn paint_objects(
        &mut self,
        ids: &BTreeSet<ObjectId>,
        paint: Paint,
    ) -> Result<(), CoreError> {
        if let Paint::Pattern(pattern) = paint {
            return self.pattern_objects(ids, pattern);
        }
        // Many objects often have few materials.
        let mut known = BTreeMap::new();
        for &id in ids {
            let object = self.object(id)?;
            let mut slots = object.palette.slots(self.mesh(object.mesh)?);
            for slot in &mut slots {
                let before = *slot;
                *slot = match known.get(&before) {
                    Some(new) => *new,
                    None => self.painted(before, paint)?,
                };
                known.insert(before, *slot);
            }
            let palette = Palette::from(slots);
            if self.object(id)?.palette != palette {
                self.object_mut(id)?.palette = palette;
            }
        }
        Ok(())
    }

    /// The selected faces of the edited object, or all if none is; with `only`, these instead.
    pub(crate) fn painted_faces(&self, only: Option<&[u32]>) -> Result<Vec<bool>, CoreError> {
        let Some(only) = only else {
            return self.meant_faces();
        };
        let mesh = self.mesh(self.object(self.editing()?.object)?.mesh)?;
        let mut faces = vec![false; mesh.face_count()];
        for &face in only {
            let face = usize::try_from(face).ok();
            let face = face.and_then(|face| faces.get_mut(face));
            *face.ok_or(CoreError::NoSuchElement)? = true;
        }
        Ok(faces)
    }

    /// Paints [`painted_faces`](Self::painted_faces). Linked copies get the same material there,
    /// unless that would change the colour of other faces of theirs: a slot that is there already
    /// stands for whatever they have in it. If only something about it changes, each of them keeps
    /// the rest.
    pub(crate) fn paint_faces(
        &mut self,
        paint: Paint,
        only: Option<&[u32]>,
    ) -> Result<(), CoreError> {
        if let Paint::Pattern(pattern) = paint {
            return self.pattern_faces(pattern, only);
        }
        let id = self.editing()?.object;
        let mesh = self.object(id)?.mesh;
        let slot_count = self.mesh(mesh)?.slot_count();
        let has_mesh = self.objects().filter(|(_, object)| object.mesh == mesh);
        let mut users: Vec<_> = has_mesh.map(|(id, _)| id).collect();
        // What the edited one has decides.
        users.sort_by_key(|&user| user != id);
        let palettes = users.iter().map(|&user| Ok(&self.object(user)?.palette));
        let palettes = palettes.collect::<Result<Vec<_>, CoreError>>()?;
        // What every slot is for each of them.
        let in_slot = |slot: usize| {
            palettes
                .iter()
                .map(move |it| it.0.get(slot).copied().flatten())
        };
        let slots = (0..slot_count).map(|slot| in_slot(slot).collect());
        let mut slots: Vec<Vec<Option<MaterialId>>> = slots.collect();
        let before = Arc::clone(self.mesh(mesh)?);
        let faces = self.painted_faces(only)?;
        // What the slots of the painted faces become.
        let mut new_slots = vec![None; slot_count];
        let mut of_face = Vec::with_capacity(faces.len());
        for (face, is_meant) in faces.into_iter().enumerate() {
            let slot = usize::from(before.slot(face));
            if !is_meant {
                of_face.push(slot);
                continue;
            }
            if let Some(new) = new_slots[slot] {
                of_face.push(new);
                continue;
            }
            let mut materials = slots[slot].clone();
            for material in &mut materials {
                *material = self.painted(*material, paint)?;
            }
            let known = slots.iter().position(|it| match paint {
                Paint::Change(_) => *it == materials,
                _ => it.first() == materials.first(),
            });
            let new = known.unwrap_or(slots.len());
            if known.is_none() {
                slots.push(materials);
            }
            new_slots[slot] = Some(new);
            of_face.push(new);
        }
        // Only those that a face still has, and none twice.
        let mut is_used = vec![false; slots.len()];
        for &slot in &of_face {
            is_used[slot] = true;
        }
        let mut left: Vec<Vec<Option<MaterialId>>> = vec![];
        let mut place_of = vec![0; slots.len()];
        for (slot, materials) in slots.into_iter().enumerate().filter(|(it, _)| is_used[*it]) {
            let place = left.iter().position(|it| *it == materials);
            place_of[slot] = place.unwrap_or_else(|| {
                left.push(materials);
                left.len() - 1
            });
        }
        let numbers = of_face.iter().map(|&slot| u16::try_from(place_of[slot]));
        let numbers: Vec<_> = numbers
            .collect::<Result<_, _>>()
            .map_err(|_| MeshError::TooLarge)?;
        let is_same = (0..)
            .zip(&numbers)
            .all(|(face, slot)| before.slot(face) == *slot);
        if !is_same {
            let painted = MeshData::clone(&before).with_slots(numbers)?;
            self.replace_mesh(mesh, Arc::new(painted));
        }
        let mut is_changed = !is_same;
        for (number, user) in users.into_iter().enumerate() {
            let own = left.iter().map(|materials| materials[number]);
            let own = own.collect::<Vec<_>>().into();
            if self.object(user)?.palette != own {
                self.object_mut(user)?.palette = own;
                is_changed = true;
            }
        }
        match is_changed {
            true => Ok(()),
            false => Err(CoreError::NothingChanges),
        }
    }
}

#[cfg(test)]
#[path = "material_tests.rs"]
mod tests;
