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
use crate::material::{Material, MaterialId, MaterialLook, Palette};
use crate::mesh::{Look, MeshData};
use crate::modifiers::StackedModifier;
use crate::relations::Group;
use crate::text::Text;
use crate::transform::Transform;
use crate::unwrap::Laid;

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
    /// The material for each slot of its faces, `null` for none. Since version 3.
    #[serde(default, skip_serializing_if = "Palette::is_plain")]
    materials: Palette,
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
            materials: object.palette.clone(),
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
            palette: self.materials,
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

/// Since version 3.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredMaterial {
    pub id: MaterialId,
    name: ObjectName,
    look: MaterialLook,
}

impl StoredMaterial {
    pub fn new(id: MaterialId, material: &Material) -> Self {
        Self {
            id,
            name: material.name.clone(),
            look: material.look,
        }
    }

    pub fn into_material(self) -> (MaterialId, Arc<Material>) {
        let material = Material {
            name: self.name,
            look: self.look,
        };
        (self.id, Arc::new(material))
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
    /// Whether the slots of the faces follow. Since version 3.
    #[serde(default)]
    slots: bool,
    /// Whether the places of the corners in a picture follow. Since version 4.
    #[serde(default)]
    uvs: bool,
    /// How these places have come about, if they do not show it. Since version 6.
    #[serde(default)]
    laid: Option<Laid>,
    /// Whether what has been painted on the points follows. Since version 5.
    #[serde(default)]
    paint: bool,
    /// Edges at which the surface is cut open when it is laid out. Since version 6.
    #[serde(default)]
    seams: usize,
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

/// Kind, content and raw numbers.
pub(crate) fn pack(mesh: &MeshData) -> (&'static str, Value, Vec<u8>) {
    let numbers = Numbers::of(mesh);
    let mut bytes = Vec::with_capacity(numbers.length());
    numbers.write(&mut |piece| bytes.extend_from_slice(piece));
    (MESH, numbers.content(), bytes)
}

/// The raw numbers of a mesh. All of them are little endian: x, y, z of every point (`f32`), then
/// where each face starts and where the last one ends, the point of every corner, the two points
/// of every loose edge, one bit for each face that is smooth, lowest bit first, the two points of
/// every edge that is marked as sharp and of every one marked as soft (`u32`), the slot of every
/// face (`u16`, filled up with a 0 if their number is odd), the place of every corner in a
/// picture, u and v (`f32`), the paint on every point: red, green, blue and how much it covers,
/// one byte each, and the two points of every edge that is a seam (`u32`).
pub(crate) struct Numbers<'a> {
    mesh: &'a MeshData,
    smooth: Vec<u32>,
    sharp: Vec<u32>,
    soft: Vec<u32>,
    /// Two in one, the first one below.
    slots: Vec<u32>,
    seams: Vec<u32>,
}

impl<'a> Numbers<'a> {
    pub fn of(mesh: &'a MeshData) -> Self {
        let faces = if mesh.has_smooth_faces() {
            mesh.face_count()
        } else {
            0
        };
        let word = |start: usize| {
            let marks = (0..32).filter(|bit| mesh.is_smooth(start + bit));
            marks.map(|bit| 1 << bit).sum()
        };
        let [sharp, soft] = [Look::Sharp, Look::Soft]
            .map(|look| mesh.edges_that_look(look).flatten().collect::<Vec<_>>());
        let slot = |face: usize| u32::from(mesh.slot(face));
        let with_slots = if mesh.slot_count() > 1 {
            mesh.face_count()
        } else {
            0
        };
        let pairs = (0..with_slots).step_by(2);
        Self {
            mesh,
            smooth: (0..faces).step_by(32).map(word).collect(),
            sharp,
            soft,
            slots: pairs
                .map(|face| slot(face) | slot(face + 1) << 16)
                .collect(),
            seams: mesh.seams().flatten().collect(),
        }
    }

