//! Ready patterns to paint with: brick, wood, metal plates. Each is a few small pictures inside the
//! program, which come into the document like any other picture as soon as something is painted
//! with them.
//!
//! They have a real size: a brick is 25 cm long on a small wall as well as on a house. Where not
//! even one repetition would be there, on a cup, everything is smaller. A surface can have places
//! of its own that are not in metres, from a file or because somebody stretched it afterwards, so
//! what a metre is there is measured.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::document::{Document, ImageId, ObjectId};
use crate::edit::area_normal;
use crate::error::CoreError;
use crate::image::{Image, ImageBytes};
use crate::material::{Color, MaterialLook, Paint};
use crate::mesh::MeshData;
use crate::texture::{Maps, SIZES, Texture};
use crate::unwrap::{self, Layout};

/// A ready pattern with its colours, its bumps and how it shines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Pattern {
    /// A wall of red bricks.
    Brick,
    /// Long wooden boards.
    Planks,
    /// White glazed tiles, 20 cm wide.
    Tiles,
    Concrete,
    /// Woven cloth.
    Fabric,
    /// Brown leather.
    Leather,
    /// Metal plates with screws, as on a machine or a spaceship.
    Panel,
    /// Dark plates with lines and lamps that glow.
    Neon,
}

struct Design {
    color: &'static [u8],
    /// Green says how rough it is, and blue where it is metal.
    finish: Option<&'static [u8]>,
    bumps: &'static [u8],
    glow: Option<&'static [u8]>,
    /// Of one repetition, in metres.
    width: f32,
    /// Of all of it where no picture says it.
    roughness: f32,
    is_metal: bool,
}

/// How bright the lamps of a pattern are.
const GLOW: f32 = 2.0;
const WHITE: Color = Color([0xff; 3]);

macro_rules! picture {
    ($name:literal) => {
        include_bytes!(concat!("patterns/", $name, ".jpg")).as_slice()
    };
}

impl Pattern {
    pub const ALL: [Self; 8] = [
        Self::Brick,
        Self::Planks,
        Self::Tiles,
        Self::Concrete,
        Self::Fabric,
        Self::Leather,
        Self::Panel,
        Self::Neon,
    ];

    /// The average of its picture.
    fn tone(self) -> Color {
        Color(match self {
            Self::Brick => [0x91, 0x63, 0x52],
            Self::Planks => [0x95, 0x75, 0x57],
            Self::Tiles => [0xe4, 0xe3, 0xde],
            Self::Concrete => [0x9a, 0x99, 0x93],
            Self::Fabric => [0xcb, 0xc4, 0xb9],
            Self::Leather => [0x5f, 0x44, 0x33],
            Self::Panel => [0x80, 0x86, 0x8b],
            Self::Neon => [0x45, 0x4d, 0x56],
        })
    }

    fn design(self) -> Design {
        let design = |color, finish, bumps, width| Design {
            color,
            finish: Some(finish),
            bumps,
            glow: None,
            width,
            roughness: 1.0,
            is_metal: false,
        };
        match self {
            Self::Brick => design(
                picture!("brick-color"),
                picture!("brick-finish"),
                picture!("brick-bumps"),
                1.0,
            ),
            Self::Planks => design(
                picture!("planks-color"),
                picture!("planks-finish"),
                picture!("planks-bumps"),
                1.0,
            ),
            Self::Tiles => design(
                picture!("tiles-color"),
                picture!("tiles-finish"),
                picture!("tiles-bumps"),
                0.8,
            ),
            Self::Concrete => design(
                picture!("concrete-color"),
                picture!("concrete-finish"),
                picture!("concrete-bumps"),
                1.5,
            ),
            Self::Fabric => Design {
                color: picture!("fabric-color"),
                finish: None,
                bumps: picture!("fabric-bumps"),
                glow: None,
                width: 0.25,
                roughness: 0.96,
                is_metal: false,
            },
            Self::Leather => design(
                picture!("leather-color"),
                picture!("leather-finish"),
                picture!("leather-bumps"),
                0.35,
            ),
            Self::Panel => Design {
                is_metal: true,
                ..design(
                    picture!("panel-color"),
                    picture!("panel-finish"),
                    picture!("panel-bumps"),
                    2.0,
                )
            },
            Self::Neon => Design {
                is_metal: true,
                glow: Some(picture!("neon-glow")),
                ..design(
                    picture!("neon-color"),
                    picture!("neon-finish"),
                    picture!("neon-bumps"),
                    2.0,
                )
            },
        }
    }
}

