//! How objects and their data are written down, shared by the file and the journal.
//!
//! Every type here refuses unknown fields. A program that skipped what it does not know would
//! lose it at the next save.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::FileError;
use crate::document::{GroupId, MeshId, Object, ObjectId, ObjectName};
use crate::edit::{Edit, Elements};
use crate::image::{Card, Image, ImageFormat};
use crate::mesh::{Look, MeshData};
use crate::modifiers::StackedModifier;
use crate::relations::Group;
use crate::text::Text;
use crate::transform::Transform;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredObject {
    pub id: ObjectId,
    name: ObjectName,
    transform: Transform,
    visible: bool,
    /// Which [`StoredData`] the object shows.
    data: MeshId,
    /// Effects, in the order in which they are applied. Since version 2.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    modifiers: Vec<StackedModifier>,
    /// For a reference picture: which data has it, and how it looks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image: Option<Card>,
    /// Whether it is cut out of what is solid in its group. Since version 2.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    hole: bool,
    group: Option<GroupId>,
    follows: Option<ObjectId>,
}

impl StoredObject {
    pub fn new(id: ObjectId, object: &Object) -> Self {
        Self {
            id,
            name: object.name.clone(),
            transform: object.transform,
            visible: object.visible,
            data: object.mesh,
            modifiers: object.modifiers.clone(),
            image: object.image,
            hole: object.hole,
            group: object.group,
            follows: object.follows,
        }
    }

    pub fn into_object(self) -> (ObjectId, Arc<Object>) {
        let object = Object {
            name: self.name,
            transform: self.transform,
            visible: self.visible,
            mesh: self.data,
            modifiers: self.modifiers,
            image: self.image,
            hole: self.hole,
            group: self.group,
            follows: self.follows,
        };
        (self.id, Arc::new(object))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredGroup {
    pub id: GroupId,
    name: ObjectName,
    parent: Option<GroupId>,
}

impl StoredGroup {
    pub fn new(id: GroupId, group: &Group) -> Self {
        Self {
            id,
            name: group.name.clone(),
            parent: group.parent,
        }
    }

    pub fn into_group(self) -> (GroupId, Arc<Group>) {
        let group = Group {
            name: self.name,
            parent: self.parent,
        };
        (self.id, Arc::new(group))
    }
}

/// Which object is being edited, and what is selected of it. Commands in a journal apply to that,
/// so it has to be there when the journal continues from a file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredEdit {
    object: ObjectId,
    selected: Elements,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    mirror: bool,
}

impl StoredEdit {
    pub fn new(edit: &Edit) -> Self {
        Self {
            object: edit.object,
            selected: Elements::clone(&edit.elements),
            mirror: edit.mirror,
        }
    }

