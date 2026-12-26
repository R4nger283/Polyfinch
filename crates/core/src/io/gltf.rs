//! glTF 2.0 (Khronos): the format of game engines and the web. Y is up, lengths are metres.
//!
//! Written as `.glb`: a 12-byte header, then a chunk of JSON that describes the scene and a chunk
//! of bytes with the numbers. `.gltf` is the JSON alone, with the bytes inside as Base64; it is
//! only read.

use std::borrow::Cow;
use std::collections::BTreeMap;

use glam::{DMat3, DMat4, DQuat, DVec3};
use serde::Deserialize;
use serde::de::{Deserializer, IgnoredAny, SeqAccess, Visitor};
use serde_json::{Value, json};

use super::draft::{Draft, MAX_OBJECTS, MeshBuilder, bake};
use super::problem::{FilePart, ImportError, Loss};
use super::space::{Rest, Space, Unit, UpAxis, split, to_f32, to_f64};
use super::{ExportOptions, Format, Piece, base64, for_each_face};
use crate::error::CoreError;
use crate::mesh::MeshData;
use crate::render::curved_normals;
use crate::triangulate::triangulate;

pub(super) const FORMAT: Format = Format {
    id: "gltf",
    extensions: &["glb", "gltf"],
    unit: Unit::Metre,
    up: UpAxis::Y,
    // The standard fixes both.
    options: &[],
    read: Some(read),
    write: Some(write),
};

const MAGIC: &[u8; 4] = b"glTF";
const VERSION: u32 = 2;
const JSON_CHUNK: &[u8; 4] = b"JSON";
const BINARY_CHUNK: &[u8; 4] = b"BIN\0";

const FLOAT: u32 = 5126;
const UNSIGNED_INT: u32 = 5125;
const TRIANGLES: u32 = 4;
const VERTEX_BUFFER: u32 = 34962;
const INDEX_BUFFER: u32 = 34963;

/// The look of the viewer. Without a material, programs would show dark metal. Files with this
/// name do not lose anything when they are imported again.
const PLAIN_MATERIAL: &str = "Polyfinch plain";

// ---------------------------------------------------------------------------------- writing

fn write(pieces: &[Piece], space: &Space, _: &ExportOptions) -> Result<Vec<u8>, CoreError> {
    let mut data = BinaryData::default();
    let mut meshes: Vec<Value> = Vec::new();
    let mut mesh_numbers = BTreeMap::new();
    let mut nodes = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let mesh = *mesh_numbers.entry(piece.mesh_id).or_insert_with(|| {
            let vertices = Vertices::new(piece.mesh, space);
            meshes.push(json!({
                "name": piece.name,
                "primitives": [{
                    "attributes": {
                        "POSITION": data.add_vectors(&vertices.positions, true),
                        "NORMAL": data.add_vectors(&vertices.normals, false),
                    },
                    "indices": data.add_indices(&vertices.indices),
                    "material": 0,
                    "mode": TRIANGLES,
                }],
            }));
            meshes.len() - 1
        });
        let (position, rotation, scale) = space.transform_to_file(&piece.transform);
        nodes.push(json!({
            "name": piece.name,
            "mesh": mesh,
            "translation": to_f32(position).map(f64::from),
            "rotation": rotation.to_array(),
            "scale": scale.to_array(),
        }));
    }
    let root = json!({
        "asset": { "version": "2.0", "generator": "Polyfinch" },
        "scene": 0,
        "scenes": [{ "nodes": (0..nodes.len()).collect::<Vec<_>>() }],
        "nodes": nodes,
        "meshes": meshes,
        "materials": [{
            "name": PLAIN_MATERIAL,
            "pbrMetallicRoughness": {
                "baseColorFactor": [0.58, 0.61, 0.67, 1.0],
                "metallicFactor": 0.0,
                "roughnessFactor": 0.9,
            },
            "doubleSided": true,
        }],
        "accessors": data.accessors,
        "bufferViews": data.views,
        "buffers": [{ "byteLength": data.bytes.len() }],
    });
    container(root.to_string().into_bytes(), data.bytes)
}

