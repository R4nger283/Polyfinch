//! Pictures on surfaces. A material says which one and how large it is ([`Texture`]); where each
//! corner of the surface lies under it says the mesh ([`MeshData::uvs`]).
//!
//! Both count in metres. A mesh gets its places the first time that it needs some
//! ([`crate::unwrap`]): its surface is cut into flat pieces, and each lies with its middle in the
//! middle of the picture. So a picture that is as large as the side of a box is there once on every
//! side, a smaller one again and again like wallpaper, and the same material looks equally fine on
//! small and on large objects. What came from a file keeps the places of that file.
//!
//! Further pictures can lie in the same place, which say how rough the surface is there, where it is
//! metal, how it is bumpy and where it shines ([`Maps`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use glam::DVec2;
use serde::{Deserialize, Serialize};

use crate::document::{Document, ImageId, MeshId, Object, ObjectId};
use crate::error::CoreError;
use crate::image::{Image, ImageBytes, ImageError};
use crate::material::{Color, LookChange, MaterialId, MaterialLook, Paint};
use crate::mesh::MeshData;
use crate::unwrap::{self, Layout, Moved, Task};

/// In metres. A picture of a file can be one unit large, whatever that is on the surface.
pub(crate) const SIZES: [f32; 2] = [1e-5, 1e6];
/// Ten times around is a mistake, but does no harm.
const MAX_TURN: f32 = 63.0;
const WHITE: Color = Color([0xff; 3]);
/// Stands for the colours where somebody has only the other pictures: one white pixel.
pub(crate) const WHITE_PICTURE: &[u8] = b"\x89PNG\x0d\x0a\x1a\x0a\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x00\x00\x00\x00:~\x9bU\x00\x00\x00\x0aIDATx\xdac\xf8\x0f\x00\x01\x01\x01\x00\x1c\xb0\x8c\x99\x00\x00\x00\x00IEND\xaeB`\x82";

/// A picture that lies on a surface, again and again next to itself.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Texture {
    /// One that is in the document already.
    pub image: ImageId,
    /// Width and height of the picture on the surface, in metres.
    pub size: [f32; 2],
    /// How far it is turned to the left, in radians.
    #[serde(default)]
    pub turn: f32,
    /// How far its middle is from the middle of each flat piece of the surface, to the right and
    /// upwards, in metres.
    #[serde(default)]
    pub shift: [f32; 2],
    /// Further pictures, which lie exactly like this one.
    #[serde(default, skip_serializing_if = "Maps::is_empty")]
    #[cfg_attr(test, ts(as = "Option<Maps>", optional))]
    pub maps: Maps,
}

/// Pictures that say for every place what a number says for the whole surface. That number still
/// counts: both are multiplied. Only the material view shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, optional_fields))]
pub struct Maps {
    /// How rough it is. Only the green part of the picture counts, so it can be grey or the same
    /// one as for the metal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roughness: Option<ImageId>,
    /// Where it is metal: the blue part of the picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metallic: Option<ImageId>,
    /// Small bumps, as a normal map: red is to the right, green is up and blue is outwards.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bumps: Option<ImageId>,
    /// The light that it gives off itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glow: Option<ImageId>,
}

/// One of the [`Maps`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum MapKind {
    /// How rough the surface is: white is rough, black is smooth.
    Roughness,
    /// Where it is metal: white is metal.
    Metallic,
    /// Small bumps, as a normal map whose green points up.
    Bumps,
    /// Where it gives off light, and in which colour.
    Glow,
}

impl Maps {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn all(&self) -> [Option<ImageId>; 4] {
        [self.roughness, self.metallic, self.bumps, self.glow]
    }

    fn of_kind(&mut self, kind: MapKind) -> &mut Option<ImageId> {
        match kind {
            MapKind::Roughness => &mut self.roughness,
            MapKind::Metallic => &mut self.metallic,
            MapKind::Bumps => &mut self.bumps,
            MapKind::Glow => &mut self.glow,
        }
    }
}

/// What becomes different about the picture on a surface.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum TextureChange {
    /// There is none any more.
    Remove,
    /// It is this one.
    Put(Texture),
    /// The same picture, but larger or elsewhere. Does nothing where there is none.
    Adjust(TextureAdjustment),
    /// Without this one of the further pictures. The number that it belongs to is again what it
    /// usually is.
    RemoveMap(MapKind),
}

