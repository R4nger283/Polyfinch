//! Reference pictures: a photo, a drawing or a plan that stands in the scene as a flat card, so
//! that the user can model along it.
//!
//! A card is an object like any other, with a flat face of one metre width as its geometry; that
//! is why everything that places, groups, names and copies objects works on it. What makes it a
//! picture is [`Object::image`]. The picture itself is a block of the document of its own, once
//! for all cards that show it. Its bytes stay as they came: nothing here decodes pixels, only
//! the size is read from the header.
//!
//! [`Object::image`]: crate::Object::image

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use base64::prelude::{BASE64_STANDARD, Engine};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use thiserror::Error;

use crate::command::Command;
use crate::document::{Document, ImageId, Object, ObjectId, ObjectName};
use crate::error::CoreError;
use crate::material::Palette;
use crate::mesh::{MeshData, MeshError};
use crate::transform::Transform;

/// 20 MB. The bytes are in the file, in the journal and in the memory of the window.
pub(crate) const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
/// Graphics cards take no larger pictures.
pub(crate) const MAX_IMAGE_SIDE: u32 = 16_384;
/// Both sides multiplied. The window needs four bytes for each, however small the file is.
const MAX_IMAGE_PIXELS: u64 = 128 * 1024 * 1024;

/// Why a picture is refused. The texts are for logs.
#[derive(Debug, Clone, Copy, PartialEq, Error)]
pub enum ImageError {
    #[error("not a PNG or JPEG picture, or damaged at the beginning")]
    NotAnImage,
    #[error("the picture ends too early or is damaged in the middle")]
    Damaged,
    #[error("the picture is {} x {} pixels, not {} x {}", real[0], real[1], claimed[0], claimed[1])]
    WrongSize { real: [u32; 2], claimed: [u32; 2] },
    #[error(
        "a picture can have at most {} MB, {MAX_IMAGE_SIDE} pixels on each side and \
         {MAX_IMAGE_PIXELS} pixels altogether",
        MAX_IMAGE_BYTES / 1024 / 1024
    )]
    TooLarge,
    #[error("the opacity must be between 0 and 1")]
    OpacityOutOfRange,
    #[error("picture {id:?} does not exist")]
    NotFound { id: ImageId },
    #[error("the command needs a reference picture")]
    NoImage,
    #[error("a reference picture has no points, edges or faces that could be changed")]
    NoGeometry,
}

/// The unchanged bytes of a picture file; base64 text in JSON. Copies share them.
#[derive(Clone, PartialEq, Eq)]
pub struct ImageBytes(Arc<[u8]>);

impl ImageBytes {
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }
}

impl From<&[u8]> for ImageBytes {
    fn from(bytes: &[u8]) -> Self {
        Self(bytes.into())
    }
}

/// Without the content, which would flood every log and every failed test.
impl std::fmt::Debug for ImageBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ImageBytes({})", self.0.len())
    }
}