    /// What [`read_mesh`] has to know about them.
    pub fn content(&self) -> Value {
        let mesh = self.mesh;
        let mut content = json!({
            "points": mesh.point_count(),
            "faces": mesh.face_count(),
            "corners": mesh.corner_count(),
        });
        if !mesh.loose_edges().is_empty() {
            content["edges"] = mesh.loose_edges().len().into();
        }
        if !self.smooth.is_empty() {
            content["smooth"] = true.into();
        }
        for (name, edges) in [("sharp", &self.sharp), ("soft", &self.soft)] {
            if !edges.is_empty() {
                content[name] = (edges.len() / 2).into();
            }
        }
        if !self.slots.is_empty() {
            content["slots"] = true.into();
        }
        if !mesh.uvs().is_empty() {
            content["uvs"] = true.into();
        }
        if let Some(laid) = mesh.laid_unseen() {
            content["laid"] = json!(laid);
        }
        if !mesh.coats().is_empty() {
            content["paint"] = true.into();
        }
        if !self.seams.is_empty() {
            content["seams"] = (self.seams.len() / 2).into();
        }
        if let Some(text) = mesh.text() {
            content["text"] = json!(**text);
        }
        content
    }

    fn whole(&self) -> [&[u32]; 7] {
        [
            self.mesh.face_starts(),
            self.mesh.corners(),
            self.mesh.loose_edges().as_flattened(),
            &self.smooth,
            &self.sharp,
            &self.soft,
            &self.slots,
        ]
    }

    /// In bytes.
    pub fn length(&self) -> usize {
        let whole: usize = self.whole().iter().map(|it| it.len()).sum();
        let corners = 2 * self.mesh.uvs().len();
        let painted = self.mesh.coats().len();
        4 * (3 * self.mesh.point_count() + whole + corners + painted + self.seams.len())
    }

    /// Gives them to `take` piece by piece.
    pub fn write(&self, take: &mut dyn FnMut(&[u8])) {
        let mut piece = vec![0; self.length().min(PIECE)];
        write_numbers(self.mesh.points().as_flattened(), &mut piece, take, |it| {
            it.to_le_bytes()
        });
        for values in self.whole() {
            write_numbers(values, &mut piece, take, |it| it.to_le_bytes());
        }
        write_numbers(self.mesh.uvs().as_flattened(), &mut piece, take, |it| {
            it.to_le_bytes()
        });
        write_numbers(self.mesh.coats(), &mut piece, take, |coat| coat);
        write_numbers(&self.seams, &mut piece, take, |it| it.to_le_bytes());
    }
}

/// `piece` is where they are put together, as large as all of them or [`PIECE`].
fn write_numbers<T: Copy>(
    values: &[T],
    piece: &mut [u8],
    take: &mut dyn FnMut(&[u8]),
    bytes: impl Fn(T) -> [u8; 4],
) {
    for values in values.chunks(PIECE / 4) {
        let (places, _) = piece.as_chunks_mut::<4>();
        for (place, &value) in places.iter_mut().zip(values) {
            *place = bytes(value);
        }
        take(&piece[..4 * values.len()]);
    }
}

/// So many bytes are written or read at once.
const PIECE: usize = 48 * 1024;

/// Bytes that come piece by piece, from wherever they are.
pub trait Source {
    /// How many are still to come.
    fn left(&self) -> usize;
    /// Fills `into`, which must not be longer than that.
    fn read(&mut self, into: &mut [u8]);
}

impl Source for &[u8] {
    fn left(&self) -> usize {
        self.len()
    }