/// Whatever is left out stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, optional_fields))]
pub struct TextureAdjustment {
    /// How wide the picture is on the surface, in metres. The height changes with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    /// How far it is turned to the left, in radians.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<f32>,
    /// How far its middle is from the middle of each flat piece, to the right and upwards.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shift: Option<[f32; 2]>,
}

impl Texture {
    pub(crate) fn checked(self) -> Result<Self, CoreError> {
        let within = |value: f32, [min, max]: [f32; 2]| match (min..=max).contains(&value) {
            true => Ok(()),
            false => Err(CoreError::ValueOutOfRange { min, max }),
        };
        for side in self.size {
            within(side, SIZES)?;
        }
        within(self.turn, [-MAX_TURN, MAX_TURN])?;
        for way in self.shift {
            within(way, [-SIZES[1], SIZES[1]])?;
        }
        Ok(self)
    }

    /// All pictures that it shows, some of them perhaps twice.
    pub(crate) fn images(&self) -> impl Iterator<Item = ImageId> + use<> {
        let maps = self.maps.all().into_iter().flatten();
        std::iter::once(self.image).chain(maps)
    }

    /// The same with other numbers for the pictures.
    pub(crate) fn with_images<E>(
        mut self,
        mut number: impl FnMut(ImageId) -> Result<ImageId, E>,
    ) -> Result<Self, E> {
        self.image = number(self.image)?;
        let Maps {
            roughness,
            metallic,
            bumps,
            glow,
        } = &mut self.maps;
        for image in [roughness, metallic, bumps, glow].into_iter().flatten() {
            *image = number(*image)?;
        }
        Ok(self)
    }

    /// Where a place of the surface is in the picture: from 0 to 1 from the left and from below,
    /// and on beyond that where the picture lies there again.
    pub(crate) fn place_in_picture(&self, place: [f32; 2]) -> [f32; 2] {
        let from_middle =
            DVec2::from(place.map(f64::from)) - DVec2::from(self.shift.map(f64::from));
        let straight = DVec2::from_angle(-f64::from(self.turn)).rotate(from_middle);
        let place = straight / DVec2::from(self.size.map(f64::from)) + 0.5;
        place.as_vec2().to_array()
    }

    /// The smallest one that covers all these places without beginning anew, in their middle.
    /// `pixels` are its width and height.
    fn covering(image: ImageId, pixels: [u32; 2], places: impl Iterator<Item = [f32; 2]>) -> Self {
        let mut low = DVec2::INFINITY;
        let mut high = DVec2::NEG_INFINITY;
        for place in places {
            let place = DVec2::from(place.map(f64::from));
            (low, high) = (low.min(place), high.max(place));
        }
        // Without any place, or with only one, every size is as good as another.
        let is_something = (high - low).max_element() > 0.0;
        let (low, high) = match is_something {
            true => (low, high),
            false => (DVec2::splat(-0.5), DVec2::splat(0.5)),
        };
        let proportion = proportion(pixels);
        let area = high - low;
        let [least, most] = SIZES.map(f64::from);
        let width = area.x.max(area.y * proportion);
        // Also the shorter side has to be possible.
        let width = width.clamp(least * proportion.max(1.0), most * proportion.min(1.0));
        Self {
            image,
            size: DVec2::new(width, width / proportion).as_vec2().to_array(),
            turn: 0.0,
            shift: low.midpoint(high).as_vec2().to_array(),
            maps: Maps::default(),
        }
    }

    /// One picture for the whole surface, which has its places in the square from 0 to 1 for it:
    /// exactly this square, whatever its proportions are and wherever the pieces lie in it.
    fn filling(image: ImageId) -> Self {
        Self {
            image,
            size: [1.0; 2],
            turn: 0.0,
            shift: [0.5; 2],
            maps: Maps::default(),
        }
    }

    fn is_filling(&self) -> bool {
        let Self {
            size, turn, shift, ..
        } = *self;
        (size, turn, shift) == ([1.0; 2], 0.0, [0.5; 2])
    }

    /// Another picture at the same place. It keeps its own proportions, unless the old one did not
    /// either, or others lie there as well: then it is meant for exactly this place.
    fn with_image(self, image: ImageId, old: [u32; 2], new: [u32; 2]) -> Self {
        let [width, height] = self.size.map(f64::from);
        let is_stretched = (width / height / proportion(old) - 1.0).abs() > 1e-3;
        let height = match is_stretched || !self.maps.is_empty() {
            true => height,
            false => width / proportion(new),
        };
        Self {
            image,
            size: [self.size[0], height as f32],
            ..self
        }
    }
}