impl Serialize for ImageBytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&BASE64_STANDARD.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for ImageBytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let bytes = BASE64_STANDARD.decode(text).map_err(D::Error::custom)?;
        Ok(Self(bytes.into()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum ImageFormat {
    Png,
    Jpeg,
}

/// A picture file of which the beginning has been checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    format: ImageFormat,
    pixels: [u32; 2],
    bytes: ImageBytes,
}

impl Image {
    /// The largest picture file, in bytes.
    pub const MAX_BYTES: usize = MAX_IMAGE_BYTES;

    /// For asking before a file is read: many gigabytes may have been dropped on the window.
    pub fn check_byte_count(count: usize) -> Result<(), ImageError> {
        match count > MAX_IMAGE_BYTES {
            true => Err(ImageError::TooLarge),
            false => Ok(()),
        }
    }

    /// Format, width and height, as they stand in the header; nothing is copied.
    pub fn read_header(bytes: &[u8]) -> Result<(ImageFormat, [u32; 2]), ImageError> {
        Self::check_byte_count(bytes.len())?;
        let png = png_size(bytes).map(|pixels| (ImageFormat::Png, pixels));
        let found = png.or_else(|| Some((ImageFormat::Jpeg, jpeg_size(bytes)?)));
        let (format, pixels) = found.ok_or(ImageError::NotAnImage)?;
        if pixels.contains(&0) {
            return Err(ImageError::NotAnImage);
        }
        let [width, height] = pixels.map(u64::from);
        if pixels.iter().any(|&side| side > MAX_IMAGE_SIDE) || width * height > MAX_IMAGE_PIXELS {
            return Err(ImageError::TooLarge);
        }
        Ok((format, pixels))
    }

    /// Whether the file is all there, as far as that can be told without the pixels. Not every
    /// browser says so when it cannot show a picture. For new ones: what has been in a document
    /// since an earlier version stays.
    pub fn check_whole(bytes: &[u8]) -> Result<(), ImageError> {
        let is_whole = match Self::read_header(bytes)?.0 {
            ImageFormat::Png => png_is_whole(bytes),
            ImageFormat::Jpeg => jpeg_is_whole(bytes),
        };
        is_whole.then_some(()).ok_or(ImageError::Damaged)
    }

    pub fn new(bytes: ImageBytes) -> Result<Self, ImageError> {
        let (format, pixels) = Self::read_header(&bytes.0)?;
        Ok(Self {
            format,
            pixels,
            bytes,
        })
    }

    pub fn format(&self) -> ImageFormat {
        self.format
    }

    /// Width and height as the picture is shown: a photo that was taken with the camera on its
    /// side says so in its header, and is turned upright.
    pub fn pixels(&self) -> [u32; 2] {
        self.pixels
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes.0
    }

    /// The geometry of every card that shows this picture: one metre wide, upright, its middle
    /// at the origin, its front to -Y. How large it really is says the scale of the object.
    pub(crate) fn card(&self) -> Result<MeshData, MeshError> {
        let [width, height] = self.pixels.map(|side| side as f32);
        let top = height / width / 2.0;
        let corners = [[-0.5, -top], [0.5, -top], [0.5, top], [-0.5, top]];
        let points = corners.map(|[x, z]| [x, 0.0, z]).to_vec();
        MeshData::new(points, vec![0, 4], vec![0, 1, 2, 3])
    }
}

/// PNG specification, 5.2 and 11.2.2: the signature, then the chunk IHDR, which begins with
/// width and height and ends with a checksum.
fn png_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let header = bytes
        .strip_prefix(b"\x89PNG\r\n\x1a\n\0\0\0\x0d")?
        .get(..21)?;
    let (chunk, checksum) = header.split_at_checked(17)?;
    if !chunk.starts_with(b"IHDR") || crc32fast::hash(chunk) != u32_at(checksum, 0)? {
        return None;
    }
    Some([u32_at(chunk, 4)?, u32_at(chunk, 8)?])
}

/// PNG specification, 5.3: length, kind, contents and checksum, again and again up to IEND.
fn png_is_whole(bytes: &[u8]) -> bool {
    let mut rest = bytes.get(8..).unwrap_or_default();
    let mut next = || {
        let length = usize::try_from(u32_at(rest, 0)?).ok()?;
        let end = length.checked_add(8)?;
        let (chunk, checksum) = (rest.get(4..end)?, u32_at(rest, end)?);
        rest = rest.get(end.checked_add(4)?..)?;
        // A small letter: the picture can be shown without it.
        let is_needed = chunk.first()?.is_ascii_uppercase();
        (!is_needed || crc32fast::hash(chunk) == checksum).then_some(chunk)
    };
    std::iter::from_fn(&mut next).any(|chunk| chunk.starts_with(b"IEND"))
}

/// Behind the segments come the pixels, up to a marker for the end. Whatever a camera has put
/// behind that does not count.
fn jpeg_is_whole(bytes: &[u8]) -> bool {
    let segments = jpeg_segments(bytes).last();
    let pixels = segments.and_then(|(_, place)| bytes.get(place.end..));
    // It is near the end of the file, if it is there.
    pixels.is_some_and(|it| it.windows(2).rev().any(|two| two == b"\xff\xd9"))
}

/// ITU T.81, annex B: segments that each begin with a marker and their length. Gives the markers of
/// those before the pixels and where they are, and ends where the file is damaged.
fn jpeg_segments(bytes: &[u8]) -> impl Iterator<Item = (u8, Range<usize>)> {
    let is_jpeg = bytes.starts_with(b"\xff\xd8");
    let mut at = if is_jpeg { 2 } else { bytes.len() };
    std::iter::from_fn(move || {
        loop {
            if *bytes.get(at)? != 0xff {
                return None;
            }
            let marker = *bytes.get(at + 1)?;
            match marker {
                // Any number of these may stand before a marker.
                0xff => at += 1,
                // Without a length.
                0x01 | 0xd0..=0xd7 => at += 2,
                // The end, or the pixels.
                0x00 | 0xd8..=0xda => return None,
                _ => {
                    // Counts its own two bytes, but not the marker.
                    let length = usize::from(u16_at(bytes, at + 2)?);
                    let segment = at..at + 2 + length;
                    if length < 2 || segment.end > bytes.len() {
                        return None;
                    }
                    at = segment.end;
                    return Some((marker, segment));
                }
            }
        }
    })
}