fn container(mut json: Vec<u8>, binary: Vec<u8>) -> Result<Vec<u8>, CoreError> {
    json.resize(json.len().next_multiple_of(4), b' ');
    // Every number in it has 4 bytes, so its end is aligned already.
    let size = 12 + 8 + json.len() as u64 + 8 + binary.len() as u64;
    let size = u32::try_from(size).map_err(|_| CoreError::ExportTooLarge)?;
    let mut bytes = Vec::with_capacity(size as usize);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&size.to_le_bytes());
    for (kind, chunk) in [(JSON_CHUNK, json), (BINARY_CHUNK, binary)] {
        bytes.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        bytes.extend_from_slice(kind);
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// The bytes of all meshes and the JSON that describes them.
#[derive(Default)]
struct BinaryData {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl BinaryData {
    fn add_vectors(&mut self, vectors: &[[f32; 3]], with_bounds: bool) -> usize {
        let start = self.bytes.len();
        for value in vectors.iter().flatten() {
            self.bytes.extend_from_slice(&value.to_le_bytes());
        }
        let view = self.add_view(start, VERTEX_BUFFER);
        let mut accessor = json!({
            "bufferView": view,
            "componentType": FLOAT,
            "count": vectors.len(),
            "type": "VEC3",
        });
        // The standard asks for the bounds of positions, exactly as they are stored.
        if let Some(bounds) = crate::mesh::Bounds::of(vectors).filter(|_| with_bounds) {
            accessor["min"] = json!(bounds.min.map(f64::from));
            accessor["max"] = json!(bounds.max.map(f64::from));
        }
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }

    fn add_indices(&mut self, indices: &[u32]) -> usize {
        let start = self.bytes.len();
        for index in indices {
            self.bytes.extend_from_slice(&index.to_le_bytes());
        }
        let view = self.add_view(start, INDEX_BUFFER);
        self.accessors.push(json!({
            "bufferView": view,
            "componentType": UNSIGNED_INT,
            "count": indices.len(),
            "type": "SCALAR",
        }));
        self.accessors.len() - 1
    }

    fn add_view(&mut self, start: usize, target: u32) -> usize {
        self.views.push(json!({
            "buffer": 0,
            "byteOffset": start,
            "byteLength": self.bytes.len() - start,
            "target": target,
        }));
        self.views.len() - 1
    }
}

/// glTF stores one normal per vertex, so a point needs a vertex for every direction in which its
/// faces look.
#[derive(Default)]
struct Vertices {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

impl Vertices {
    /// Looks like the viewer: the same normals, and cut into the same triangles.
    fn new(mesh: &MeshData, space: &Space) -> Self {
        /// Beyond this a vertex is stored again instead of searched for: at the tip of a cone
        /// thousands of faces may meet.
        const MAX_SEARCH: usize = 8;

        let mut vertices = Self::default();
        // Faces that lie in one plane share vertices. The latest vertex of each point, and for
        // each vertex the one before it at the same point.
        let mut latest: Vec<Option<u32>> = vec![None; mesh.point_count()];
        let mut previous: Vec<Option<u32>> = Vec::new();
        let mut own = Vec::new();
        let curved = curved_normals(mesh);
        let mut corner = 0;
        for_each_face(mesh, |face, positions, normal| {
            own.clear();
            for (&point, &position) in face.iter().zip(positions) {
                let curved = curved.as_ref().and_then(|all| all.get(corner));
                corner += 1;
                let shown = to_f64(*curved.unwrap_or(&normal));
                let turned = to_f32(space.direction_to_file(shown));
                let newest = latest.get(point as usize).copied().flatten();
                let before = |&vertex: &u32| previous.get(vertex as usize).copied().flatten();
                let found = std::iter::successors(newest, before)
                    .take(MAX_SEARCH)
                    .find(|&vertex| vertices.normals.get(vertex as usize) == Some(&turned));
                own.push(found.unwrap_or_else(|| {
                    let vertex = vertices.positions.len() as u32;
                    let position = to_f32(space.point_to_file(to_f64(position)));
                    vertices.positions.push(position);
                    vertices.normals.push(turned);
                    previous.push(newest);
                    if let Some(latest) = latest.get_mut(point as usize) {
                        *latest = Some(vertex);
                    }
                    vertex
                }));
            }
            triangulate(positions, normal.map(f64::from), |triangle| {
                let vertex = |corner: u32| own.get(corner as usize).copied().unwrap_or(0);
                vertices.indices.extend(triangle.map(vertex));
            });
        });
        vertices
    }
}

// ---------------------------------------------------------------------------------- reading

/// Without these the geometry cannot be read at all.
const COMPRESSION: [&str; 3] = [
    "KHR_draco_mesh_compression",
    "EXT_meshopt_compression",
    "KHR_meshopt_compression",
];

/// Extensions that a file may demand and that change nothing in what is read here.
const HARMLESS: [&str; 5] = [
    "KHR_mesh_quantization",
    "KHR_materials_",
    "KHR_texture_",
    "EXT_texture_",
    "KHR_lights_punctual",
];

fn read(bytes: &[u8], draft: &mut Draft) -> Result<(), ImportError> {
    let (json, binary) = if bytes.starts_with(MAGIC) {
        chunks(bytes)?
    } else {
        (bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes), None)
    };
    let json = json.trim_ascii_end();
    if json.trim_ascii_start().first() != Some(&b'{') {
        return Err(ImportError::WrongFormat);
    }
    // Base64 contains neither of the two, so large models stay far below the limit.
    let entries = json.iter().filter(|&&byte| byte == b'{' || byte == b',');
    if entries.count() > MAX_JSON_ENTRIES {
        return Err(ImportError::TooManyObjects { max: MAX_OBJECTS });
    }
    let root: Root = serde_json::from_slice(json).map_err(|error| {
        if error.is_eof() {
            ImportError::Incomplete { bytes: bytes.len() }
        } else {
            ImportError::BadLine { line: error.line() }
        }
    })?;
    let major = root.asset.version.split('.').next().unwrap_or_default();
    match major.parse() {
        Ok(VERSION) => {}
        Ok(version) => return Err(ImportError::UnsupportedVersion { version }),
        Err(_) => return Err(ImportError::WrongFormat),
    }
    root.check_sizes()?;
    root.report_losses(draft)?;
    let buffers = root.buffers.iter().enumerate();
    let buffers = buffers.map(|(index, buffer)| buffer.content(index, binary));
    let file = File {
        buffers: buffers.collect(),
        triangle_count: root.triangle_count(),
        root: &root,
    };
    file.place_nodes(draft)
}

/// The JSON and, if there is one, the binary chunk of a `.glb` file.
fn chunks(bytes: &[u8]) -> Result<(&[u8], Option<&[u8]>), ImportError> {
    let incomplete = ImportError::Incomplete { bytes: bytes.len() };
    let number = |at: usize| {
        let bytes = bytes.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    let (Some(version), Some(size)) = (number(4), number(8)) else {
        return Err(incomplete);
    };
    if version != VERSION {
        return Err(ImportError::UnsupportedVersion { version });
    }
    if bytes.len() < size as usize {
        return Err(incomplete);
    }

    let (mut json, mut binary) = (None, None);
    let mut at = 12;
    while let (Some(size), Some(kind)) = (number(at), bytes.get(at + 4..at + 8)) {
        let end = (at + 8).checked_add(size as usize);
        let Some(chunk) = end.and_then(|end| bytes.get(at + 8..end)) else {
            return Err(incomplete);
        };
        if kind == JSON_CHUNK {
            json.get_or_insert(chunk);
        } else if kind == BINARY_CHUNK {
            binary.get_or_insert(chunk);
        }
        at += 8 + chunk.len();
    }
    // Some programs fill the end with zeros instead of spaces.
    let json = json.ok_or(ImportError::WrongFormat)?;
    let used = json
        .iter()
        .rposition(|&byte| byte != 0)
        .map_or(0, |last| last + 1);
    Ok((json.get(..used).unwrap_or_default(), binary))
}

/// Lists inside lists, such as the parts of a mesh, are limited together.
const MAX_JSON_ENTRIES: usize = 20_000_000;

/// No real scene gets near it. Entries can be a few bytes long but take a hundred times as much
/// memory.
const MAX_ENTRIES: usize = 100_000;

/// Keeps the first [`MAX_ENTRIES`] and counts the rest.
struct List<T> {
    items: Vec<T>,
    total: usize,
}

impl<T> Default for List<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            total: 0,
        }
    }
}

impl<T> std::ops::Deref for List<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.items
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for List<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ListVisitor<T>(std::marker::PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for ListVisitor<T> {
            type Value = List<T>;

            fn expecting(&self, text: &mut std::fmt::Formatter) -> std::fmt::Result {
                text.write_str("a list")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut entries: A) -> Result<List<T>, A::Error> {
                let mut list = List::default();
                while list.total < MAX_ENTRIES {
                    let Some(item) = entries.next_element()? else {
                        return Ok(list);
                    };
                    list.items.push(item);
                    list.total += 1;
                }
                while entries.next_element::<IgnoredAny>()?.is_some() {
                    list.total += 1;
                }
                Ok(list)
            }
        }

        deserializer.deserialize_seq(ListVisitor(std::marker::PhantomData))
    }
}

/// The parts of the JSON that matter here. Numbers are `u32` on purpose: that refuses negative
/// ones, and sums of two of them cannot overflow a `u64`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Root<'a> {
    asset: Asset,
    scene: Option<u32>,
    #[serde(default)]
    scenes: List<Scene>,
    #[serde(default)]
    nodes: List<Node>,
    #[serde(default)]
    meshes: List<Mesh>,
    #[serde(default)]
    accessors: List<Accessor>,
    #[serde(default)]
    buffer_views: List<BufferView>,
    #[serde(default, borrow)]
    buffers: List<Buffer<'a>>,
    #[serde(default)]
    materials: List<Named>,
    #[serde(default)]
    images: List<IgnoredAny>,
    #[serde(default)]
    skins: List<IgnoredAny>,
    #[serde(default)]
    animations: List<IgnoredAny>,
    #[serde(default)]
    extensions_required: List<String>,
}

#[derive(Deserialize)]
struct Asset {
    version: String,
}

#[derive(Deserialize)]
struct Named {
    name: Option<String>,
}

#[derive(Deserialize)]
struct Scene {
    #[serde(default)]
    nodes: Vec<u32>,
}

#[derive(Deserialize)]
struct Node {
    name: Option<String>,
    mesh: Option<u32>,
    #[serde(default)]
    children: Vec<u32>,
    /// Column by column. Used instead of the three below.
    matrix: Option<[f64; 16]>,
    translation: Option<[f64; 3]>,
    rotation: Option<[f64; 4]>,
    scale: Option<[f64; 3]>,
}