/// Width by height.
fn proportion([width, height]: [u32; 2]) -> f64 {
    f64::from(width.max(1)) / f64::from(height.max(1))
}

impl TextureChange {
    pub(crate) fn of(self, texture: Option<Texture>) -> Option<Texture> {
        match self {
            Self::Remove => None,
            Self::Put(texture) => Some(texture),
            Self::Adjust(change) => texture.map(|old| {
                let [width, height] = old.size;
                Texture {
                    size: match change.width {
                        Some(new) => [new, height * (new / width)],
                        None => old.size,
                    },
                    turn: change.turn.unwrap_or(old.turn),
                    shift: change.shift.unwrap_or(old.shift),
                    ..old
                }
            }),
            Self::RemoveMap(kind) => texture.map(|mut old| {
                *old.maps.of_kind(kind) = None;
                old
            }),
        }
    }
}

/// Whether there is a place for each corner, or no corner at all.
fn has_places(mesh: &MeshData) -> bool {
    mesh.corner_count() == 0 || !mesh.uvs().is_empty()
}

impl Document {
    /// The numbers in it are possible, and its picture is there.
    pub(crate) fn checked_look(&self, look: MaterialLook) -> Result<MaterialLook, CoreError> {
        let look = look.checked()?;
        for image in look.texture.iter().flat_map(Texture::images) {
            self.image(image)?;
        }
        Ok(look)
    }

    fn has_texture(&self, id: MaterialId) -> bool {
        self.material(id).is_ok_and(|it| it.look.texture.is_some())
    }

    fn shows_texture(&self, paint: Paint) -> bool {
        match paint {
            Paint::Plain => false,
            Paint::Material(id) => self.has_texture(id),
            Paint::Look(look) => look.texture.is_some(),
            Paint::Pattern(_) => true,
            Paint::Change(change) => matches!(change.texture, Some(TextureChange::Put(_))),
        }
    }

    /// Of these objects those whose surface has not been laid out flat yet.
    pub(crate) fn without_places(
        &self,
        ids: impl IntoIterator<Item = ObjectId>,
    ) -> Result<BTreeSet<ObjectId>, CoreError> {
        let mut found = BTreeSet::new();
        for id in ids {
            if !has_places(self.mesh(self.object(id)?.mesh)?) {
                found.insert(id);
            }
        }
        Ok(found)
    }

    /// Those that need places once they are painted so.
    pub(crate) fn without_places_for(
        &self,
        paint: Paint,
        ids: impl IntoIterator<Item = ObjectId>,
    ) -> Result<BTreeSet<ObjectId>, CoreError> {
        match self.shows_texture(paint) {
            true => self.without_places(ids),
            false => Ok(BTreeSet::new()),
        }
    }

    /// Whatever a command has done: a surface with a picture has places for it.
    pub(crate) fn lay_out_textured(&mut self) -> Result<(), CoreError> {
        let textured = self.materials().filter(|(_, it)| it.look.texture.is_some());
        let textured: BTreeSet<_> = textured.map(|(id, _)| id).collect();
        if textured.is_empty() {
            return Ok(());
        }
        let shows_one = |(_, object): &(ObjectId, &Arc<Object>)| {
            object.palette.materials().any(|id| textured.contains(&id))
        };
        let ids: Vec<_> = self.objects().filter(shows_one).map(|(id, _)| id).collect();
        let ids = self.without_places(ids)?;
        unwrap::lay_out(self, &ids, Task::LayOut(Layout::Pieces))
    }

    /// Gives the surface places if it has none.
    pub(crate) fn lay_out_first(&mut self, id: ObjectId) -> Result<(), CoreError> {
        let ids = self.without_places([id])?;
        unwrap::lay_out(self, &ids, Task::LayOut(Layout::Pieces))
    }

    /// Whether an object made of this mesh shows a picture.
    pub(crate) fn has_picture(&self, mesh: MeshId) -> bool {
        let mut objects = self.objects().filter(|(_, object)| object.mesh == mesh);
        objects.any(|(_, object)| object.palette.materials().any(|id| self.has_texture(id)))
    }