/// The size is in the segment that begins a frame.
fn jpeg_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let mut lies_on_its_side = false;
    for (marker, place) in jpeg_segments(bytes) {
        let segment = bytes.get(place)?.get(4..)?;
        match marker {
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                let [height, width] = [u16_at(segment, 1)?, u16_at(segment, 3)?].map(u32::from);
                return Some(match lies_on_its_side {
                    true => [height, width],
                    false => [width, height],
                });
            }
            0xe1 => lies_on_its_side |= exif_orientation(segment).is_some_and(|way| way >= 5),
            _ => {}
        }
    }
    None
}

/// Where the camera and programs have written into a JPEG how, when and where the photo was taken
/// (Exif, XMP, IPTC), and which way the camera was held if it says so there.
pub(crate) fn camera_notes(bytes: &[u8]) -> Vec<(Range<usize>, Option<u16>)> {
    let notes = jpeg_segments(bytes).filter_map(|(marker, place)| {
        let is_note = matches!(marker, 0xe1 | 0xed);
        let segment = bytes.get(place.clone())?.get(4..)?;
        is_note.then(|| (place, exif_orientation(segment)))
    });
    notes.collect()
}

/// Exif 2.3, 4.6: a small TIFF file, in the byte order that it names. The tag 0x0112 of its first
/// directory says how the camera was held; 5 to 8 mean on its side.
fn exif_orientation(segment: &[u8]) -> Option<u16> {
    let tiff = segment.strip_prefix(b"Exif\0\0")?;
    let is_little = match tiff.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let short = |at: usize| {
        let value = u16_at(tiff, at)?;
        Some(if is_little { value.swap_bytes() } else { value })
    };
    let long = |at: usize| {
        let value = u32_at(tiff, at)?;
        Some(if is_little { value.swap_bytes() } else { value })
    };
    let directory = usize::try_from(long(4)?).ok()?;
    let entries = directory.checked_add(2)?;
    (0..usize::from(short(directory)?))
        .map_while(|index| {
            let entry = entries.checked_add(index * 12)?;
            Some((short(entry)?, short(entry.checked_add(8)?)?))
        })
        .find(|&(tag, _)| tag == 0x0112)
        .map(|(_, value)| value)
        .filter(|value| (1..=8).contains(value))
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let bytes = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes(bytes.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

/// Where the user has to stand to see a picture the right way round; named like the views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Facing {
    /// Upright, seen by looking along +Y.
    #[default]
    Front,
    /// Upright, seen by looking along -Y.
    Back,
    /// Upright, seen from the side of -X.
    Left,
    /// Upright, seen from the side of +X.
    Right,
    /// Flat, seen from above; the upper edge of the picture points to +Y.
    Top,
    /// Flat, seen from below; the upper edge of the picture points to -Y.
    Bottom,
}

impl Facing {
    /// Turns a card, which faces -Y with its upper edge to +Z.
    fn rotation(self) -> [f32; 4] {
        const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;
        match self {
            Self::Front => [0.0, 0.0, 0.0, 1.0],
            Self::Back => [0.0, 0.0, 1.0, 0.0],
            Self::Left => [0.0, 0.0, -HALF, HALF],
            Self::Right => [0.0, 0.0, HALF, HALF],
            Self::Top => [-HALF, 0.0, 0.0, HALF],
            Self::Bottom => [HALF, 0.0, 0.0, HALF],
        }
    }
}

/// What a picture is drawn over and what is drawn over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum ImageDepth {
    /// Part of the scene: hides what is behind it and is hidden by what is in front of it.
    #[default]
    Scene,
    /// Behind everything, wherever it stands.
    Behind,
    /// Over everything, wherever it stands.
    Front,
}

/// How a card shows its picture. Everything left out has its usual value.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ImageLook {
    /// From 0, invisible, to 1, the usual value.
    pub opacity: f32,
    /// What it is drawn over. Usually `scene`.
    pub depth: ImageDepth,
    /// Shows it as in a mirror, left and right swapped. Usually `false`.
    pub mirrored: bool,
    /// Clicks and selection boxes go through it; it can still be selected by its id. Usually
    /// `false`.
    pub locked: bool,
}

impl Default for ImageLook {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            depth: ImageDepth::Scene,
            mirrored: false,
            locked: false,
        }
    }
}

impl ImageLook {
    pub(crate) fn checked(self) -> Result<Self, ImageError> {
        // NaN is in no range.
        match (0.0..=1.0).contains(&self.opacity) {
            true => Ok(self),
            false => Err(ImageError::OpacityOutOfRange),
        }
    }
}