#[derive(Deserialize)]
struct Mesh {
    name: Option<String>,
    primitives: Vec<Primitive>,
}

/// Faces that share a material.
#[derive(Deserialize)]
struct Primitive {
    attributes: Attributes,
    indices: Option<u32>,
    mode: Option<u32>,
    #[serde(default)]
    targets: List<IgnoredAny>,
}

#[derive(Deserialize)]
struct Attributes {
    #[serde(rename = "POSITION")]
    position: Option<u32>,
    #[serde(rename = "COLOR_0")]
    color: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accessor {
    buffer_view: Option<u32>,
    #[serde(default)]
    byte_offset: u32,
    component_type: u32,
    #[serde(default)]
    normalized: bool,
    count: u32,
    #[serde(rename = "type")]
    kind: String,
    sparse: Option<Sparse>,
}

/// Replaces some entries of an accessor.
#[derive(Deserialize)]
struct Sparse {
    count: u32,
    indices: SparsePart,
    values: SparsePart,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SparsePart {
    buffer_view: u32,
    #[serde(default)]
    byte_offset: u32,
    component_type: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BufferView {
    buffer: u32,
    #[serde(default)]
    byte_offset: u32,
    byte_length: u32,
    byte_stride: Option<u32>,
}

#[derive(Deserialize)]
struct Buffer<'a> {
    #[serde(borrow)]
    uri: Option<Cow<'a, str>>,
}

impl Root<'_> {
    fn check_sizes(&self) -> Result<(), ImportError> {
        let totals = [
            self.scenes.total,
            self.nodes.total,
            self.meshes.total,
            self.accessors.total,
            self.buffer_views.total,
            self.buffers.total,
        ];
        if totals.into_iter().any(|total| total > MAX_ENTRIES) {
            return Err(ImportError::TooManyObjects { max: MAX_OBJECTS });
        }
        Ok(())
    }

    /// About how many there are, without looking at anything but the numbers.
    fn triangle_count(&self) -> usize {
        let primitives = self.meshes.iter().flat_map(|mesh| &mesh.primitives);
        let corners = primitives.filter_map(|it| it.indices.or(it.attributes.position));
        let corners = corners.filter_map(|index| self.accessors.get(index as usize));
        let sum = corners.fold(0_usize, |sum, corners| {
            sum.saturating_add(corners.count as usize)
        });
        sum / 3
    }

    fn report_losses(&self, draft: &mut Draft) -> Result<(), ImportError> {
        let required = || self.extensions_required.iter().map(String::as_str);
        if required().any(|name| COMPRESSION.contains(&name)) {
            return Err(ImportError::Compressed);
        }
        let is_unknown = |name: &&str| !HARMLESS.iter().any(|start| name.starts_with(start));
        draft.lose(
            Loss::UnknownExtensions,
            required().filter(is_unknown).count(),
        );

        let is_plain = |material: &&Named| material.name.as_deref() == Some(PLAIN_MATERIAL);
        let plain = self.materials.iter().filter(is_plain).count();
        let primitives = || self.meshes.iter().flat_map(|mesh| &mesh.primitives);
        let colored = primitives().filter(|primitive| primitive.attributes.color.is_some());
        let materials = self.materials.total - plain + colored.count();
        draft.lose(Loss::Materials, materials);
        draft.lose(Loss::Textures, self.images.total);
        draft.lose(Loss::Skins, self.skins.total);
        draft.lose(Loss::Animations, self.animations.total);
        // Every primitive of a mesh lists the same shapes.
        let shapes = |mesh: &Mesh| mesh.primitives.first().map_or(0, |p| p.targets.total);
        draft.lose(Loss::ShapeKeys, self.meshes.iter().map(shapes).sum());
        Ok(())
    }
}

impl Buffer<'_> {
    /// The error is only passed on when the buffer is used: others may hold nothing but pictures.
    fn content<'b>(
        &'b self,
        index: usize,
        binary: Option<&'b [u8]>,
    ) -> Result<Cow<'b, [u8]>, ImportError> {
        let part = FilePart::Buffer;
        let damaged = ImportError::Damaged { part, index };
        let Some(uri) = self.uri.as_deref() else {
            return binary
                .filter(|_| index == 0)
                .map(Cow::Borrowed)
                .ok_or(damaged);
        };
        let Some(data) = uri.strip_prefix("data:") else {
            return Err(ImportError::ExternalFile);
        };
        let (_, text) = data.split_once(";base64,").ok_or(damaged.clone())?;
        base64::decode(text.as_bytes())
            .map(Cow::Owned)
            .ok_or(damaged)
    }
}

/// How a single number is stored.
#[derive(Clone, Copy)]
enum Component {
    I8,
    U8,
    I16,
    U16,
    U32,
    F32,
}

impl Component {
    fn new(code: u32) -> Option<Self> {
        Some(match code {
            5120 => Self::I8,
            5121 => Self::U8,
            5122 => Self::I16,
            5123 => Self::U16,
            UNSIGNED_INT => Self::U32,
            FLOAT => Self::F32,
            _ => return None,
        })
    }

    fn size(self) -> usize {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::U32 | Self::F32 => 4,
        }
    }

    fn read(self, bytes: &[u8]) -> Option<f64> {
        Some(match self {
            Self::I8 => i8::from_le_bytes(bytes.try_into().ok()?).into(),
            Self::U8 => u8::from_le_bytes(bytes.try_into().ok()?).into(),
            Self::I16 => i16::from_le_bytes(bytes.try_into().ok()?).into(),
            Self::U16 => u16::from_le_bytes(bytes.try_into().ok()?).into(),
            Self::U32 => u32::from_le_bytes(bytes.try_into().ok()?).into(),
            Self::F32 => f32::from_le_bytes(bytes.try_into().ok()?).into(),
        })
    }

    /// Whole numbers may stand for fractions: the largest one means 1.
    fn largest(self) -> f64 {
        match self {
            Self::I8 => i8::MAX.into(),
            Self::U8 => u8::MAX.into(),
            Self::I16 => i16::MAX.into(),
            Self::U16 => u16::MAX.into(),
            Self::U32 | Self::F32 => 1.0,
        }
    }
}

/// `count` entries of `W` numbers each. Entries are read one by one when somebody asks, so a
/// large `count` in the file costs nothing.
struct Numbers<'a, const W: usize> {
    /// From the first entry on. `None` means that all of them are 0.
    bytes: Option<&'a [u8]>,
    /// Bytes from one entry to the next.
    stride: usize,
    component: Component,
    normalized: bool,
    count: usize,
    /// Which entries are replaced, in ascending order, and by what.
    replaced: Option<Box<(Numbers<'a, 1>, Numbers<'a, W>)>>,
}

impl<const W: usize> Numbers<'_, W> {
    fn get(&self, index: usize) -> Option<[f64; W]> {
        if index >= self.count {
            return None;
        }
        if let Some((places, values)) = self.replaced.as_deref()
            && let Some(at) = places.find(index)
        {
            return values.get(at);
        }
        let mut entry = [0.0; W];
        let Some(bytes) = self.bytes else {
            return Some(entry);
        };
        let start = index.checked_mul(self.stride)?;
        let size = self.component.size();
        let mut stored = bytes.get(start..)?.chunks_exact(size);
        for value in &mut entry {
            *value = self.component.read(stored.next()?)?;
            if self.normalized {
                *value = (*value / self.component.largest()).max(-1.0);
            }
        }
        Some(entry)
    }
}