impl Pattern {
    /// Of one repetition, in metres.
    pub(crate) fn width(self) -> f32 {
        self.design().width
    }
}

/// How large one repetition that is `width` metres wide is on these faces, in the unit of their
/// places. `scale` is that of the object.
pub(crate) fn size_on(width: f32, mesh: &MeshData, scale: [f32; 3], faces: &[usize]) -> f32 {
    let units = units_per_metre(mesh, scale, faces);
    let places = faces.iter().flat_map(|&face| mesh.uvs_of(face));
    let extent = extent_of(places.copied()) / units;
    let [least, most] = SIZES;
    (fitted(width, extent) * units).clamp(least, most)
}

/// How much further two corners are from each other in the picture than on the surface, on average:
/// 1 where the places are in metres.
pub(crate) fn units_per_metre(mesh: &MeshData, scale: [f32; 3], faces: &[usize]) -> f32 {
    let scale = DVec3::from(scale.map(f64::from));
    let (mut shown, mut real) = (0.0, 0.0);
    let (mut points, mut places) = (vec![], vec![]);
    for &face in faces {
        let corners = mesh.face(face).unwrap_or_default().iter();
        let found = corners.filter_map(|&point| mesh.points().get(point as usize));
        points.clear();
        points.extend(found.map(|point| DVec3::from(point.map(f64::from)) * scale));
        places.clear();
        let flat = mesh.uvs_of(face).iter();
        places.extend(flat.map(|&[x, y]| DVec3::new(f64::from(x), f64::from(y), 0.0)));
        real += area_normal(&points).length();
        shown += area_normal(&places).length();
    }
    stepped((shown / real).sqrt())
}

/// One of sixteen steps on the way to twice as much, so that things that are about the same get
/// the same material. What was laid out here is in metres, also where it had to give way a little
/// to lie flat.
fn stepped(units: f64) -> f32 {
    if !units.is_finite() || units <= 0.0 || (0.9..1.1).contains(&units) {
        return 1.0;
    }
    let units = units.clamp(1e-6, 1e6);
    let mut power = 1.0;
    while units < power {
        power /= 2.0;
    }
    while units >= power * 2.0 {
        power *= 2.0;
    }
    ((units / power * 16.0).round() / 16.0 * power) as f32
}

/// Half as large as often as it takes until one repetition fits into `extent`. Things that are
/// about as large get the same size this way, and with it the same material.
fn fitted(width: f32, extent: f32) -> f32 {
    let mut width = width;
    // What has no size at all gets a size that is still possible.
    for _ in 0..12 {
        if width <= extent * 1.001 {
            break;
        }
        width /= 2.0;
    }
    width
}

/// Width or height of what these places cover, whichever is larger.
fn extent_of(places: impl Iterator<Item = [f32; 2]>) -> f32 {
    let mut low = [f32::INFINITY; 2];
    let mut high = [f32::NEG_INFINITY; 2];
    for place in places {
        for (way, at) in place.into_iter().enumerate() {
            low[way] = low[way].min(at);
            high[way] = high[way].max(at);
        }
    }
    let extent = (high[0] - low[0]).max(high[1] - low[1]);
    if extent.is_finite() { extent } else { 0.0 }
}

impl Document {
    fn add_picture(&mut self, bytes: &[u8]) -> Result<ImageId, CoreError> {
        Ok(self.add_image(Arc::new(Image::new(ImageBytes::from(bytes))?)))
    }