/// What makes an object a card.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Card {
    /// Cards with the same id share the picture.
    pub image: ImageId,
    pub look: ImageLook,
}

/// Everything about a new card but the picture itself: the parameters of `image.add` without
/// `data`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct NewImage {
    pub text: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub pixels: Option<[u32; 2]>,
    pub position: [f32; 3],
    pub width: f32,
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Facing>"))]
    pub facing: Facing,
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<ImageLook>"))]
    pub look: ImageLook,
}

/// What the window needs to know to load a picture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ImageInfo {
    pub id: ImageId,
    pub format: ImageFormat,
    /// Width and height as it is shown, turned upright if its header says so.
    pub pixels: [u32; 2],
    /// Size of the file.
    pub byte_count: u32,
}

impl NewImage {
    /// `bytes` is the unchanged PNG or JPEG file.
    #[must_use]
    pub fn into_command(self, bytes: &[u8]) -> Command {
        Command::AddImage {
            data: bytes.into(),
            text: self.text,
            pixels: self.pixels,
            position: self.position,
            width: self.width,
            facing: self.facing,
            look: self.look,
        }
    }
}

impl Document {
    /// Every picture that a card shows, once each.
    pub fn image_infos(&self) -> Vec<ImageInfo> {
        let info = |(id, image): (ImageId, &Arc<Image>)| ImageInfo {
            id,
            format: image.format,
            pixels: image.pixels,
            // At most `MAX_IMAGE_BYTES`.
            byte_count: image.bytes().len() as u32,
        };
        self.images().map(info).collect()
    }

    /// `ids` without the cards, for commands that change geometry. An error if nothing is left.
    pub(crate) fn without_cards(
        &self,
        ids: BTreeSet<ObjectId>,
    ) -> Result<BTreeSet<ObjectId>, CoreError> {
        let is_solid = |id: &ObjectId| !self.is_card(*id);
        let solid: BTreeSet<_> = ids.into_iter().filter(is_solid).collect();
        match solid.is_empty() {
            true => Err(ImageError::NoGeometry.into()),
            false => Ok(solid),
        }
    }

    pub(crate) fn is_card(&self, id: ObjectId) -> bool {
        self.object(id).is_ok_and(|object| object.image.is_some())
    }
}

/// Puts a picture into the scene. `object` has the name; its place and look are in `new`.
pub(crate) fn add_card(
    document: &mut Document,
    data: &ImageBytes,
    new: &NewImage,
    name: ObjectName,
) -> Result<ObjectId, CoreError> {
    let image = Image::new(data.clone())?;
    if let Some(claimed) = new.pixels
        && claimed != image.pixels
    {
        let real = image.pixels;
        return Err(ImageError::WrongSize { real, claimed }.into());
    }
    let look = new.look.checked()?;
    let transform = Transform {
        position: new.position,
        rotation: new.facing.rotation(),
        scale: [new.width; 3],
    };
    let transform = transform.checked()?;
    let mesh = document.add_mesh(Arc::new(image.card()?));
    let image = document.add_image(Arc::new(image));
    Ok(document.add_object(Object {
        name,
        transform,
        visible: true,
        mesh,
        palette: Palette::default(),
        image: Some(Card { image, look }),
        hole: false,
        group: None,
        follows: None,
        modifiers: vec![],
    }))
}

/// `to`, but stretched alike in all directions. Where width and height would change by different
/// factors, the one that changes more counts for both; a card that is only moved keeps its size,
/// also one that was squeezed by an older version.
pub(crate) fn in_proportion(from: Transform, to: Transform) -> Transform {
    let change = |axis: usize| (to.scale[axis] / from.scale[axis]).ln().abs();
    let most = if change(2) > change(0) { 2 } else { 0 };
    let scale = match change(most) < 1e-6 {
        true => from.scale,
        false => [to.scale[most]; 3],
    };
    Transform { scale, ..to }
}

/// Changes only what is given. Objects that are no pictures stay as they are.
pub(crate) fn set_look(
    document: &mut Document,
    ids: &BTreeSet<ObjectId>,
    change: impl Fn(&mut ImageLook),
) -> Result<(), CoreError> {
    let mut found = false;
    for &id in ids {
        let Some(mut card) = document.object(id)?.image else {
            continue;
        };
        found = true;
        change(&mut card.look);
        card.look = card.look.checked()?;
        document.object_mut(id)?.image = Some(card);
    }
    match found {
        true => Ok(()),
        false => Err(ImageError::NoImage.into()),
    }
}

#[cfg(test)]
#[path = "image_tests.rs"]
mod tests;