impl Numbers<'_, 1> {
    fn get_index(&self, index: usize) -> Option<usize> {
        self.get(index).map(|[value]| value as usize)
    }

    /// Where `wanted` is in an ascending list.
    fn find(&self, wanted: usize) -> Option<usize> {
        let (mut low, mut high) = (0, self.count);
        while low < high {
            let middle = low + (high - low) / 2;
            match self.get_index(middle)?.cmp(&wanted) {
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Equal => return Some(middle),
                std::cmp::Ordering::Greater => high = middle,
            }
        }
        None
    }
}

struct File<'a> {
    root: &'a Root<'a>,
    /// For the progress only.
    triangle_count: usize,
    buffers: Vec<Result<Cow<'a, [u8]>, ImportError>>,
}

impl File<'_> {
    /// The bytes of a buffer view and the distance between its entries.
    fn view(&self, index: u32) -> Result<(&[u8], Option<u32>), ImportError> {
        let index = index as usize;
        let part = FilePart::BufferView;
        let damaged = ImportError::Damaged { part, index };
        let view = self.root.buffer_views.get(index).ok_or(damaged.clone())?;
        let buffer = self.buffers.get(view.buffer as usize);
        let buffer = buffer.ok_or(damaged.clone())?.as_ref();
        let buffer: &[u8] = buffer.map_err(Clone::clone)?;
        let start = view.byte_offset as usize;
        let end = start.checked_add(view.byte_length as usize);
        let bytes = end.and_then(|end| buffer.get(start..end));
        Ok((bytes.ok_or(damaged)?, view.byte_stride))
    }

    /// Checks that the last entry lies inside the view.
    fn stored<const W: usize>(
        &self,
        view: u32,
        byte_offset: u32,
        component: Component,
        count: u32,
    ) -> Result<Option<Numbers<'_, W>>, ImportError> {
        let (bytes, stride) = self.view(view)?;
        let size = W * component.size();
        let stride = stride.map_or(size, |stride| stride as usize);
        let bytes = bytes.get(byte_offset as usize..);
        let used = u64::from(count.saturating_sub(1)) * stride as u64 + size as u64;
        let fits = bytes.is_some_and(|bytes| used <= bytes.len() as u64);
        if stride < size || (count > 0 && !fits) {
            return Ok(None);
        }
        Ok(Some(Numbers {
            bytes,
            stride,
            component,
            normalized: false,
            count: count as usize,
            replaced: None,
        }))
    }

    fn numbers<const W: usize>(&self, index: u32) -> Result<Numbers<'_, W>, ImportError> {
        let part = FilePart::Accessor;
        let damaged = ImportError::Damaged {
            part,
            index: index as usize,
        };
        let accessor = self.root.accessors.get(index as usize);
        let accessor = accessor.ok_or(damaged.clone())?;
        let kind = if W == 1 { "SCALAR" } else { "VEC3" };
        let component = Component::new(accessor.component_type)
            .filter(|_| accessor.kind == kind)
            .ok_or(damaged.clone())?;
        let (offset, count) = (accessor.byte_offset, accessor.count);
        let mut numbers = match accessor.buffer_view {
            Some(view) => self
                .stored(view, offset, component, count)?
                .ok_or(damaged.clone())?,
            None => Numbers {
                bytes: None,
                stride: 0,
                component,
                normalized: false,
                count: count as usize,
                replaced: None,
            },
        };
        if let Some(Sparse {
            count,
            indices,
            values,
        }) = &accessor.sparse
        {
            let places = indices.component_type.and_then(Component::new);
            let places = self.stored(
                indices.buffer_view,
                indices.byte_offset,
                places.ok_or(damaged.clone())?,
                *count,
            )?;
            let values = self.stored(values.buffer_view, values.byte_offset, component, *count)?;
            let (places, mut values) = places.zip(values).ok_or(damaged)?;
            values.normalized = accessor.normalized;
            numbers.replaced = Some(Box::new((places, values)));
        }
        numbers.normalized = accessor.normalized;
        Ok(numbers)
    }

    fn mesh(&self, index: u32, draft: &mut Draft) -> Result<MeshData, ImportError> {
        let part = FilePart::Mesh;
        let damaged = ImportError::Damaged {
            part,
            index: index as usize,
        };
        let mesh = self.root.meshes.get(index as usize);
        let mut builder = MeshBuilder::default();
        for primitive in &mesh.ok_or(damaged.clone())?.primitives {
            let mode = primitive.mode.unwrap_or(TRIANGLES);
            // 0 to 3 are points and lines, 4 to 6 triangles.
            match (mode, primitive.attributes.position) {
                (0..=3, _) => draft.lose(Loss::LooseParts, 1),
                (4..=6, Some(position)) => {
                    self.add_triangles(&mut builder, draft, mode, position, primitive.indices)?;
                }
                (4..=6, None) => {}
                _ => return Err(damaged),
            }
        }
        draft.finish_mesh(builder)
    }

    fn add_triangles(
        &self,
        builder: &mut MeshBuilder,
        draft: &mut Draft,
        mode: u32,
        position: u32,
        indices: Option<u32>,
    ) -> Result<(), ImportError> {
        let damaged = |index: u32| ImportError::Damaged {
            part: FilePart::Accessor,
            index: index as usize,
        };
        let positions = self.numbers::<3>(position)?;
        let indices = match indices {
            Some(index) => Some((index, self.numbers::<1>(index)?)),
            None => None,
        };
        let corner_count = indices.as_ref().map_or(positions.count, |(_, i)| i.count);
        let triangle_count = if mode == TRIANGLES {
            corner_count / 3
        } else {
            corner_count.saturating_sub(2)
        };
        let taken = draft.triangles_taken();
        draft.take_triangles(triangle_count)?;

        for triangle in 0..triangle_count {
            draft.tell(triangle, taken + triangle, self.triangle_count);
            // A strip turns every second triangle around, a fan keeps its first corner.
            let corners = match mode {
                TRIANGLES => [0, 1, 2].map(|corner| 3 * triangle + corner),
                5 => [0, 1 + triangle % 2, 2 - triangle % 2].map(|corner| triangle + corner),
                _ => [triangle + 1, triangle + 2, 0],
            };
            let mut face = [0; 3];
            for (point, corner) in face.iter_mut().zip(corners) {
                let vertex = match &indices {
                    Some((index, numbers)) => numbers
                        .get_index(corner)
                        .filter(|&vertex| vertex < positions.count)
                        .ok_or(damaged(*index))?,
                    None => corner,
                };
                let place = positions.get(vertex).ok_or(damaged(position))?;
                let place = place.map(|value| value as f32);
                if place.iter().any(|value| !value.is_finite()) {
                    return Err(damaged(position));
                }
                // Programs repeat a point for every normal and texture seam around it.
                *point = builder.merged_point(place);
            }
            builder.face(&face);
        }
        Ok(())
    }

    /// Nodes may hang below each other. Every node with a mesh becomes an object of its own at
    /// the place where it ends up.
    fn place_nodes(&self, draft: &mut Draft) -> Result<(), ImportError> {
        let nodes = &self.root.nodes;
        let damaged = |index: usize| ImportError::Damaged {
            part: FilePart::Node,
            index,
        };
        // A node has at most one parent, so meeting one again means that they form a loop.
        let mut is_known = vec![false; nodes.len()];
        let mut visit = |list: &[u32], parent: DMat4, waiting: &mut Vec<(usize, DMat4)>| {
            let first = waiting.len();
            for &node in list {
                let node = node as usize;
                let is_known = is_known.get_mut(node).ok_or(damaged(node))?;
                if std::mem::replace(is_known, true) {
                    return Err(damaged(node));
                }
                waiting.push((node, parent));
            }
            // The last one is taken first.
            if let Some(added) = waiting.get_mut(first..) {
                added.reverse();
            }
            Ok(())
        };

        let mut waiting = Vec::new();
        visit(&self.roots()?, DMat4::IDENTITY, &mut waiting)?;
        let mut meshes = Meshes::default();
        while let Some((index, parent)) = waiting.pop() {
            let node = nodes.get(index).ok_or(damaged(index))?;
            let place = parent * node.placement();
            if !place.is_finite() {
                return Err(damaged(index));
            }
            visit(&node.children, place, &mut waiting)?;
            if let Some(mesh) = node.mesh {
                let position = place.w_axis.truncate();
                let (linear, position) = draft
                    .space
                    .affine_from_file(DMat3::from_mat4(place), position);
                let mesh_name = self.root.meshes.get(mesh as usize);
                let mesh_name = mesh_name.and_then(|mesh| mesh.name.as_deref());
                let name = node.name.as_deref().filter(|name| !name.trim().is_empty());
                let name = name.or(mesh_name).unwrap_or_default();
                let (transform, rest) = split(linear, position)?;
                match meshes.get(self, draft, mesh, rest)? {
                    Some(mesh) => draft.add_object(name, mesh, transform)?,
                    None => draft.lose(Loss::EmptyObjects, 1),
                }
            }
        }
        Ok(())
    }

    fn roots(&self) -> Result<Cow<'_, [u32]>, ImportError> {
        let index = self.root.scene.unwrap_or(0) as usize;
        if let Some(scene) = self.root.scenes.get(index) {
            return Ok(Cow::Borrowed(&scene.nodes));
        }
        if self.root.scene.is_some() {
            let part = FilePart::Scene;
            return Err(ImportError::Damaged { part, index });
        }
        // Without scenes the file is a collection: everything in it is wanted.
        let nodes = &self.root.nodes;
        let mut is_child = vec![false; nodes.len()];
        for &child in nodes.iter().flat_map(|node| &node.children) {
            if let Some(is_child) = is_child.get_mut(child as usize) {
                *is_child = true;
            }
        }
        let numbers = (0..).zip(is_child);
        let roots = numbers.filter_map(|(node, is_child)| (!is_child).then_some(node));
        Ok(Cow::Owned(roots.collect()))
    }
}