    /// For meshes that have been laid out anew (`layout`). A pattern stays as large on the surface
    /// as it was. Any other picture is there once and shows all of the surface: in a square it
    /// fills the square. If that was so before, it stays where somebody may have put it since.
    pub(crate) fn fit_pictures(
        &mut self,
        meshes: &BTreeMap<MeshId, Moved>,
        layout: Layout,
    ) -> Result<(), CoreError> {
        let has_changed =
            |(_, object): &(ObjectId, &Arc<Object>)| meshes.contains_key(&object.mesh);
        let objects = self.objects().filter(has_changed);
        let objects: Vec<_> = objects.map(|(id, object)| (id, object.mesh)).collect();
        for (id, mesh) in objects {
            let Some(&Moved {
                longer,
                lies_otherwise,
            }) = meshes.get(&mesh)
            else {
                continue;
            };
            let mesh = Arc::clone(self.mesh(mesh)?);
            self.change_looks(id, |document, slot, look| {
                let Some(old) = look.texture else {
                    return Ok(look);
                };
                let new = if document.pattern_of(&look).is_some() {
                    let size = old.size.map(|side| (f64::from(side) * longer) as f32);
                    Texture {
                        size: size.map(|side| side.clamp(SIZES[0], SIZES[1])),
                        shift: if lies_otherwise { [0.0; 2] } else { old.shift },
                        ..old
                    }
                } else if !lies_otherwise {
                    old
                } else if layout == Layout::Square {
                    Texture {
                        maps: old.maps,
                        ..Texture::filling(old.image)
                    }
                } else {
                    let pixels = document.image(old.image)?.pixels();
                    let faces = (0..mesh.face_count()).filter(|&face| mesh.slot(face) == slot);
                    let places = faces.flat_map(|face| mesh.uvs_of(face).iter().copied());
                    Texture {
                        maps: old.maps,
                        ..Texture::covering(old.image, pixels, places)
                    }
                };
                let texture = Some(new);
                Ok(MaterialLook { texture, ..look })
            })?;
        }
        Ok(())
    }

    /// Puts a picture on whole objects. It covers each of them once; an object that shows one
    /// already has the new one at the same place and in the same size. With `map` it is not for
    /// the colours but one of the further pictures.
    pub(crate) fn texture_objects(
        &mut self,
        ids: &BTreeSet<ObjectId>,
        image: Image,
        map: Option<MapKind>,
    ) -> Result<(), CoreError> {
        unwrap::lay_out(
            self,
            &self.without_places(ids.iter().copied())?,
            Task::LayOut(Layout::Pieces),
        )?;
        let pixels = image.pixels();
        let image = self.add_image(Arc::new(image));
        for &id in ids {
            let object = self.object(id)?;
            let known = object.palette.materials().next();
            let mesh = Arc::clone(self.mesh(object.mesh)?);
            let places = mesh.uvs().iter().copied();
            let fills = mesh
                .laid()
                .is_some_and(|laid| laid.layout == Layout::Square);
            let change = self.texture_for(known, (image, pixels, map), places, fills)?;
            self.paint_objects(&[id].into(), Paint::Change(change))?;
        }
        Ok(())
    }

    /// The same for the selected faces of the edited object, or all if none is; with `only`, these
    /// instead.
    pub(crate) fn texture_faces(
        &mut self,
        image: Image,
        map: Option<MapKind>,
        only: Option<&[u32]>,
    ) -> Result<(), CoreError> {
        let id = self.editing()?.object;
        let is_meant = self.painted_faces(only)?;
        self.lay_out_first(id)?;
        let pixels = image.pixels();
        let image = self.add_image(Arc::new(image));
        let object = self.object(id)?;
        let mesh = Arc::clone(self.mesh(object.mesh)?);
        let meant = (0..mesh.face_count()).filter(|&face| is_meant.get(face) == Some(&true));
        let first = meant.clone().next().map(|face| mesh.slot(face));
        let known = first.and_then(|slot| object.palette.material(slot));
        // On some of the faces it is a label.
        let fills = mesh
            .laid()
            .is_some_and(|laid| laid.layout == Layout::Square)
            && meant.clone().count() == mesh.face_count();
        let places = meant.flat_map(|face| mesh.uvs_of(face).iter().copied());
        let change = self.texture_for(known, (image, pixels, map), places, fills)?;
        self.paint_faces(Paint::Change(change), only)
    }