    fn read(&mut self, into: &mut [u8]) {
        let (piece, rest) = self.split_at(into.len());
        into.copy_from_slice(piece);
        *self = rest;
    }
}

/// The same for a picture. Its bytes are those of the PNG or JPEG file.
pub(crate) fn pack_image(image: &Image) -> (&'static str, Value, &[u8]) {
    let content = json!({ "format": image.format(), "pixels": image.pixels() });
    (IMAGE, content, image.bytes())
}

/// The opposite of [`pack`] and [`pack_image`]; `bytes` is what `data.buffer` leads to.
pub(crate) fn unpack(data: &StoredData, bytes: &[u8]) -> Result<Block, FileError> {
    match data.kind.as_str() {
        MESH => {
            let mesh = read_mesh(data.id, &data.content, bytes.len(), &mut { bytes })?;
            Ok(Block::Mesh(mesh.into()))
        }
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

/// The opposite of [`Numbers`], for the mesh `id`; `length` is how many bytes there are of it.
pub(crate) fn read_mesh(
    id: u64,
    content: &Value,
    length: usize,
    source: &mut dyn Source,
) -> Result<MeshData, FileError> {
    let damaged = |reason: &str| FileError::unreadable(&format!("mesh {id}"), reason);
    let content = MeshContent::deserialize(content).map_err(|e| damaged(&e.to_string()))?;
    let words = match content.smooth {
        true => content.faces.div_ceil(32),
        false => 0,
    };
    let slot_words = match content.slots {
        true => content.faces.div_ceil(2),
        false => 0,
    };
    let places = if content.uvs { content.corners } else { 0 };
    let painted = if content.paint { content.points } else { 0 };

    // Compared with what is really there before anything is reserved for it.
    let pairs = [content.edges, content.sharp, content.soft, content.seams];
    let [edges, sharp, soft, seams] = pairs.map(|it| it.checked_mul(2));
    let starts = content.faces.checked_add(1);
    let counts = [
        content.points.checked_mul(3),
        starts,
        Some(content.corners),
        edges,
        Some(words),
        sharp,
        soft,
        Some(slot_words),
        places.checked_mul(2),
        Some(painted),
        seams,
    ];
    let count = counts
        .into_iter()
        .try_fold(0_usize, |sum, count| sum.checked_add(count?));
    if count.and_then(|count| count.checked_mul(4)) != Some(length) || length > source.left() {
        return Err(damaged("not as many numbers as announced"));
    }

    let points = read_numbers(source, content.points, |it| it.map(f32::from_le_bytes))?;
    let mut whole = |count| read_numbers(source, count, |[it]: &[_; 1]| u32::from_le_bytes(*it));
    let (starts, corners) = (whole(content.faces + 1)?, whole(content.corners)?);
    let mut pairs = |count| read_numbers(source, count, |it: &[_; 2]| it.map(u32::from_le_bytes));
    let edges = pairs(content.edges)?;
    let marks = read_numbers(source, words, |[it]: &[_; 1]| u32::from_le_bytes(*it))?;
    let mut pairs = |count| read_numbers(source, count, |it: &[_; 2]| it.map(u32::from_le_bytes));
    let (sharp, soft) = (pairs(content.sharp)?, pairs(content.soft)?);
    let slots = read_numbers(source, slot_words, |[it]: &[_; 1]| {
        let word = u32::from_le_bytes(*it);
        [word as u16, (word >> 16) as u16]
    })?;
    let slots = slots.as_flattened().get(..content.faces);
    let uvs = read_numbers(source, places, |it| it.map(f32::from_le_bytes))?;
    let coats = read_numbers(source, painted, |[coat]: &[_; 1]| *coat)?;
    let mut pairs = |count| read_numbers(source, count, |it: &[_; 2]| it.map(u32::from_le_bytes));
    let seams = pairs(content.seams)?;

    let text = content.text.map(Text::checked).transpose();
    let text = text.map_err(|error| damaged(&error.to_string()))?;
    let smooth = (0..content.faces).map(|face| {
        let word = marks.get(face / 32).copied().unwrap_or(0);
        word >> (face % 32) & 1 == 1
    });
    MeshData::new(points, starts, corners)
        .and_then(|mesh| mesh.with_loose_edges(edges))
        .and_then(|mesh| match marks.is_empty() {
            true => Ok(mesh),
            false => mesh.with_smooth(smooth.collect()),
        })
        .and_then(|mesh| match slots {
            Some(slots) => mesh.with_slots(slots.to_vec()),
            None => Ok(mesh),
        })
        .and_then(|mesh| mesh.with_uvs_laid(uvs, content.laid))
        .and_then(|mesh| mesh.with_coats(coats))
        .and_then(|mesh| mesh.with_looks(sharp, soft))
        .and_then(|mesh| mesh.with_seams(seams))
        .map(|mesh| mesh.with_text(text.map(Into::into)))
        .map_err(|error| FileError::Mesh { id, error })
}

/// `count` values that are made of `N` numbers each. Says so if there is no memory for them,
/// where everything else would end the program.
fn read_numbers<const N: usize, T>(
    source: &mut dyn Source,
    count: usize,
    value: impl Fn(&[[u8; 4]; N]) -> T,
) -> Result<Vec<T>, FileError> {
    let mut all = Vec::new();
    all.try_reserve_exact(count)
        .map_err(|_| FileError::TooLarge)?;
    let size = 4 * N;
    let mut piece = vec![0; size * count.min(PIECE / size)];
    while all.len() < count {
        let piece = &mut piece[..size * (count - all.len()).min(PIECE / size)];
        source.read(piece);
        let (numbers, _) = piece.as_chunks::<4>();
        let (values, _) = numbers.as_chunks::<N>();
        all.extend(values.iter().map(&value));
    }
    Ok(all)
}