impl Node {
    fn placement(&self) -> DMat4 {
        if let Some(matrix) = &self.matrix {
            return DMat4::from_cols_array(matrix);
        }
        DMat4::from_scale_rotation_translation(
            self.scale.map_or(DVec3::ONE, DVec3::from_array),
            self.rotation
                .map_or(DQuat::IDENTITY, |q| DQuat::from_array(q).normalize()),
            self.translation.map_or(DVec3::ZERO, DVec3::from_array),
        )
    }
}

/// What has been made of the meshes of the file so far. Nodes with the same mesh share the
/// result and become linked copies.
#[derive(Default)]
struct Meshes {
    read: BTreeMap<u32, MeshData>,
    /// By number in the file and whether it is mirrored.
    added: BTreeMap<(u32, bool), Option<u32>>,
}

impl Meshes {
    /// The number of the mesh in the draft; `None` when there is nothing to see.
    fn get(
        &mut self,
        file: &File,
        draft: &mut Draft,
        number: u32,
        rest: Rest,
    ) -> Result<Option<u32>, ImportError> {
        let key = (number, rest == Rest::Mirrored);
        let can_share = !matches!(rest, Rest::Everything(_));
        if let Some(&known) = self.added.get(&key).filter(|_| can_share) {
            return Ok(known);
        }
        // Cloning copies pointers, not geometry.
        let mut mesh = match self.read.get(&number) {
            Some(mesh) => mesh.clone(),
            None => {
                let mesh = file.mesh(number, draft)?;
                self.read.insert(number, mesh.clone());
                mesh
            }
        };
        if let Some(linear) = rest.matrix() {
            draft.take_triangles(mesh.triangle_count())?;
            mesh = bake(&mesh, linear)?;
        }
        let added = draft.add_mesh(mesh);
        if can_share {
            self.added.insert(key, added);
        }
        Ok(added)
    }
}

/// A triangle as text, with its numbers inside.
#[cfg(test)]
pub(super) fn sample_text() -> Vec<u8> {
    let mut bytes = Vec::new();
    for value in [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 2.0, 0.0] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend([0_u16, 1, 2, 0].map(u16::to_le_bytes).as_flattened());
    let uri = format!(
        "data:application/octet-stream;base64,{}",
        base64::encode(&bytes)
    );
    let json = json!({
        "asset": { "version": "2.0" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "name": "Uçurtma", "mesh": 0 }],
        "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1 }] }],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" },
            { "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" },
        ],
        "bufferViews": [
            { "buffer": 0, "byteLength": 36 },
            { "buffer": 0, "byteOffset": 36, "byteLength": 8 },
        ],
        "buffers": [{ "uri": uri, "byteLength": 44 }],
    });
    serde_json::to_vec_pretty(&json).unwrap()
}

#[cfg(test)]
mod tests {
    use super::super::import;
    use super::super::tests::{export_options, flag, import_options, open, short_names};
    use super::*;
    use crate::document::{Document, ObjectInfo};
    use crate::mesh::Look;
    use crate::render::face_normal;
    use crate::shapes::Shape;
    use crate::transform::Transform;

    /// The sample after a change to its JSON.
    fn changed(change: impl FnOnce(&mut Value)) -> Vec<u8> {
        let mut json = serde_json::from_slice(&sample_text()).unwrap();
        change(&mut json);
        serde_json::to_vec(&json).unwrap()
    }

