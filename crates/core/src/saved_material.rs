//! Materials that the user keeps for all projects ("My Materials"). Each is a `.polyfinch` file of
//! its own in which there is nothing but the material and its pictures.
//!
//! A picture is kept in its real size, however large the object was that it was taken from: rust
//! that is a hand wide on a car is a hand wide on a ship. Only on what is smaller than one
//! repetition everything is smaller, as with the ready patterns.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::clip::Clip;
use crate::document::{Document, ObjectId, ObjectName};
use crate::error::CoreError;
use crate::evaluate::Patience;
use crate::io::ImportError;
use crate::material::{Material, MaterialId, Paint, SAVED_NAME};
use crate::patterns::{size_on, units_per_metre};
use crate::texture::{SIZES, Texture};
use crate::unwrap::{self, Layout, Task};

impl Document {
    /// A document with only this material, its picture in metres.
    pub(crate) fn material_alone(&self, id: MaterialId) -> Result<Self, CoreError> {
        let mut alone = Self::default();
        let mut material = self.copied(self.material(id)?, &mut alone)?;
        if let Some(texture) = &mut material.look.texture {
            *texture = times(*texture, 1.0 / self.units_of(id)?);
        }
        alone.add_material(material);
        Ok(alone)
    }

    /// The same material with its pictures in `other`, which it does not join yet.
    fn copied(&self, material: &Material, other: &mut Self) -> Result<Material, CoreError> {
        let mut material = material.clone();
        if let Some(texture) = &mut material.look.texture {
            let copy = |id| Ok::<_, CoreError>(other.add_image(Arc::clone(self.image(id)?)));
            *texture = texture.with_images(copy)?;
        }
        Ok(material)
    }

    /// How long a metre is on the first object with this material, in the unit of its places.
    fn units_of(&self, id: MaterialId) -> Result<f32, CoreError> {
        for (_, object) in self.objects() {
            if !object.palette.materials().any(|it| it == id) {
                continue;
            }
            let mesh = self.mesh(object.mesh)?;
            let faces = 0..mesh.face_count();
            let faces = faces.filter(|&face| object.palette.material(mesh.slot(face)) == Some(id));
            let faces: Vec<_> = faces.collect();
            if !faces.is_empty() {
                return Ok(units_per_metre(mesh, object.transform.scale, &faces));
            }
        }
        Ok(1.0)
    }

    /// Paints whole objects with the material of `saved`, each in the size that suits it.
    pub(crate) fn paint_objects_saved(
        &mut self,
        ids: &BTreeSet<ObjectId>,
        saved: &Clip,
        name: Option<String>,
    ) -> Result<(), CoreError> {
        let material = self.taken_from(saved, name)?;
        let Some(texture) = material.look.texture else {
            let id = self.find_or_add_material(&material);
            return self.paint_objects(ids, Paint::Material(id));
        };
        for (size, ids) in self.sizes_on(ids, width_of(&texture))? {
            let id = self.in_size(&material, texture, size);
            self.paint_objects(&ids, Paint::Material(id))?;
        }
        Ok(())
    }

    /// The selected faces of the edited object, or all if none is; with `only`, these instead.
    pub(crate) fn paint_faces_saved(
        &mut self,
        saved: &Clip,
        name: Option<String>,
        only: Option<&[u32]>,
    ) -> Result<(), CoreError> {
        let material = self.taken_from(saved, name)?;
        let Some(texture) = material.look.texture else {
            let id = self.find_or_add_material(&material);
            return self.paint_faces(Paint::Material(id), only);
        };
        let object = self.editing()?.object;
        let is_meant = self.painted_faces(only)?;
        unwrap::lay_out(
            self,
            &self.without_places([object])?,
            Task::LayOut(Layout::Pieces),
        )?;
        let object = self.object(object)?;
        let mesh = self.mesh(object.mesh)?;
        let meant = (0..mesh.face_count()).filter(|&face| is_meant.get(face) == Some(&true));
        let meant: Vec<_> = meant.collect();
        let size = size_on(width_of(&texture), mesh, object.transform.scale, &meant);
        let id = self.in_size(&material, texture, size);
        self.paint_faces(Paint::Material(id), only)
    }

    /// The only material of `saved` as one of this document, under the name that it has now.
    fn taken_from(&mut self, saved: &Clip, name: Option<String>) -> Result<Material, CoreError> {
        let saved = saved.document();
        let (_, material) = saved.materials().next().ok_or(ImportError::Empty)?;
        let mut material = saved.copied(material, self)?;
        if name.is_some() {
            material.name = ObjectName::new(SAVED_NAME, name);
        }
        Ok(material)
    }

    /// The material with its picture `size` wide.
    fn in_size(&mut self, material: &Material, texture: Texture, size: f32) -> MaterialId {
        let mut material = material.clone();
        material.look.texture = Some(times(texture, size / width_of(&texture)));
        self.find_or_add_material(&material)
    }
}

/// The longer side of one repetition.
fn width_of(texture: &Texture) -> f32 {
    texture.size[0].max(texture.size[1])
}

/// The same picture so many times as large, with its proportions if they are possible.
fn times(texture: Texture, factor: f32) -> Texture {
    let [least, most] = SIZES;
    Texture {
        size: texture.size.map(|side| (side * factor).clamp(least, most)),
        shift: texture.shift.map(|way| (way * factor).clamp(-most, most)),
        ..texture
    }
}

impl Clip {
    /// The material in a `.polyfinch` file. In a whole project it is the first one that something
    /// has.
    pub(crate) fn material_from_file(file: &[u8], patience: Patience) -> Result<Self, CoreError> {
        let document = Document::from_file_with(file, patience)?;
        let in_use = document.materials_in_use().first().copied();
        let id = in_use.or_else(|| document.materials().next().map(|(id, _)| id));
        Ok(document
            .material_alone(id.ok_or(ImportError::Empty)?)?
            .into())
    }

    /// Whether the material in it has a picture, for which a surface has to be laid out flat.
    pub(crate) fn has_texture(&self) -> bool {
        let mut materials = self.document().materials();
        materials.any(|(_, material)| material.look.texture.is_some())
    }
}

#[cfg(test)]
#[path = "saved_material_tests.rs"]
mod tests;