    /// What changes about a surface that gets this picture, if `known` is on it now. The first one
    /// covers the places, or the whole square if it `fills` that.
    fn texture_for(
        &mut self,
        known: Option<MaterialId>,
        (image, pixels, map): (ImageId, [u32; 2], Option<MapKind>),
        places: impl Iterator<Item = [f32; 2]>,
        fills: bool,
    ) -> Result<LookChange, CoreError> {
        let first = |image| match fills {
            true => Texture::filling(image),
            false => Texture::covering(image, pixels, places),
        };
        let known = known.map(|id| Ok::<_, CoreError>(self.material(id)?.look));
        let known = known.transpose()?;
        let old = known.and_then(|look| look.texture);
        if let Some(kind) = map {
            let mut texture = match old {
                Some(old) => old,
                None => {
                    let white = Image::new(ImageBytes::from(WHITE_PICTURE))?;
                    first(self.add_image(Arc::new(white)))
                }
            };
            let is_first = texture.maps.of_kind(kind).replace(image).is_none();
            let glows = known.is_some_and(|look| look.glow > 0.0);
            // At first it should look as the picture says; the number can be turned down later.
            let full = |is_meant: bool| (is_first && is_meant).then_some(1.0);
            let starts_to_glow = kind == MapKind::Glow && !glows;
            return Ok(LookChange {
                texture: Some(TextureChange::Put(texture)),
                roughness: full(kind == MapKind::Roughness),
                metallic: full(kind == MapKind::Metallic),
                glow: full(starts_to_glow),
                glow_color: (is_first && starts_to_glow).then_some(WHITE),
                ..LookChange::default()
            });
        }
        // A pattern is there again and again, at a size that says nothing about a picture, and its
        // bumps and its glow belong to it.
        let is_pattern = known.is_some_and(|look| self.pattern_of(&look).is_some());
        if let Some(old) = old.filter(|_| !is_pattern) {
            let before = self.image(old.image)?;
            let texture = match fills && old.is_filling() {
                true => Texture { image, ..old },
                false => old.with_image(image, before.pixels(), pixels),
            };
            // So far there were only further pictures, on the colour of the surface.
            let is_first = before.bytes() == WHITE_PICTURE;
            return Ok(LookChange {
                texture: Some(TextureChange::Put(texture)),
                color: is_first.then_some(WHITE),
                ..LookChange::default()
            });
        }
        Ok(LookChange {
            texture: Some(TextureChange::Put(first(image))),
            // The colour of the surface tints the picture. At first it should look as it is.
            color: Some(WHITE),
            ..LookChange::default()
        })
    }

    /// Reference pictures become flat objects that show the same in the same place. The others of
    /// these objects stay as they are.
    pub(crate) fn cards_to_planes(&mut self, ids: &BTreeSet<ObjectId>) -> Result<(), CoreError> {
        let mut found = false;
        for &id in ids {
            let object = self.object(id)?;
            let Some(card) = object.image else {
                continue;
            };
            found = true;
            let [width, _, height] = object.transform.scale;
            let to_the_right = if card.look.mirrored { -width } else { width };
            let mesh = MeshData::clone(self.mesh(object.mesh)?);
            let corners = mesh.corners().iter();
            let points = corners.filter_map(|&corner| mesh.points().get(corner as usize));
            // A card stands upright and looks to -Y.
            let places = points.map(|[x, _, z]| [x * to_the_right, z * height]);
            let places = places.collect();
            let mesh = self.add_mesh(Arc::new(mesh.with_uvs(places)?));
            let pixels = self.image(card.image)?.pixels();
            // One that was squeezed by an older version still shows all of its picture.
            let size = [width, (f64::from(height) / proportion(pixels)) as f32];
            let look = MaterialLook {
                color: WHITE,
                transparency: 1.0 - card.look.opacity,
                texture: Some(Texture {
                    image: card.image,
                    size: size.map(|side| side.clamp(SIZES[0], SIZES[1])),
                    turn: 0.0,
                    shift: [0.0; 2],
                    maps: Maps::default(),
                }),
                ..MaterialLook::default()
            };
            let object = self.object_mut(id)?;
            object.mesh = mesh;
            object.image = None;
            self.paint_objects(&[id].into(), Paint::Look(look))?;
        }
        if !found {
            return Err(ImageError::NoImage.into());
        }
        // The cards themselves.
        self.drop_unused();
        Ok(())
    }

    /// Those that a card or a material shows.
    pub(crate) fn images_in_use(&self) -> BTreeSet<ImageId> {
        let cards = self.objects().filter_map(|(_, object)| object.image);
        let textures = self.materials().filter_map(|(_, it)| it.look.texture);
        let cards = cards.map(|card| card.image);
        let textures = textures.flat_map(|texture| texture.images());
        cards.chain(textures).collect()
    }
}

#[cfg(test)]
#[path = "texture_tests.rs"]
mod tests;