    fn refusal(bytes: &[u8]) -> ImportError {
        match import(bytes, &import_options("gltf")) {
            Err(CoreError::Import(error)) => error,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn infos(bytes: &[u8]) -> Vec<ObjectInfo> {
        open(bytes, "gltf").0.object_infos().unwrap()
    }

    fn losses(bytes: &[u8]) -> Vec<(&'static str, u32)> {
        short_names(&open(bytes, "gltf").1)
    }

    /// Where the points of the only object end up, and where its first face looks.
    fn placed(bytes: &[u8]) -> (Vec<DVec3>, DVec3) {
        let (document, _) = open(bytes, "gltf");
        let id = document.object_ids().next().unwrap();
        let place = super::super::placing(&document.object(id).unwrap().transform);
        let mesh = document.mesh_of(id).unwrap();
        let face = mesh.faces().next().unwrap().iter();
        let points: Vec<_> = face
            .map(|&point| place(mesh.points()[point as usize]))
            .collect();
        let normal = face_normal(&points.iter().copied().map(to_f32).collect::<Vec<_>>());
        (points, to_f64(normal))
    }

    fn assert_near(actual: &[DVec3], expected: &[[f64; 3]]) {
        assert_eq!(actual.len(), expected.len());
        for (actual, &expected) in actual.iter().zip(expected) {
            let gap = actual.distance(expected.into());
            assert!(gap < 1e-5, "{actual} is not {expected:?}");
        }
    }

    fn json_and_binary(bytes: &[u8]) -> (Value, &[u8]) {
        let (json, binary) = chunks(bytes).unwrap();
        (serde_json::from_slice(json).unwrap(), binary.unwrap())
    }

    #[test]
    fn the_container_follows_the_standard() {
        let mut document = Document::default();
        let transform = Transform::at([1.0, 2.0, 3.0]);
        let id = document.add_mesh_object("a", flag(), transform);
        for name in ["", "a", "ab", "abc", "abcd"] {
            let mut options = export_options("gltf");
            options.names.insert(id, name.into());
            let bytes = document.export(&options).unwrap();
            assert_eq!(bytes[..8], *b"glTF\x02\0\0\0");
            assert_eq!(bytes[8..12], (bytes.len() as u32).to_le_bytes());
            assert_eq!(bytes.len() % 4, 0);
            let json_size = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
            assert_eq!(json_size % 4, 0);
            let (json, binary) = json_and_binary(&bytes);
            assert_eq!(json["nodes"][0]["name"], name);
            assert_eq!(json["buffers"][0]["byteLength"], binary.len());

            let mut end = 0;
            for view in json["bufferViews"].as_array().unwrap() {
                assert_eq!(view["byteOffset"], end);
                end += view["byteLength"].as_u64().unwrap();
                assert_eq!(end % 4, 0);
            }
            assert_eq!(end, binary.len() as u64);
            let positions = &json["accessors"][0];
            // The flag in the axes of glTF: the nose looks to +Z.
            assert_eq!(positions["min"], json!([0.0, 0.0, 0.0]));
            assert_eq!(positions["max"], json!([1.5, 3.0, 0.5]));
            assert_eq!(json["nodes"][0]["translation"], json!([1.0, 3.0, -2.0]));
        }
    }

    #[test]
    fn vertices_look_like_those_of_the_viewer() {
        let cone = Shape::Cone {
            radius: 1.0,
            height: 1.0,
            segments: 32,
        };
        let cone = cone.mesh().unwrap();
        let smooth = cone.clone().with_smooth(vec![true; cone.face_count()]);
        let smooth = smooth.unwrap();
        // One slope of the cone gets a crease, and its base goes on around the rim.
        let looks = [([0, 32], Look::Sharp), ([0, 1], Look::Soft)];
        let marked = smooth.clone().with_edge_looks(looks.to_vec()).unwrap();
        assert_eq!(marked.edge_looks().len(), 2);
        for mesh in [flag(), cone, smooth, marked] {
            let shown = crate::render::RenderBuffers::from_mesh(&mesh).unwrap();
            let space = Space::new(Unit::Metre, UpAxis::Z);
            let written = Vertices::new(&mesh, &space);
            let corners = |indices: &[u32], positions: &[f32], normals: &[f32]| -> Vec<Vec<f32>> {
                let vertex = |&index: &u32| {
                    let range = index as usize * 3..index as usize * 3 + 3;
                    [&positions[range.clone()], &normals[range]].concat()
                };
                indices.iter().map(vertex).collect()
            };
            assert_eq!(
                corners(
                    &written.indices,
                    written.positions.as_flattened(),
                    written.normals.as_flattened()
                ),
                corners(&shown.indices, &shown.positions, &shown.normals)
            );
        }
    }

    #[test]
    fn points_get_more_vertices_at_sharp_edges() {
        let shape = Shape::Cylinder {
            radius: 1.0,
            height: 1.0,
            segments: 12,
        };
        let mesh = shape.mesh().unwrap();
        let count = |mesh: &MeshData| {
            let space = Space::new(Unit::Metre, UpAxis::Z);
            Vertices::new(mesh, &space).positions.len()
        };
        let smooth = mesh.with_smooth(vec![true; 14]).unwrap();
        // One for the side and one for the lid; without sharp rims one for both.
        assert_eq!(count(&smooth), 24 + 24);
        let by_angle = |degrees: f32| crate::edit::smooth_by_angle(&smooth, degrees.to_radians());
        assert_eq!(count(&by_angle(90.0).unwrap()), 24);
        assert_eq!(count(&by_angle(10.0).unwrap()), 24 + 48);
    }

    #[test]
    fn faces_in_one_plane_share_vertices() {
        let grid = Shape::Plane {
            size: 1.0,
            segments: 10,
        };
        let space = Space::new(Unit::Metre, UpAxis::Y);
        let count = |shape: Shape| {
            Vertices::new(&shape.mesh().unwrap(), &space)
                .positions
                .len()
        };
        assert_eq!(count(grid), 11 * 11);
        assert_eq!(count(Shape::Cube { size: 1.0 }), 24);
    }

    #[test]
    fn text_with_its_numbers_inside_is_read() {
        let (points, normal) = placed(&sample_text());
        // Y up becomes Z up; what looks to +Z in glTF looks to the front.
        assert_near(&points, &[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 2.0]]);
        assert_near(&[normal], &[[0.0, -1.0, 0.0]]);
        let info = &infos(&sample_text())[0];
        assert_eq!(info.name.custom.as_deref(), Some("Uçurtma"));
    }

    #[test]
    fn nested_nodes_end_up_where_they_belong() {
        let half = 0.5_f64.sqrt();
        let nested = |parent: Value, child: Value| {
            let bytes = changed(|json| {
                json["nodes"] = json!([{ "children": [1] }, { "mesh": 0 }]);
                for (node, extra) in [parent, child].into_iter().enumerate() {
                    for (key, value) in extra.as_object().unwrap() {
                        json["nodes"][node][key] = value.clone();
                    }
                }
            });
            let info = infos(&bytes).remove(0);
            (placed(&bytes), info)
        };

        // The child stands 1 to the right; the parent turns it to the back and lifts it.
        let turn = json!([0.0, half, 0.0, half]);
        let (placed, info) = nested(
            json!({ "rotation": turn, "translation": [0, 5, 0] }),
            json!({ "translation": [1, 0, 0], "scale": [3, 1, 1] }),
        );
        assert_near(
            &placed.0,
            &[[0.0, 1.0, 5.0], [0.0, 4.0, 5.0], [0.0, 1.0, 7.0]],
        );
        assert_near(&[placed.1], &[[1.0, 0.0, 0.0]]);
        assert!((info.size[0] - 3.0).abs() < 1e-5 && info.local_max[0] == 1.0);

        // The same with a matrix, column by column.
        let matrix = json!([0, 0, -1, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 5, 0, 1]);
        let child = json!({ "translation": [1, 0, 0], "scale": [3, 1, 1] });
        assert_near(
            &nested(json!({ "matrix": matrix }), child).0.0,
            &placed.0.map3(),
        );

        // Stretching a turned child skews it: no transform can hold that, so the points do.
        let (placed, info) = nested(json!({ "scale": [4, 1, 1] }), json!({ "rotation": skew() }));
        assert_eq!(info.transform.scale, [1.0; 3]);
        let expected = 4.0 * 0.6_f64;
        assert_near(&placed.0[1..2], &[[expected, 0.0, 0.8]]);
    }

    /// Around Z with the cosine 0.6 and the sine 0.8.
    fn skew() -> Value {
        let half = 0.8_f64.atan2(0.6) / 2.0;
        json!([0.0, 0.0, half.sin(), half.cos()])
    }

    trait Map3 {
        fn map3(&self) -> [[f64; 3]; 3];
    }

    impl Map3 for Vec<DVec3> {
        fn map3(&self) -> [[f64; 3]; 3] {
            [0, 1, 2].map(|index| self[index].to_array())
        }
    }

    #[test]
    fn mirrored_nodes_look_right_and_keep_their_size() {
        let bytes = changed(|json| {
            json["nodes"] = json!([
                { "mesh": 0, "scale": [-2, 1, 1] },
                { "mesh": 0, "scale": [-1, 1, 1], "translation": [9, 0, 0] },
                { "mesh": 0 },
            ]);
            json["scenes"][0]["nodes"] = json!([0, 1, 2]);
        });
        let infos = infos(&bytes);
        let (points, normal) = placed(&bytes);
        assert!(points.iter().any(|point| (point.x + 2.0).abs() < 1e-6));
        // A picture in a mirror still faces the one who looks.
        assert_near(&[normal], &[[0.0, -1.0, 0.0]]);
        assert_eq!(infos[0].transform.scale, [2.0, 1.0, 1.0]);
        // Both mirrored ones share a mesh; the plain one has its own.
        assert_eq!(infos[0].mesh_id, infos[1].mesh_id);
        assert_ne!(infos[0].mesh_id, infos[2].mesh_id);
    }

    #[test]
    fn strips_and_fans_become_triangles() {
        let corners = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
        let with_mode = |mode: u32, order: [usize; 4]| {
            let mut bytes = Vec::new();
            for [x, y] in order.map(|index| corners[index]) {
                bytes.extend([x, y, 0.0_f32].map(f32::to_le_bytes).as_flattened());
            }
            changed(|json| {
                json["buffers"][0]["uri"] =
                    format!("data:;base64,{}", base64::encode(&bytes)).into();
                json["bufferViews"][0]["byteLength"] = 48.into();
                json["accessors"][0]["count"] = 4.into();
                json["meshes"][0]["primitives"] =
                    json!([{ "attributes": { "POSITION": 0 }, "mode": mode }]);
            })
        };
        for bytes in [with_mode(5, [0, 1, 2, 3]), with_mode(6, [0, 1, 3, 2])] {
            let (document, _) = open(&bytes, "gltf");
            let id = document.object_ids().next().unwrap();
            let mesh = document.mesh_of(id).unwrap();
            assert_eq!((mesh.point_count(), mesh.face_count()), (4, 2));
            super::super::for_each_face(mesh, |_, _, normal| assert_eq!(normal, [0.0, -1.0, 0.0]));
        }
        // Lines come without faces.
        assert_eq!(refusal(&with_mode(1, [0, 1, 2, 3])), ImportError::Empty);
        let part = FilePart::Mesh;
        let expected = ImportError::Damaged { part, index: 0 };
        assert_eq!(refusal(&with_mode(9, [0, 1, 2, 3])), expected);
    }

    #[test]
    fn small_numbers_and_replaced_ones_are_understood() {
        // Bytes that stand for fractions, four apart, and a node that makes them larger.
        let bytes = changed(|json| {
            let data = [0_i8, 0, 0, 9, 127, 0, 0, 9, 0, -127, 0, 9].map(|v| v as u8);
            json["extensionsRequired"] = json!(["KHR_mesh_quantization"]);
            json["buffers"][0]["uri"] = format!("data:;base64,{}", base64::encode(&data)).into();
            json["bufferViews"] = json!([{ "buffer": 0, "byteLength": 12, "byteStride": 4 }]);
            json["accessors"] = json!([{
                "bufferView": 0, "componentType": 5120, "normalized": true,
                "count": 3, "type": "VEC3",
            }]);
            json["meshes"][0]["primitives"] = json!([{ "attributes": { "POSITION": 0 } }]);
            json["nodes"][0]["scale"] = json!([5, 5, 5]);
        });
        assert_near(
            &placed(&bytes).0,
            &[[0.0; 3], [5.0, 0.0, 0.0], [0.0, 0.0, -5.0]],
        );
        assert_eq!(losses(&bytes), []);

        // The second point is replaced by the third stored one, (0, 2, 0), and the third by the
        // second; without a view all others are 0.
        let bytes = changed(|json| {
            json["bufferViews"].as_array_mut().unwrap().push(json!(
                { "buffer": 0, "byteOffset": 12, "byteLength": 24 }
            ));
            json["accessors"][0] = json!({
                "componentType": 5126, "count": 3, "type": "VEC3",
                "sparse": {
                    "count": 2,
                    "indices": { "bufferView": 1, "byteOffset": 2, "componentType": 5123 },
                    "values": { "bufferView": 2 },
                },
            });
        });
        assert_near(
            &placed(&bytes).0,
            &[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 2.0]],
        );
    }