    /// How something looks that has this pattern. `size` is that of one repetition, in the unit of
    /// the places.
    pub(crate) fn look_of_pattern(
        &mut self,
        pattern: Pattern,
        size: f32,
    ) -> Result<MaterialLook, CoreError> {
        let design = pattern.design();
        let add = |document: &mut Self, bytes: Option<&[u8]>| {
            bytes.map(|bytes| document.add_picture(bytes)).transpose()
        };
        let image = self.add_picture(design.color)?;
        let finish = add(self, design.finish)?;
        let bumps = Some(self.add_picture(design.bumps)?);
        let glow = add(self, design.glow)?;
        Ok(MaterialLook {
            color: WHITE,
            metallic: if design.is_metal { 1.0 } else { 0.0 },
            roughness: design.roughness,
            glow: if glow.is_some() { GLOW } else { 0.0 },
            glow_color: glow.map(|_| WHITE),
            texture: Some(Texture {
                image,
                size: [size; 2],
                turn: 0.0,
                shift: [0.0; 2],
                maps: Maps {
                    roughness: finish,
                    metallic: finish.filter(|_| design.is_metal),
                    bumps,
                    glow,
                },
            }),
            ..MaterialLook::default()
        })
    }

    /// How large one repetition that is `width` metres wide is on each of these objects, in the
    /// unit of its places. Afterwards all of them have some.
    pub(crate) fn sizes_on(
        &mut self,
        ids: &BTreeSet<ObjectId>,
        width: f32,
    ) -> Result<Vec<(f32, BTreeSet<ObjectId>)>, CoreError> {
        let without = self.without_places(ids.iter().copied())?;
        unwrap::lay_out(self, &without, Layout::Pieces)?;
        // Many objects often have few shapes, and those few sizes.
        let mut known = BTreeMap::new();
        let mut sizes: BTreeMap<u32, BTreeSet<ObjectId>> = BTreeMap::new();
        for &id in ids {
            let object = self.object(id)?;
            let mesh = self.mesh(object.mesh)?;
            let scale = object.transform.scale;
            let size = known
                .entry((object.mesh, scale.map(f32::to_bits)))
                .or_insert_with(|| {
                    let faces: Vec<_> = (0..mesh.face_count()).collect();
                    size_on(width, mesh, scale, &faces)
                });
            sizes.entry(size.to_bits()).or_default().insert(id);
        }
        let sizes = sizes.into_iter();
        Ok(sizes
            .map(|(size, ids)| (f32::from_bits(size), ids))
            .collect())
    }

    /// Whole objects, each in the size that suits it.
    pub(crate) fn pattern_objects(
        &mut self,
        ids: &BTreeSet<ObjectId>,
        pattern: Pattern,
    ) -> Result<(), CoreError> {
        for (size, ids) in self.sizes_on(ids, pattern.width())? {
            let look = self.look_of_pattern(pattern, size)?;
            self.paint_objects(&ids, Paint::Look(look))?;
        }
        Ok(())
    }

    /// The selected faces of the edited object, or all if none is; with `only`, these instead.
    pub(crate) fn pattern_faces(
        &mut self,
        pattern: Pattern,
        only: Option<&[u32]>,
    ) -> Result<(), CoreError> {
        let id = self.editing()?.object;
        let is_meant = self.painted_faces(only)?;
        unwrap::lay_out(self, &self.without_places([id])?, Layout::Pieces)?;
        let object = self.object(id)?;
        let mesh = self.mesh(object.mesh)?;
        let meant = (0..mesh.face_count()).filter(|&face| is_meant.get(face) == Some(&true));
        let meant: Vec<_> = meant.collect();
        let size = size_on(pattern.width(), mesh, object.transform.scale, &meant);
        let look = self.look_of_pattern(pattern, size)?;
        self.paint_faces(Paint::Look(look), only)
    }

    /// The colour that one sees from far away, for those who show no pictures.
    pub fn tone_of(&self, look: &MaterialLook) -> Color {
        let Color(tint) = look.color;
        let tone = self.pattern_of(look).map_or(WHITE, Pattern::tone).0;
        let mixed = |way: usize| u16::from(tint[way]) * u16::from(tone[way]) / 255;
        Color([0, 1, 2].map(|way| u8::try_from(mixed(way)).unwrap_or(0xff)))
    }

    /// Which pattern it is, whatever became of its size and its colour.
    pub(crate) fn pattern_of(&self, look: &MaterialLook) -> Option<Pattern> {
        let image = self.image(look.texture?.image).ok()?;
        let is_this = |it: &Pattern| image.bytes() == it.design().color;
        Pattern::ALL.into_iter().find(is_this)
    }
}

#[cfg(test)]
#[path = "patterns_tests.rs"]
mod tests;