    pub fn into_edit(self) -> Edit {
        Edit {
            object: self.object,
            elements: Arc::new(self.selected),
            mirror: self.mirror,
        }
    }
}

/// The kinds of data as they are in a document.
#[derive(Clone)]
pub(crate) enum Block {
    Mesh(Arc<MeshData>),
    Image(Arc<Image>),
}

/// What an object is made of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredData {
    /// A mesh id or an image id, depending on the kind.
    pub id: u64,
    /// Says how to read the two other fields.
    pub kind: String,
    /// Depends on the kind; for a mesh how many points, faces and corners it has, for a picture
    /// its format and size.
    pub content: Value,
    /// Where the raw numbers are: the name of a part in a file, base64 text in a journal.
    pub buffer: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MeshContent {
    points: usize,
    faces: usize,
    corners: usize,
    /// Edges that belong to no face.
    #[serde(default)]
    edges: usize,
    /// Whether marks for smooth faces follow.
    #[serde(default)]
    smooth: bool,
    /// Edges of smooth faces that look sharp, and those that look round, whatever their angle.
    #[serde(default)]
    sharp: usize,
    #[serde(default)]
    soft: usize,
    /// What it was written from.
    #[serde(default)]
    text: Option<Text>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImageContent {
    format: ImageFormat,
    pixels: [u32; 2],
}

const MESH: &str = "mesh";
const IMAGE: &str = "image";

// The next functions are the only place that knows the kinds of data. Sketches, solids and
// curves each become one more arm (and a new format version, see `FORMAT_VERSION`).

/// Kind, content and raw numbers. All numbers are little endian: x, y, z of every point (`f32`),
/// then where each face starts and where the last one ends, the point of every corner, the two
/// points of every loose edge, one bit for each face that is smooth, lowest bit first, and the
/// two points of every edge that is marked as sharp and of every one marked as soft (`u32`).
pub(crate) fn pack(mesh: &MeshData) -> (&'static str, Value, Vec<u8>) {
    let points = mesh.points().as_flattened();
    let (starts, corners) = (mesh.face_starts(), mesh.corners());
    let mut bytes = Vec::with_capacity(4 * (points.len() + starts.len() + corners.len()));
    for value in points {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    let edges = mesh.loose_edges().as_flattened();
    for value in starts.iter().chain(corners).chain(edges) {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    let mut content = json!({
        "points": mesh.point_count(),
        "faces": mesh.face_count(),
        "corners": mesh.corner_count(),
    });
    if !edges.is_empty() {
        content["edges"] = mesh.loose_edges().len().into();
    }
    if mesh.has_smooth_faces() {
        content["smooth"] = true.into();
        for start in (0..mesh.face_count()).step_by(32) {
            let marks = (0..32).filter(|bit| mesh.is_smooth(start + bit));
            let word: u32 = marks.map(|bit| 1 << bit).sum();
            bytes.extend_from_slice(&word.to_le_bytes());
        }
    }
    for (name, look) in [("sharp", Look::Sharp), ("soft", Look::Soft)] {
        let count = mesh.edges_that_look(look).count();
        if count > 0 {
            content[name] = count.into();
        }
        for value in mesh.edges_that_look(look).flatten() {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    if let Some(text) = mesh.text() {
        content["text"] = json!(**text);
    }
    (MESH, content, bytes)
}

/// The same for a picture. Its bytes are those of the PNG or JPEG file.
pub(crate) fn pack_image(image: &Image) -> (&'static str, Value, &[u8]) {
    let content = json!({ "format": image.format(), "pixels": image.pixels() });
    (IMAGE, content, image.bytes())
}

/// The opposite of [`pack`] and [`pack_image`]; `bytes` is what `data.buffer` leads to.
pub(crate) fn unpack(data: &StoredData, bytes: &[u8]) -> Result<Block, FileError> {
    match data.kind.as_str() {
        MESH => Ok(Block::Mesh(unpack_mesh(data, bytes)?.into())),
        IMAGE => Ok(Block::Image(unpack_image(data, bytes)?.into())),
        unknown => Err(FileError::UnknownContent(unknown.to_owned())),
    }
}

fn unpack_image(data: &StoredData, bytes: &[u8]) -> Result<Image, FileError> {
    let damaged = |reason: &str| FileError::unreadable(&format!("image {}", data.id), reason);
    let content = ImageContent::deserialize(&data.content).map_err(|e| damaged(&e.to_string()))?;
    let image = Image::new(bytes.into()).map_err(|error| damaged(&error.to_string()))?;
    match (content.format, content.pixels) == (image.format(), image.pixels()) {
        true => Ok(image),
        false => Err(damaged("another picture than announced")),
    }
}

fn unpack_mesh(data: &StoredData, bytes: &[u8]) -> Result<MeshData, FileError> {
    let damaged = |reason: &str| FileError::unreadable(&format!("mesh {}", data.id), reason);
    let content = MeshContent::deserialize(&data.content).map_err(|e| damaged(&e.to_string()))?;
    let (values, rest) = bytes.as_chunks::<4>();

    // Compared with what is really there before anything is reserved for it.
    let point_values = content.points.checked_mul(3);
    let starts = content.faces.checked_add(1);
    let split = point_values.and_then(|length| values.split_at_checked(length));
    let (points, indices) = split.ok_or_else(|| damaged("too few numbers"))?;
    let split = starts.and_then(|length| indices.split_at_checked(length));
    let (starts, rest_of_all) = split.ok_or_else(|| damaged("too few numbers"))?;
    let split = rest_of_all.split_at_checked(content.corners);
    let (corners, extras) = split.ok_or_else(|| damaged("too few numbers"))?;
    let words = if content.smooth {
        content.faces.div_ceil(32)
    } else {
        0
    };
    let mut extras = extras;
    let mut take = |length: Option<usize>| {
        let split = length.and_then(|length| extras.split_at_checked(length));
        let (part, rest) = split.ok_or_else(|| damaged("too few numbers"))?;
        extras = rest;
        Ok::<_, FileError>(part)
    };
    let edges = take(content.edges.checked_mul(2))?;
    let marks = take(Some(words))?;
    let sharp = take(content.sharp.checked_mul(2))?;
    let soft = take(content.soft.checked_mul(2))?;
    if !extras.is_empty() || !rest.is_empty() {
        return Err(damaged("not as many numbers as announced"));
    }

    let (points, _) = points.as_chunks::<3>();
    let point = |point: &[[u8; 4]; 3]| point.map(f32::from_le_bytes);
    let whole = |values: &[[u8; 4]]| values.iter().map(|&v| u32::from_le_bytes(v)).collect();
    let pairs = |values: &[[u8; 4]]| {
        let (pairs, _) = values.as_chunks::<2>();
        let pairs = pairs.iter().map(|pair| pair.map(u32::from_le_bytes));
        pairs.collect::<Vec<_>>()
    };
    let marks: Vec<u32> = whole(marks);
    let text = content.text.map(Text::checked).transpose();
    let text = text.map_err(|error| damaged(&error.to_string()))?;
    let smooth = (0..content.faces).map(|face| {
        let word = marks.get(face / 32).copied().unwrap_or(0);
        word >> (face % 32) & 1 == 1
    });
    MeshData::new(
        points.iter().map(point).collect(),
        whole(starts),
        whole(corners),
    )
    .and_then(|mesh| mesh.with_loose_edges(pairs(edges)))
    .and_then(|mesh| match marks.is_empty() {
        true => Ok(mesh),
        false => mesh.with_smooth(smooth.collect()),
    })
    .and_then(|mesh| mesh.with_looks(pairs(sharp), pairs(soft)))
    .map(|mesh| mesh.with_text(text.map(Into::into)))
    .map_err(|error| FileError::Mesh { id: data.id, error })
}