    #[test]
    fn what_cannot_come_along_is_counted() {
        let bytes = changed(|json| {
            json["materials"] = json!([{ "name": "red" }, {}, { "name": PLAIN_MATERIAL }]);
            json["images"] = json!([{ "uri": "a.png" }]);
            json["skins"] = json!([{ "joints": [0] }]);
            json["animations"] = json!([{}, {}]);
            json["extensionsRequired"] = json!(["KHR_materials_unlit", "ACME_magic"]);
            json["nodes"]
                .as_array_mut()
                .unwrap()
                .push(json!({ "mesh": 1 }));
            json["scenes"][0]["nodes"] = json!([0, 1]);
            json["meshes"].as_array_mut().unwrap().push(json!({ "primitives": [
                { "attributes": { "POSITION": 0, "COLOR_0": 0 }, "mode": 0, "targets": [{}, {}] },
            ]}));
        });
        let expected = [
            ("looseParts", 1),
            ("emptyObjects", 1),
            ("materials", 3),
            ("textures", 1),
            ("skins", 1),
            ("animations", 2),
            ("shapeKeys", 2),
            ("unknownExtensions", 1),
        ];
        assert_eq!(losses(&bytes), expected);
    }

    #[test]
    fn names_and_scenes_have_sensible_stand_ins() {
        let name = |change: fn(&mut Value)| infos(&changed(change))[0].name.custom.clone();
        let mesh_name = name(|json| {
            json["nodes"][0]["name"] = " ".into();
            json["meshes"][0]["name"] = "Kanat".into();
        });
        assert_eq!(mesh_name.as_deref(), Some("Kanat"));
        let file_name = name(|json| json["nodes"][0]["name"] = Value::Null);
        assert_eq!(file_name.as_deref(), Some("file"));
        // Without a scene everything that hangs below nothing is taken.
        let bytes = changed(|json| {
            json["nodes"] = json!([{ "mesh": 0 }, { "children": [0] }, { "mesh": 0 }]);
            json.as_object_mut().unwrap().remove("scene");
            json.as_object_mut().unwrap().remove("scenes");
        });
        assert_eq!(infos(&bytes).len(), 2);
    }

    #[test]
    fn broken_references_say_what_is_damaged() {
        use FilePart::{Accessor, Buffer, BufferView, Mesh, Node, Scene};
        type Change = fn(&mut Value);
        let cases: [(FilePart, usize, Change); 17] = [
            (Scene, 7, |json| json["scene"] = 7.into()),
            (Node, 9, |json| json["scenes"][0]["nodes"] = json!([0, 9])),
            (Node, 0, |json| json["nodes"][0]["children"] = json!([0])),
            (Node, 1, |json| {
                json["nodes"] =
                    json!([{ "children": [1] }, { "children": [2] }, { "children": [1] }]);
            }),
            (Node, 0, |json| json["scenes"][0]["nodes"] = json!([0, 0])),
            (Node, 0, |json| {
                json["nodes"][0]["rotation"] = json!([0, 0, 0, 0])
            }),
            (Mesh, 3, |json| json["nodes"][0]["mesh"] = 3.into()),
            (Accessor, 5, |json| {
                json["meshes"][0]["primitives"][0]["indices"] = 5.into()
            }),
            // More points than there are bytes.
            (Accessor, 0, |json| json["accessors"][0]["count"] = 4.into()),
            (Accessor, 0, |json| {
                json["accessors"][0]["count"] = u32::MAX.into()
            }),
            (Accessor, 0, |json| {
                json["accessors"][0]["byteOffset"] = u32::MAX.into()
            }),
            (Accessor, 0, |json| {
                json["accessors"][0]["type"] = "VEC2".into()
            }),
            (Accessor, 0, |json| {
                json["bufferViews"][0]["byteStride"] = 4.into()
            }),
            // The last index is 2.
            (Accessor, 1, |json| json["accessors"][0]["count"] = 2.into()),
            (BufferView, 1, |json| {
                json["bufferViews"][1]["byteLength"] = 9.into()
            }),
            (BufferView, 0, |json| {
                json["bufferViews"][0]["buffer"] = 1.into()
            }),
            (Buffer, 0, |json| {
                json["buffers"][0]["uri"] = "data:;base64,A*==".into()
            }),
        ];
        for (number, (part, index, change)) in cases.into_iter().enumerate() {
            let expected = ImportError::Damaged { part, index };
            assert_eq!(refusal(&changed(change)), expected, "case {number}");
        }
    }

    #[test]
    fn numbers_in_the_file_take_no_memory_and_no_time() {
        // No bytes behind it, so four thousand million zeros would be allowed by the standard.
        let endless = |primitives: usize| {
            changed(|json| {
                json["accessors"][0] = json!(
                    { "componentType": 5126, "count": 4_800_000, "type": "VEC3" }
                );
                let primitive = json!({ "attributes": { "POSITION": 0 } });
                json["meshes"][0]["primitives"] = vec![primitive; primitives].into();
            })
        };
        let too_detailed = ImportError::TooDetailed { max: 5_000_000 };
        // Broken triangles count as well: asking for them again and again must end.
        assert_eq!(refusal(&endless(4)), too_detailed);
        let huge = changed(|json| {
            json["accessors"][0] = json!(
                { "componentType": 5126, "count": u32::MAX, "type": "VEC3" }
            );
            json["meshes"][0]["primitives"] = json!([{ "attributes": { "POSITION": 0 } }]);
        });
        assert_eq!(refusal(&huge), too_detailed);

        let crowd = changed(|json| json["nodes"] = vec![json!({}); MAX_ENTRIES + 1].into());
        assert!(matches!(
            refusal(&crowd),
            ImportError::TooManyObjects { .. }
        ));
        let parts = r#"{"attributes":{}},"#.repeat(MAX_JSON_ENTRIES / 3 + 1);
        let parts = format!(r#"{{"asset":{{"version":"2.0"}},"meshes":[{{"primitives":[{parts}"#);
        assert!(matches!(
            refusal(parts.as_bytes()),
            ImportError::TooManyObjects { .. }
        ));
        let copies = changed(|json| {
            json["nodes"] = vec![json!({ "mesh": 0 }); MAX_OBJECTS + 1].into();
            json["scenes"][0]["nodes"] = (0..=MAX_OBJECTS).collect::<Vec<_>>().into();
        });
        assert!(matches!(
            refusal(&copies),
            ImportError::TooManyObjects { .. }
        ));
        // JSON inside JSON inside JSON…
        let deep = "[".repeat(1_000_000);
        let deep = format!(r#"{{"asset":{{"version":"2.0"}},"extras":{deep}"#);
        let bytes = deep.len();
        assert_eq!(refusal(deep.as_bytes()), ImportError::Incomplete { bytes });
        // A scale that no number can hold any more once it is applied twice.
        let endless = changed(|json| {
            let scale = json!([1e200, 1e200, 1e200]);
            json["nodes"] = json!([
                { "scale": scale, "children": [1] }, { "scale": scale, "mesh": 0 },
            ]);
        });
        let part = FilePart::Node;
        assert_eq!(refusal(&endless), ImportError::Damaged { part, index: 1 });
    }

    #[test]
    fn a_long_chain_of_nodes_is_walked_through() {
        let bytes = changed(|json| {
            let link =
                |next: usize| json!({ "children": [next], "translation": [0.0, 0.001, 0.0] });
            let mut nodes: Vec<_> = (1..50_000).map(link).collect();
            nodes.push(json!({ "mesh": 0 }));
            json["nodes"] = nodes.into();
        });
        let height = infos(&bytes)[0].transform.position[2];
        assert!((height - 49.999).abs() < 1e-3, "{height}");
    }

    #[test]
    fn wrong_kinds_of_files_get_their_own_answer() {
        let version = |version: &str| {
            let version = version.to_owned();
            refusal(&changed(|json| json["asset"]["version"] = version.into()))
        };
        assert_eq!(
            version("1.0"),
            ImportError::UnsupportedVersion { version: 1 }
        );
        assert_eq!(version("two"), ImportError::WrongFormat);
        let needs = |name: &str| {
            let name = name.to_owned();
            refusal(&changed(|json| json["extensionsRequired"] = json!([name])))
        };
        assert_eq!(needs("KHR_draco_mesh_compression"), ImportError::Compressed);
        let external = changed(|json| json["buffers"][0]["uri"] = "kite.bin".into());
        assert_eq!(refusal(&external), ImportError::ExternalFile);
        for bytes in [&b""[..], b"solid", b"\x89PNG", b"[1]"] {
            assert_eq!(refusal(bytes), ImportError::WrongFormat);
        }
        assert_eq!(
            refusal(b"{\n\"asset\": 3 }"),
            ImportError::BadLine { line: 2 }
        );
        let no_faces = changed(|json| json["nodes"] = json!([{}]));
        assert_eq!(refusal(&no_faces), ImportError::Empty);

        let good = Document::with_starting_cube().unwrap();
        let mut bytes = good.export(&export_options("gltf")).unwrap();
        let size = bytes.len();
        assert_eq!(
            refusal(&bytes[..size - 1]),
            ImportError::Incomplete { bytes: size - 1 }
        );
        assert_eq!(refusal(&bytes[..6]), ImportError::Incomplete { bytes: 6 });
        bytes[4] = 1;
        assert_eq!(
            refusal(&bytes),
            ImportError::UnsupportedVersion { version: 1 }
        );
    }

    #[test]
    fn coordinates_that_are_no_numbers_are_refused() {
        let mut document = Document::default();
        document.add_mesh_object("a", flag(), Transform::default());
        let good = document.export(&export_options("gltf")).unwrap();
        let binary_start = good.len() - json_and_binary(&good).1.len();
        for value in [f32::NAN, f32::NEG_INFINITY] {
            let mut bytes = good.clone();
            bytes[binary_start..binary_start + 4].copy_from_slice(&value.to_le_bytes());
            let part = FilePart::Accessor;
            assert_eq!(refusal(&bytes), ImportError::Damaged { part, index: 0 });
        }
        let mut bytes = good.clone();
        bytes[binary_start..binary_start + 4].copy_from_slice(&1e30_f32.to_le_bytes());
        assert_eq!(refusal(&bytes), ImportError::size_out_of_range());
    }
}
