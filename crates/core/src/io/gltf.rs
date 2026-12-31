//! glTF 2.0 (Khronos): the format of game engines and the web. Y is up, lengths are metres.
//!
//! Written as `.glb`: a 12-byte header, then a chunk of JSON that describes the scene and a chunk
//! of bytes with the numbers. `.gltf` is the JSON alone, with the bytes inside as Base64; it is
//! only read.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use glam::{DAffine2, DMat3, DMat4, DQuat, DVec2, DVec3};
use serde::Deserialize;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Value, json};

use super::draft::{Draft, MAX_MATERIALS, MAX_OBJECTS, MeshBuilder, NO_PLACE, bake};
use super::finish::{Finish, PLAIN_MATERIAL, from_light, glow, sent_out, to_light, within};
use super::paint::color_at;
use super::pictures::{Ground, Outgoing, Way, is_upright, rough_and_metallic};
use super::problem::{FilePart, ImportError, Loss};
use super::space::{Rest, Space, Unit, UpAxis, split, to_f32, to_f64};
use super::{ExportOptions, Format, Model, base64, for_each_face};
use crate::document::ImageId;
use crate::error::CoreError;
use crate::image::{Image, ImageFormat};
use crate::material::{Color, MaterialLook};
use crate::mesh::{Bounds, MeshData};
use crate::render::curved_normals;
use crate::texture::{Maps, Texture, WHITE_PICTURE};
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
    beside: None,
    pictures: true,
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
const LINEAR: u32 = 9729;
const LINEAR_MIPMAP_LINEAR: u32 = 9987;
const REPEAT: u32 = 10497;

const TRANSMISSION: &str = "KHR_materials_transmission";
const STRENGTH: &str = "KHR_materials_emissive_strength";
const TEXTURE_TRANSFORM: &str = "KHR_texture_transform";

// ---------------------------------------------------------------------------------- writing

fn write(model: &Model, space: &Space, _: &ExportOptions) -> Result<Vec<u8>, CoreError> {
    let mut data = BinaryData::default();
    let sheets = model.finishes.iter();
    let sheets = sheets.map(|finish| Sheets::of(&finish.look?, &model.images));
    let sheets: Vec<_> = sheets.collect();
    let mut pictures = BTreeMap::new();
    for sheet in sheets.iter().flatten().flat_map(Sheets::all) {
        if !pictures.contains_key(&sheet)
            && let Some(file) = sheet.file(&model.images)
        {
            pictures.insert(sheet, file);
        }
    }
    let covers = Covers::new(&model.finishes, &sheets, &pictures);
    let whites = Whites::new(model);
    let mut shapes = BTreeMap::new();
    let mut meshes: Vec<Value> = Vec::new();
    let mut mesh_numbers = BTreeMap::new();
    let mut nodes = Vec::with_capacity(model.pieces.len());
    for piece in &model.pieces {
        // Copies in other colours have the same numbers under another name, unless pictures lie
        // on them in different ways. Paint says the colour of all that is around it as well.
        let covered = covers.of(&piece.finishes);
        let below = match piece.is_painted() {
            true => piece.colors(&model.finishes),
            false => vec![],
        };
        let shape = shapes
            .entry((piece.mesh_id, covered, below))
            .or_insert_with_key(|(_, covered, below)| {
                let slots: Vec<_> = covered.iter().map(|&number| covers.get(number)).collect();
                data.add_shape(&Vertices::new(piece.mesh, space, &slots, below))
            });
        let key = (piece.mesh_id, &piece.finishes);
        let mesh = *mesh_numbers.entry(key).or_insert_with(|| {
            let mut attributes = json!({ "POSITION": shape.positions, "NORMAL": shape.normals });
            if let Some(places) = shape.places {
                attributes["TEXCOORD_0"] = places.into();
            }
            if let Some(colors) = shape.colors {
                attributes["COLOR_0"] = colors.into();
            }
            let primitive = |&(slot, indices): &(usize, usize)| {
                let finish = piece.finishes.get(slot).copied().unwrap_or(0);
                json!({
                    "attributes": attributes,
                    "indices": indices,
                    "material": whites.number(finish, piece.is_painted()),
                    "mode": TRIANGLES,
                })
            };
            meshes.push(json!({
                "name": piece.name,
                "primitives": shape.indices.iter().map(primitive).collect::<Vec<_>>(),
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
    // A picture without holes is the same one, whatever would be behind it.
    let mut files: Vec<&Outgoing> = vec![];
    let mut numbers = BTreeMap::new();
    for (&sheet, file) in &pictures {
        let known = files.iter().position(|it| it.bytes == file.bytes);
        let number = known.unwrap_or_else(|| {
            files.push(file);
            files.len() - 1
        });
        numbers.insert(sheet, number);
    }
    let images: Vec<_> = files
        .iter()
        .map(|it| json!({ "bufferView": data.add_file(&it.bytes), "mimeType": it.kind }))
        .collect();
    let material = |(finish, is_white): (usize, bool)| {
        let look = model.finishes.get(finish)?;
        let sheets = sheets.get(finish).and_then(Option::as_ref);
        Some(material(look, is_white, sheets, &numbers))
    };
    let materials: Vec<_> = whites.materials().filter_map(material).collect();
    let mut root = json!({
        "asset": { "version": "2.0", "generator": "Polyfinch" },
        "scene": 0,
        "scenes": [{ "nodes": (0..nodes.len()).collect::<Vec<_>>() }],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials,
        "accessors": data.accessors,
        "bufferViews": data.views,
        "buffers": [{ "byteLength": data.bytes.len() }],
    });
    if !images.is_empty() {
        let texture = |source: usize| json!({ "source": source, "sampler": 0 });
        root["textures"] = (0..images.len()).map(texture).collect();
        root["images"] = images.into();
        root["samplers"] = json!([{
            "magFilter": LINEAR,
            "minFilter": LINEAR_MIPMAP_LINEAR,
            "wrapS": REPEAT,
            "wrapT": REPEAT,
        }]);
    }
    let looks = || model.finishes.iter().filter_map(|finish| finish.look);
    let extensions = [
        (STRENGTH, looks().any(|look| look.glow > 1.0)),
        (TRANSMISSION, looks().any(|look| look.transparency > 0.0)),
    ];
    let used = extensions.iter().filter(|(_, is_used)| *is_used);
    let used: Vec<_> = used.map(|(name, _)| name).collect();
    if !used.is_empty() {
        root["extensionsUsed"] = json!(used);
    }
    container(root.to_string().into_bytes(), data.bytes)
}

/// One of the pictures in the file.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Sheet {
    AsItIs(ImageId, Ground),
    Upright(ImageId, Ground),
    /// How rough something is, and where it is metal.
    Both(Option<ImageId>, Option<ImageId>),
}

impl Sheet {
    /// `None` if it would have to be changed and nobody can read it.
    fn file<'a>(self, images: &BTreeMap<ImageId, &'a Image>) -> Option<Outgoing<'a>> {
        let find = |id: ImageId| images.get(&id).copied();
        match self {
            Self::AsItIs(id, ground) => find(id).map(|it| Outgoing::of(it, ground)),
            Self::Upright(id, ground) => find(id).map(|it| Outgoing::upright(it, ground)),
            Self::Both(roughness, metallic) => {
                let [roughness, metallic] = [roughness, metallic].map(|id| id.and_then(find));
                rough_and_metallic(roughness, metallic).map(Outgoing::png)
            }
        }
    }
}

/// Those that a material shows.
struct Sheets {
    colors: Sheet,
    both: Option<Sheet>,
    bumps: Option<Sheet>,
    glow: Option<Sheet>,
}

impl Sheets {
    fn of(look: &MaterialLook, images: &BTreeMap<ImageId, &Image>) -> Option<Self> {
        let texture = look.texture?;
        let Maps {
            roughness,
            metallic,
            bumps,
            glow,
        } = texture.maps;
        let is_alone = texture.maps == Maps::default();
        let sheet = |id: ImageId, ground| {
            let image = images.get(&id);
            // Nothing shines through a JPEG.
            let ground = match image.map(|it| it.format()) {
                Some(ImageFormat::Jpeg) => Ground::White,
                _ => ground,
            };
            match is_alone || image.is_none_or(|it| is_upright(it)) {
                true => Sheet::AsItIs(id, ground),
                false => Sheet::Upright(id, ground),
            }
        };
        let numbers = |id| sheet(id, Ground::Nothing);
        Some(Self {
            colors: sheet(texture.image, Ground::White),
            both: match (roughness, metallic) {
                (None, None) => None,
                (Some(one), Some(other)) if one == other => Some(numbers(one)),
                // Whatever a picture says about metal, there is none.
                (Some(one), None) if look.metallic == 0.0 => Some(numbers(one)),
                (roughness, metallic) => Some(Sheet::Both(roughness, metallic)),
            },
            bumps: bumps.map(numbers),
            glow: glow.map(|id| sheet(id, Ground::Black)),
        })
    }

    fn all(&self) -> impl Iterator<Item = Sheet> + use<> {
        let maps = [self.both, self.bumps, self.glow];
        std::iter::once(self.colors).chain(maps.into_iter().flatten())
    }
}

/// How a picture lies on a surface. The standard knows only one place for every corner, so the size
/// and everything else goes into these places.
#[derive(Clone, Copy, PartialEq)]
struct Cover {
    /// Whichever picture that is.
    texture: Texture,
    way: Way,
}

impl Cover {
    /// From the left and from above.
    fn place(&self, place: [f32; 2]) -> [f32; 2] {
        let [u, v] = self.texture.place_in_picture(place);
        self.way.stored([u, 1.0 - v])
    }
}

/// The ways in which pictures lie on the surfaces of a model, each once.
struct Covers {
    list: Vec<Cover>,
    /// For every finish.
    numbers: Vec<Option<usize>>,
}

impl Covers {
    fn new(
        finishes: &[Finish],
        sheets: &[Option<Sheets>],
        pictures: &BTreeMap<Sheet, Outgoing>,
    ) -> Self {
        let mut list = vec![];
        let number = |(finish, sheets): (&Finish, &Option<Sheets>)| {
            let cover = Cover {
                way: pictures.get(&sheets.as_ref()?.colors)?.way,
                texture: Texture {
                    image: ImageId(0),
                    maps: Maps::default(),
                    ..finish.look?.texture?
                },
            };
            Some(list.iter().position(|it| *it == cover).unwrap_or_else(|| {
                list.push(cover);
                list.len() - 1
            }))
        };
        let numbers = finishes.iter().zip(sheets).map(number).collect();
        Self { list, numbers }
    }

    /// For the finish of every slot.
    fn of(&self, finishes: &[usize]) -> Vec<Option<usize>> {
        let number = |&finish: &usize| self.numbers.get(finish).copied().flatten();
        finishes.iter().map(number).collect()
    }

    fn get(&self, number: Option<usize>) -> Option<Cover> {
        self.list.get(number?).copied()
    }
}

/// The colour of a painted surface is on its points, and programs multiply it with that of the
/// material. So that has to be white there.
struct Whites {
    finish_count: usize,
    /// Those that only painted things have.
    only: BTreeSet<usize>,
    /// Those that others have as well. They are in the file once more.
    twice: Vec<usize>,
}

impl Whites {
    fn new(model: &Model) -> Self {
        let of = |is_painted: bool| -> BTreeSet<usize> {
            let pieces = model.pieces.iter();
            let pieces = pieces.filter(|piece| piece.is_painted() == is_painted);
            pieces.flat_map(|piece| &piece.finishes).copied().collect()
        };
        let (painted, others) = (of(true), of(false));
        Self {
            finish_count: model.finishes.len(),
            only: painted.difference(&others).copied().collect(),
            twice: painted.intersection(&others).copied().collect(),
        }
    }

    /// The finish of every material in the file, and whether it is white.
    fn materials(&self) -> impl Iterator<Item = (usize, bool)> {
        let all = 0..self.finish_count;
        let all = all.map(|finish| (finish, self.only.contains(&finish)));
        all.chain(self.twice.iter().map(|&finish| (finish, true)))
    }

    /// Which of the materials that is.
    fn number(&self, finish: usize, is_painted: bool) -> usize {
        match self.twice.binary_search(&finish) {
            Ok(place) if is_painted => self.finish_count + place,
            _ => finish,
        }
    }
}

fn material(
    finish: &Finish,
    is_white: bool,
    sheets: Option<&Sheets>,
    textures: &BTreeMap<Sheet, usize>,
) -> Value {
    let Some(look) = finish.look else {
        let color = match is_white {
            true => [1.0; 4],
            false => [0.58, 0.61, 0.67, 1.0],
        };
        return json!({
            "name": finish.name,
            "pbrMetallicRoughness": {
                "baseColorFactor": color,
                "metallicFactor": 0.0,
                "roughnessFactor": 0.9,
            },
            "doubleSided": true,
        });
    };
    let [red, green, blue] = match is_white {
        true => [1.0; 3],
        false => to_light(look.color),
    };
    let mut material = json!({
        "name": finish.name,
        "pbrMetallicRoughness": {
            "baseColorFactor": [red, green, blue, 1.0],
            "metallicFactor": short(look.metallic),
            "roughnessFactor": short(look.roughness),
        },
        "doubleSided": true,
    });
    if let Some(sheets) = sheets {
        let info = |sheet: Option<Sheet>| Some(json!({ "index": textures.get(&sheet?)? }));
        if let Some(colors) = info(Some(sheets.colors)) {
            material["pbrMetallicRoughness"]["baseColorTexture"] = colors;
        }
        if let Some(both) = info(sheets.both) {
            material["pbrMetallicRoughness"]["metallicRoughnessTexture"] = both;
        }
        if let Some(bumps) = info(sheets.bumps) {
            material["normalTexture"] = bumps;
        }
        if let Some(glow) = info(sheets.glow) {
            material["emissiveTexture"] = glow;
        }
    }
    let mut extensions = serde_json::Map::new();
    if look.glow > 0.0 {
        // The numbers for the light end at 1; an extension makes it brighter.
        let strength = look.glow.max(1.0);
        let light = sent_out(&look).map(|part| part / f64::from(strength));
        material["emissiveFactor"] = json!(light.map(|part| part.min(1.0)));
        if strength > 1.0 {
            let strength = json!({ "emissiveStrength": short(strength) });
            extensions.insert(STRENGTH.into(), strength);
        }
    }
    if look.transparency > 0.0 {
        let transmission = json!({ "transmissionFactor": short(look.transparency) });
        extensions.insert(TRANSMISSION.into(), transmission);
    }
    if !extensions.is_empty() {
        material["extensions"] = extensions.into();
    }
    material
}

/// As people write it: 0.3 and not 0.30000001192092896.
fn short(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(0.0)
}

fn container(mut json: Vec<u8>, binary: Vec<u8>) -> Result<Vec<u8>, CoreError> {
    json.resize(json.len().next_multiple_of(4), b' ');
    // Whatever is in it ends at a multiple of 4.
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

/// The bytes of all meshes and pictures, and the JSON that describes them.
#[derive(Default)]
struct BinaryData {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

/// Where the numbers of a shape are.
struct Stored {
    positions: usize,
    normals: usize,
    /// Where they are in a picture.
    places: Option<usize>,
    /// How much light they have, if there is paint.
    colors: Option<usize>,
    /// For every slot that has faces: which one it is, and its triangles.
    indices: Vec<(usize, usize)>,
}

impl BinaryData {
    fn add_shape(&mut self, vertices: &Vertices) -> Stored {
        // The standard asks for the bounds of positions, exactly as they are stored.
        let positions = self.add_vectors(&vertices.positions, Bounds::of(&vertices.positions));
        let normals = self.add_vectors(&vertices.normals, None);
        let has_places = !vertices.places.is_empty();
        let places = has_places.then(|| self.add_vectors(&vertices.places, None));
        let has_colors = !vertices.colors.is_empty();
        let colors = has_colors.then(|| {
            let light = |&color: &Color| to_light(color).map(|part| part as f32);
            let colors: Vec<_> = vertices.colors.iter().map(light).collect();
            self.add_vectors(&colors, None)
        });
        let slots = vertices.indices.iter().enumerate();
        let used = slots.filter(|(_, indices)| !indices.is_empty());
        let indices = used.map(|(slot, indices)| (slot, self.add_indices(indices)));
        Stored {
            positions,
            normals,
            places,
            colors,
            indices: indices.collect(),
        }
    }

    fn add_vectors<const W: usize>(
        &mut self,
        vectors: &[[f32; W]],
        bounds: Option<Bounds>,
    ) -> usize {
        let start = self.bytes.len();
        for value in vectors.iter().flatten() {
            self.bytes.extend_from_slice(&value.to_le_bytes());
        }
        let view = self.add_view(start, Some(VERTEX_BUFFER));
        let mut accessor = json!({
            "bufferView": view,
            "componentType": FLOAT,
            "count": vectors.len(),
            "type": format!("VEC{W}"),
        });
        if let Some(bounds) = bounds {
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
        let view = self.add_view(start, Some(INDEX_BUFFER));
        self.accessors.push(json!({
            "bufferView": view,
            "componentType": UNSIGNED_INT,
            "count": indices.len(),
            "type": "SCALAR",
        }));
        self.accessors.len() - 1
    }

    /// The view that has a whole file.
    fn add_file(&mut self, file: &[u8]) -> usize {
        let start = self.bytes.len();
        self.bytes.extend_from_slice(file);
        let view = self.add_view(start, None);
        // The numbers of a shape could follow, and they must begin at a multiple of 4.
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        view
    }

    fn add_view(&mut self, start: usize, target: Option<u32>) -> usize {
        let mut view = json!({
            "buffer": 0,
            "byteOffset": start,
            "byteLength": self.bytes.len() - start,
        });
        if let Some(target) = target {
            view["target"] = target.into();
        }
        self.views.push(view);
        self.views.len() - 1
    }
}

/// glTF stores one normal per vertex, so a point needs a vertex for every direction in which its
/// faces look, for every place that it has in a picture, and if it is painted for every material
/// around it.
#[derive(Default)]
struct Vertices {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    /// From the left and from above. Empty if the mesh has none.
    places: Vec<[f32; 2]>,
    /// Empty if nothing is painted.
    colors: Vec<Color>,
    /// The triangles of each slot.
    indices: Vec<Vec<u32>>,
}

impl Vertices {
    /// Looks like the viewer: the same normals, and cut into the same triangles. `covers` are for
    /// the slots of the mesh, and so are the colours `below` its paint, if there is any.
    fn new(mesh: &MeshData, space: &Space, covers: &[Option<Cover>], below: &[Color]) -> Self {
        /// Beyond this a vertex is stored again instead of searched for: at the tip of a cone
        /// thousands of faces may meet.
        const MAX_SEARCH: usize = 8;

        let mut vertices = Self {
            indices: vec![vec![]; mesh.slot_count()],
            ..Self::default()
        };
        // Faces that lie in one plane share vertices. The latest vertex of each point, and for
        // each vertex the one before it at the same point.
        let mut latest: Vec<Option<u32>> = vec![None; mesh.point_count()];
        let mut previous: Vec<Option<u32>> = Vec::new();
        let mut own = Vec::new();
        let curved = curved_normals(mesh);
        let mut corner = 0;
        let mut number = 0;
        for_each_face(mesh, |face, positions, normal| {
            own.clear();
            let slot = usize::from(mesh.slot(number));
            let cover = covers.get(slot).copied().flatten();
            let below = below.get(slot);
            for (&point, &position) in face.iter().zip(positions) {
                let color = below.map(|&below| color_at(mesh, point, below));
                let curved = curved.as_ref().and_then(|all| all.get(corner));
                let place = mesh.uvs().get(corner).map(|&place| match cover {
                    Some(cover) => cover.place(place),
                    None => [place[0], 1.0 - place[1]],
                });
                corner += 1;
                let shown = to_f64(*curved.unwrap_or(&normal));
                let turned = to_f32(space.direction_to_file(shown));
                let newest = latest.get(point as usize).copied().flatten();
                let before = |&vertex: &u32| previous.get(vertex as usize).copied().flatten();
                let is_same = |&vertex: &u32| {
                    let vertex = vertex as usize;
                    vertices.normals.get(vertex) == Some(&turned)
                        && vertices.places.get(vertex) == place.as_ref()
                        && vertices.colors.get(vertex) == color.as_ref()
                };
                let found = std::iter::successors(newest, before)
                    .take(MAX_SEARCH)
                    .find(is_same);
                own.push(found.unwrap_or_else(|| {
                    let vertex = vertices.positions.len() as u32;
                    let position = to_f32(space.point_to_file(to_f64(position)));
                    vertices.positions.push(position);
                    vertices.normals.push(turned);
                    vertices.places.extend(place);
                    vertices.colors.extend(color);
                    previous.push(newest);
                    if let Some(latest) = latest.get_mut(point as usize) {
                        *latest = Some(vertex);
                    }
                    vertex
                }));
            }
            let indices = vertices.indices.get_mut(slot);
            number += 1;
            let Some(indices) = indices else {
                return;
            };
            triangulate(positions, normal.map(f64::from), |triangle| {
                let vertex = |corner: u32| own.get(corner as usize).copied().unwrap_or(0);
                indices.extend(triangle.map(vertex));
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
    materials: List<Material>,
    #[serde(default)]
    textures: List<Value>,
    #[serde(default, borrow)]
    images: List<Picture<'a>>,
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

/// A file inside the file, or the name of one beside it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Picture<'a> {
    #[serde(borrow)]
    uri: Option<Cow<'a, str>>,
    buffer_view: Option<u32>,
}

/// The parts of a material that ours can have too. For the textures see [`Shown::of`].
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Material {
    name: Option<String>,
    pbr_metallic_roughness: Option<Metallic>,
    #[serde(default)]
    emissive_factor: Factor,
    #[serde(default)]
    emissive_texture: Value,
    #[serde(default)]
    normal_texture: Value,
    alpha_mode: Option<String>,
    extensions: Option<Extensions>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metallic {
    #[serde(default)]
    base_color_factor: Factor,
    #[serde(default)]
    base_color_texture: Value,
    #[serde(default)]
    metallic_factor: Factor,
    #[serde(default)]
    roughness_factor: Factor,
    #[serde(default)]
    metallic_roughness_texture: Value,
}

#[derive(Default, Deserialize)]
struct Extensions {
    #[serde(rename = "KHR_materials_transmission")]
    transmission: Option<Transmission>,
    #[serde(rename = "KHR_materials_emissive_strength")]
    strength: Option<Strength>,
    /// From before the standard had metal; there are still many such files.
    #[serde(rename = "KHR_materials_pbrSpecularGlossiness")]
    glossy: Option<Glossy>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Transmission {
    #[serde(default)]
    transmission_factor: Factor,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Strength {
    #[serde(default)]
    emissive_strength: Factor,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Glossy {
    #[serde(default)]
    diffuse_factor: Factor,
    #[serde(default)]
    diffuse_texture: Value,
    #[serde(default)]
    glossiness_factor: Factor,
    specular_glossiness_texture: Option<IgnoredAny>,
}

/// A number or up to four of them. Anything else that stands there is passed over: how a surface
/// looks is no reason to refuse a file.
#[derive(Default)]
struct Factor([Option<f64>; 4]);

impl Factor {
    /// With others for those that are missing.
    fn or<const N: usize>(&self, usual: [f64; N]) -> [f64; N] {
        std::array::from_fn(|at| self.0.get(at).copied().flatten().unwrap_or(usual[at]))
    }
}

impl<'de> Deserialize<'de> for Factor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Numbers;

        impl<'de> Visitor<'de> for Numbers {
            type Value = Factor;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("numbers")
            }

            fn visit_f64<E>(self, value: f64) -> Result<Factor, E> {
                Ok(Factor([Some(value), None, None, None]))
            }

            fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Factor, E> {
                self.visit_f64(value as f64)
            }

            fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Factor, E> {
                self.visit_f64(value as f64)
            }

            fn visit_bool<E>(self, _: bool) -> Result<Factor, E> {
                Ok(Factor::default())
            }

            fn visit_str<E>(self, _: &str) -> Result<Factor, E> {
                Ok(Factor::default())
            }

            fn visit_unit<E>(self) -> Result<Factor, E> {
                Ok(Factor::default())
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Factor, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Factor::default())
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Factor, A::Error> {
                let mut factor = Factor::default();
                for place in &mut factor.0 {
                    let Some(Factor([number, ..])) = list.next_element()? else {
                        return Ok(factor);
                    };
                    *place = number;
                }
                while list.next_element::<IgnoredAny>()?.is_some() {}
                Ok(factor)
            }
        }

        deserializer.deserialize_any(Numbers)
    }
}

/// Which picture a surface shows, and where. As with [`Factor`], whatever makes no sense counts as
/// left out.
#[derive(Clone, Copy)]
struct Shown {
    texture: u32,
    /// Each corner can have two places in the file; this one counts.
    set: u32,
    /// From that place to the one in the picture. In both a part of it is counted from the left
    /// and from above.
    placing: DAffine2,
}

impl Shown {
    /// In the same place, whichever picture that is.
    fn lies_like(&self, other: &Self) -> bool {
        (self.set, self.placing) == (other.set, other.placing)
    }

    fn of(value: &Value) -> Option<Self> {
        let number = |value: &Value| value.as_u64().and_then(|it| u32::try_from(it).ok());
        let transform = &value["extensions"][TEXTURE_TRANSFORM];
        let pair = |name: &str, usual: f64| {
            let part = |at: usize| transform[name][at].as_f64().unwrap_or(usual);
            DVec2::new(part(0), part(1))
        };
        // The standard turns the places to the left. They count from above, so for the numbers it
        // is a turn to the right.
        let turn = transform["rotation"].as_f64().unwrap_or(0.0);
        let set = number(&transform["texCoord"]).or_else(|| number(&value["texCoord"]));
        Some(Self {
            texture: number(&value["index"])?,
            set: set.unwrap_or(0),
            placing: DAffine2::from_scale_angle_translation(
                pair("scale", 1.0),
                -turn,
                pair("offset", 0.0),
            ),
        })
    }
}

impl Material {
    fn is_plain(&self) -> bool {
        self.name.as_deref() == Some(PLAIN_MATERIAL)
    }

    /// For its colours, for roughness and metal, for bumps and for its own light.
    fn textures(&self) -> [&Value; 4] {
        let glossy = self.extensions.as_ref().and_then(|it| it.glossy.as_ref());
        let metallic = self.pbr_metallic_roughness.as_ref();
        let [colors, both] = match (glossy, metallic) {
            (Some(glossy), _) => [&glossy.diffuse_texture, &Value::Null],
            (None, Some(it)) => [&it.base_color_texture, &it.metallic_roughness_texture],
            (None, None) => [&Value::Null; 2],
        };
        [colors, both, &self.normal_texture, &self.emissive_texture]
    }

    /// The first of them says where all of them lie.
    fn shown(&self) -> Option<Shown> {
        self.textures().into_iter().find_map(Shown::of)
    }

    /// How much light of each colour it sends back, and how solid it is.
    fn base(&self) -> [f64; 4] {
        let glossy = self.extensions.as_ref().and_then(|it| it.glossy.as_ref());
        let color = match (glossy, &self.pbr_metallic_roughness) {
            (Some(glossy), _) => &glossy.diffuse_factor,
            (None, Some(metallic)) => &metallic.base_color_factor,
            (None, None) => return [1.0; 4],
        };
        color.or([1.0; 4])
    }

    /// Without its pictures. Those that nobody can show are only noticed: what they belong to is
    /// wrong without them. With a `color` it has that one instead of its own.
    fn look(&self, has_both: bool, has_glow: bool, color: Option<Color>) -> MaterialLook {
        let usual = MaterialLook::default();
        let no_metal = Metallic::default();
        let metallic = self.pbr_metallic_roughness.as_ref().unwrap_or(&no_metal);
        let no_extensions = Extensions::default();
        let extensions = self.extensions.as_ref().unwrap_or(&no_extensions);
        // What the standard says for numbers that are left out would be metal wherever a picture
        // says that it is none.
        let is_missing = !has_both && !metallic.metallic_roughness_texture.is_null();
        let (mut metal, mut roughness) = match is_missing {
            true => (usual.metallic, usual.roughness),
            false => {
                let [metal] = metallic.metallic_factor.or([1.0]);
                let [roughness] = metallic.roughness_factor.or([1.0]);
                (metal as f32, roughness as f32)
            }
        };
        if let Some(glossy) = &extensions.glossy {
            metal = 0.0;
            let [gloss] = glossy.glossiness_factor.or([1.0]);
            roughness = match glossy.specular_glossiness_texture {
                Some(_) => usual.roughness,
                None => (1.0 - gloss) as f32,
            };
        }
        let [red, green, blue, alpha] = self.base();
        let color = color.unwrap_or_else(|| from_light([red, green, blue]));
        let is_blended = self.alpha_mode.as_deref() == Some("BLEND");
        let alpha = if is_blended { within(alpha, 1.0) } else { 1.0 };
        let transmission = extensions.transmission.as_ref();
        let transmission = transmission.map_or([0.0], |it| it.transmission_factor.or([0.0]));
        let solid = alpha * (1.0 - within(transmission[0], 1.0));

        let strength = extensions.strength.as_ref();
        let [strength] = strength.map_or([1.0], |it| it.emissive_strength.or([1.0]));
        // A picture says where the light is; without it everything would shine.
        let light = match !has_glow && !self.emissive_texture.is_null() {
            true => [0.0; 3],
            false => self.emissive_factor.or([0.0; 3]),
        };
        let (glow, glow_color) = glow(light.map(|part| part * strength), color);
        MaterialLook {
            color,
            metallic: metal,
            roughness,
            glow,
            glow_color,
            transparency: (1.0 - solid) as f32,
            texture: None,
        }
    }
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
    material: Option<u32>,
    mode: Option<u32>,
    #[serde(default)]
    targets: List<IgnoredAny>,
}

#[derive(Deserialize)]
struct Attributes {
    #[serde(rename = "POSITION")]
    position: Option<u32>,
    #[serde(rename = "TEXCOORD_0")]
    places: Option<u32>,
    #[serde(rename = "TEXCOORD_1")]
    more_places: Option<u32>,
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

    /// The numbers that say where a part is in the picture of its material, and what is to be done
    /// with them. Without a picture they are taken as they are.
    fn places(&self, part: &Primitive) -> Option<(u32, DAffine2)> {
        let material = part.material.and_then(|it| self.materials.get(it as usize));
        let shown = material.and_then(Material::shown);
        let Attributes {
            places,
            more_places,
            ..
        } = part.attributes;
        match shown {
            None => Some((places?, DAffine2::IDENTITY)),
            Some(Shown {
                set: 0, placing, ..
            }) => Some((places?, placing)),
            Some(Shown {
                set: 1, placing, ..
            }) => Some((more_places?, placing)),
            Some(_) => None,
        }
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

impl<const W: usize> Numbers<'_, W> {
    /// Some programs forget to say that whole numbers stand for fractions.
    fn into_fractions(self) -> Self {
        Self {
            normalized: true,
            ..self
        }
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
        let kind = match W {
            1 => "SCALAR",
            2 => "VEC2",
            3 => "VEC3",
            _ => "VEC4",
        };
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

    /// For `looks` see [`Twins`].
    fn mesh(&self, index: u32, looks: &[u32], draft: &mut Draft) -> Result<Read, ImportError> {
        let part = FilePart::Mesh;
        let damaged = ImportError::Damaged {
            part,
            index: index as usize,
        };
        let mesh = self.root.meshes.get(index as usize);
        let mut builder = MeshBuilder::default();
        let primitives = &mesh.ok_or(damaged.clone())?.primitives;
        for (primitive, &look) in primitives.iter().zip(looks) {
            let mode = primitive.mode.unwrap_or(TRIANGLES);
            // 0 to 3 are points and lines, 4 to 6 triangles.
            match (mode, primitive.attributes.position) {
                (0..=3, _) => draft.lose(Loss::LooseParts, 1),
                (4..=6, Some(position)) => {
                    builder.paint(Some(look));
                    self.add_triangles(&mut builder, draft, mode, position, primitive)?;
                }
                (4..=6, None) => {}
                _ => return Err(damaged),
            }
        }
        let colors = builder.settle_colors();
        let looks = builder.palette.iter().zip(colors);
        let looks = looks.filter_map(|(&look, color)| Some((look?, color)));
        let looks = looks.collect();
        let mesh = draft.finish_mesh(builder)?;
        Ok(Read { mesh, looks })
    }

    /// How much red, green and blue light each vertex has, from 0 to 1. `None` if it is damaged.
    fn light(&self, index: u32) -> Option<impl Fn(usize) -> Option<[f64; 3]>> {
        let three = self.numbers::<3>(index).ok().map(Numbers::into_fractions);
        // The last one says how solid it is there.
        let four = self.numbers::<4>(index).ok().map(Numbers::into_fractions);
        let light = move |vertex| match (&three, &four) {
            (Some(light), _) => light.get(vertex),
            (None, Some(light)) => light
                .get(vertex)
                .map(|[red, green, blue, _]| [red, green, blue]),
            (None, None) => None,
        };
        light(0).is_some().then_some(light)
    }

    /// The number that a material has in the draft. A wrong one is no reason to refuse a file: the
    /// shape is still there. `color` is what the vertices say instead of it, and `images` are the
    /// pictures that were wanted so far.
    fn material(
        &self,
        number: Option<u32>,
        color: Option<Color>,
        images: Option<&mut BTreeMap<u32, Option<ImageId>>>,
        draft: &mut Draft,
    ) -> Option<u32> {
        let material = number.and_then(|number| self.root.materials.get(number as usize));
        let Some(material) = material.filter(|material| !material.is_plain()) else {
            return draft.in_color(None, color?);
        };
        let mut found = [None; 4];
        if let (Some(images), Some(first)) = (images, material.shown()) {
            for (value, image) in material.textures().into_iter().zip(&mut found) {
                let shown = Shown::of(value).filter(|shown| shown.lies_like(&first));
                let source = shown.and_then(|shown| {
                    let texture = self.root.textures.get(shown.texture as usize)?;
                    u32::try_from(texture["source"].as_u64()?).ok()
                });
                *image = source.and_then(|source| {
                    let known = images.entry(source);
                    *known.or_insert_with(|| self.picture(source, draft))
                });
            }
        }
        let [colors, both, bumps, glow] = found;
        let maps = Maps {
            roughness: both,
            metallic: both,
            bumps,
            glow,
        };
        let image = match colors {
            None if maps != Maps::default() => draft.add_picture(WHITE_PICTURE),
            colors => colors,
        };
        // The places come from the file as they are, from one side of the picture to the other.
        let texture = image.map(|image| Texture {
            image,
            size: [1.0; 2],
            turn: 0.0,
            shift: [0.5; 2],
            maps,
        });
        draft.add_material(
            material.name.as_deref().unwrap_or_default(),
            MaterialLook {
                texture,
                ..material.look(both.is_some(), glow.is_some(), color)
            },
        )
    }

    /// `None` if it is damaged or in a file of its own.
    fn picture(&self, source: u32, draft: &mut Draft) -> Option<ImageId> {
        let picture = self.root.images.get(source as usize)?;
        let Some(uri) = picture.uri.as_deref() else {
            let (bytes, _) = self.view(picture.buffer_view?).ok()?;
            return draft.add_picture(bytes);
        };
        let (_, text) = uri.strip_prefix("data:")?.split_once(";base64,")?;
        draft.add_picture(&base64::decode(text.as_bytes())?)
    }

    fn add_triangles(
        &self,
        builder: &mut MeshBuilder,
        draft: &mut Draft,
        mode: u32,
        position: u32,
        primitive: &Primitive,
    ) -> Result<(), ImportError> {
        let damaged = |index: u32| ImportError::Damaged {
            part: FilePart::Accessor,
            index: index as usize,
        };
        let positions = self.numbers::<3>(position)?;
        let indices = match primitive.indices {
            Some(index) => Some((index, self.numbers::<1>(index)?)),
            None => None,
        };
        // Damaged ones are no reason to refuse a file: the shape is still there.
        let shown = self.root.places(primitive);
        let shown =
            shown.and_then(|(index, placing)| Some((self.numbers::<2>(index).ok()?, placing)));
        let light = primitive.attributes.color.map(|index| self.light(index));
        draft.lose(Loss::Materials, matches!(light, Some(None)).into());
        let light = light.flatten();
        let own = primitive.material;
        let own = own.and_then(|number| self.root.materials.get(number as usize));
        let own = own.map_or([1.0; 4], Material::base);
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
            builder.places.clear();
            builder.colors.clear();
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
                if let Some((shown, placing)) = &shown {
                    let place = shown.get(vertex);
                    let place = place.map(|place| placing.transform_point2(place.into()));
                    let place = place.map(|place| [place.x as f32, (1.0 - place.y) as f32]);
                    builder.places.push(place.unwrap_or(NO_PLACE));
                }
                if let Some(light) = &light {
                    // The material only lets a part of it through.
                    let light = light(vertex);
                    let light = light.map(|light| std::array::from_fn(|at| light[at] * own[at]));
                    builder.colors.push(light.map(from_light));
                }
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
        let mut meshes = Meshes::new(self.root, draft);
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
                    (Some(mesh), palette) => draft.add_object(name, mesh, transform, &palette)?,
                    (None, _) => draft.lose(Loss::EmptyObjects, 1),
                }
            }
        }
        let shown = meshes.images.values().flatten().count();
        draft.lose(Loss::Textures, self.root.images.total - shown);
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

/// Meshes with the same faces. A copy in other colours has to be a mesh of its own in the file,
/// but it refers to the same numbers.
#[derive(Default)]
struct Twins {
    /// For every part the first one that has the same material as it in each of the twins. They
    /// share a slot.
    looks: Vec<u32>,
    read: Option<Read>,
}

struct Read {
    mesh: MeshData,
    /// For every slot the part that shows its material, and its colour if the vertices have one.
    looks: Vec<(u32, Option<Color>)>,
}

/// What has been made of the meshes of the file so far. Nodes with the same mesh share the
/// result and become linked copies.
#[derive(Default)]
struct Meshes {
    twins: Vec<Twins>,
    /// Which of these each mesh of the file belongs to.
    numbers: Vec<usize>,
    /// The number in the draft of each material that something has, with its picture and without:
    /// a part that does not say where it is in the picture cannot show it. The colour is there if
    /// the vertices say it.
    materials: BTreeMap<(Option<u32>, bool, Option<Color>), Option<u32>>,
    /// The same for the pictures on them.
    images: BTreeMap<u32, Option<ImageId>>,
    /// By number of the twins and whether they are mirrored.
    added: BTreeMap<(usize, bool), Option<u32>>,
}

impl Meshes {
    fn new(root: &Root, draft: &mut Draft) -> Self {
        let mut alike: BTreeMap<Vec<_>, Vec<usize>> = BTreeMap::new();
        for (number, mesh) in root.meshes.iter().enumerate() {
            let faces = |part: &Primitive| {
                let places = root.places(part);
                let places = places
                    .map(|(index, placing)| (index, placing.to_cols_array().map(f64::to_bits)));
                // What the vertices look like depends on what they are made of.
                let colors = part.attributes.color.map(|index| (index, part.material));
                let shape = (part.attributes.position, part.indices, part.mode);
                (shape, places, colors)
            };
            let faces = mesh.primitives.iter().map(faces).collect();
            alike.entry(faces).or_default().push(number);
        }
        let mut all = Self {
            numbers: vec![0; root.meshes.len()],
            ..Self::default()
        };
        for (faces, meshes) in alike {
            let mut first = BTreeMap::new();
            let look = |part: usize| {
                let of = |mesh: &usize| root.meshes.get(*mesh)?.primitives.get(part)?.material;
                let materials: Vec<_> = meshes.iter().map(of).collect();
                if first.len() == MAX_MATERIALS && !first.contains_key(&materials) {
                    draft.lose(Loss::Materials, 1);
                    return 0;
                }
                *first.entry(materials).or_insert(part as u32)
            };
            let looks = (0..faces.len()).map(look).collect();
            for number in meshes {
                if let Some(twins) = all.numbers.get_mut(number) {
                    *twins = all.twins.len();
                }
            }
            all.twins.push(Twins { looks, read: None });
        }
        all
    }

    /// The number of the mesh in the draft, or `None` when there is nothing to see, and the
    /// materials of its slots.
    fn get(
        &mut self,
        file: &File,
        draft: &mut Draft,
        number: u32,
        rest: Rest,
    ) -> Result<(Option<u32>, Vec<Option<u32>>), ImportError> {
        let damaged = ImportError::Damaged {
            part: FilePart::Mesh,
            index: number as usize,
        };
        let own = file.root.meshes.get(number as usize);
        let own = own.ok_or(damaged.clone())?;
        let twins_number = self.numbers.get(number as usize).copied();
        let twins_number = twins_number.ok_or(damaged.clone())?;
        let twins = self.twins.get_mut(twins_number).ok_or(damaged)?;
        let read = match &mut twins.read {
            Some(read) => read,
            empty => empty.insert(file.mesh(number, &twins.looks, draft)?),
        };
        let mut palette = Vec::with_capacity(read.looks.len());
        for &(part, color) in &read.looks {
            let part = own.primitives.get(part as usize);
            palette.push(part.and_then(|part| {
                let has_places = file.root.places(part).is_some();
                let key = (part.material, has_places, color);
                let images = has_places.then_some(&mut self.images);
                let material = || file.material(part.material, color, images, draft);
                *self.materials.entry(key).or_insert_with(material)
            }));
        }

        let key = (twins_number, rest == Rest::Mirrored);
        let can_share = !matches!(rest, Rest::Everything(_));
        if let Some(&known) = self.added.get(&key).filter(|_| can_share) {
            return Ok((known, palette));
        }
        // Cloning copies pointers, not geometry.
        let mut mesh = read.mesh.clone();
        if let Some(linear) = rest.matrix() {
            draft.take_triangles(mesh.triangle_count())?;
            mesh = bake(&mesh, linear)?;
        }
        let added = draft.add_mesh(mesh);
        if can_share {
            self.added.insert(key, added);
        }
        Ok((added, palette))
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
    use super::super::pictures::{pixels, see_through};
    use super::super::tests::{
        export_options, flag, import_options, looks, open, painted_cubes, seen, short_names,
        spheres_with_paint,
    };
    use super::super::{for_each_triangle, import};
    use super::*;
    use crate::command::Command;
    use crate::document::{Document, ObjectId, ObjectInfo};
    use crate::examples::PIXEL;
    use crate::material::{Color, LookChange, Paint};
    use crate::mesh::Look;
    use crate::render::face_normal;
    use crate::shapes::Shape;
    use crate::texture::{MapKind, TextureAdjustment, TextureChange};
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
        assert_eq!(marked.edge_looks().count(), 2);
        for mesh in [flag(), cone, smooth, marked] {
            let shown = crate::render::RenderBuffers::from_mesh(&mesh);
            let space = Space::new(Unit::Metre, UpAxis::Z);
            let written = Vertices::new(&mesh, &space, &[], &[]);
            let corners = |indices: &[u32], positions: &[f32], normals: &[f32]| -> Vec<Vec<f32>> {
                let vertex = |&index: &u32| {
                    let range = index as usize * 3..index as usize * 3 + 3;
                    [&positions[range.clone()], &normals[range]].concat()
                };
                indices.iter().map(vertex).collect()
            };
            assert_eq!(
                corners(
                    &written.indices.concat(),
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
            Vertices::new(mesh, &space, &[], &[]).positions.len()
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
            Vertices::new(&shape.mesh().unwrap(), &space, &[], &[])
                .positions
                .len()
        };
        assert_eq!(count(grid), 11 * 11);
        assert_eq!(count(Shape::Cube { size: 1.0 }), 24);
    }

    #[test]
    fn places_in_a_picture_go_through_the_file() {
        // The nose has a part of the picture of its own.
        let flag = flag();
        let place = |point: u32, face: usize| {
            let [x, y, z] = flag.points()[point as usize];
            [x / 8.0 + y / 4.0 + face as f32, z / 8.0]
        };
        let faces = flag.faces().enumerate();
        let uvs = faces.flat_map(|(number, face)| face.iter().map(move |&at| place(at, number)));
        let mesh = flag.clone().with_uvs(uvs.collect()).unwrap();
        let mut document = Document::default();
        document.add_mesh_object("a", mesh.clone(), Transform::at([0.0; 3]));
        let bytes = document.export(&export_options("gltf")).unwrap();
        let (json, _) = json_and_binary(&bytes);
        let attributes = &json["meshes"][0]["primitives"][0]["attributes"];
        let number = attributes["TEXCOORD_0"].as_u64().unwrap() as usize;
        assert_eq!(json["accessors"][number]["type"], "VEC2");
        assert!(json["accessors"][number].get("min").is_none());

        let (document, _) = open(&bytes, "gltf");
        let id = document.object_ids().next().unwrap();
        let back = document.mesh_of(id).unwrap();
        assert_eq!(back.face_count(), 4);
        for (number, face) in back.faces().enumerate() {
            let is_nose = face.iter().any(|&at| back.points()[at as usize][1] != 0.0);
            for (&at, [u, v]) in face.iter().zip(back.uvs_of(number)) {
                let [x, y, z] = back.points()[at as usize];
                let expected = [x / 8.0 + y / 4.0 + f32::from(is_nose), z / 8.0];
                let gap = (u - expected[0]).abs() + (v - expected[1]).abs();
                assert!(gap < 1e-6, "{u} {v} is not {expected:?}");
            }
        }
    }

    #[test]
    fn painted_things_have_white_materials_and_come_back_with_their_own() {
        let document = spheres_with_paint();
        let bytes = document.export(&export_options("gltf")).unwrap();
        let (json, _) = json_and_binary(&bytes);
        let materials = json["materials"].as_array().unwrap();
        let names: Vec<_> = materials.iter().map(|it| it["name"].as_str()).collect();
        // The red one is there once with its colour and once without.
        let red = Some("Kırmızı");
        assert_eq!(names, [red, Some(PLAIN_MATERIAL), red]);
        let color = |at: usize| &materials[at]["pbrMetallicRoughness"]["baseColorFactor"];
        let white = json!([1.0, 1.0, 1.0, 1.0]);
        assert_ne!(color(0), &white);
        assert_eq!((color(1), color(2)), (&white, &white));
        assert_eq!(
            materials[0]["emissiveFactor"],
            materials[2]["emissiveFactor"]
        );
        for (mesh, material) in [2, 1, 0].into_iter().enumerate() {
            let part = &json["meshes"][mesh]["primitives"][0];
            assert_eq!(part["material"], material);
            assert_eq!(part["attributes"]["COLOR_0"].is_null(), mesh == 2);
        }

        let (back, warnings) = open(&bytes, "gltf");
        assert_eq!(warnings, []);
        // What most points look like is the material again, and the rest is paint.
        assert_eq!(looks(&back), looks(&document));
        assert_eq!(seen(&back), seen(&document));
        assert_eq!(back.materials().count(), 1);
        let coats = |document: &Document, at: usize| {
            let id = document.object_ids().nth(at).unwrap();
            let coats = document.mesh_of(id).unwrap().coats();
            coats.iter().filter(|&&coat| coat != [0; 4]).count()
        };
        for at in 0..3 {
            assert_eq!(coats(&back, at), coats(&document, at));
        }
    }

    #[test]
    fn colours_of_vertices_are_light_in_any_kind_of_number() {
        // Red, red and half as much light, with a fourth number for how solid it is.
        let read = |kind: &str, component: u32, data: &[u8], factor: Value| {
            let bytes = changed(|json| {
                let uri = format!("data:;base64,{}", base64::encode(data));
                let length = data.len();
                json["buffers"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({ "uri": uri, "byteLength": length }));
                json["bufferViews"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({ "buffer": 1, "byteLength": length }));
                json["accessors"].as_array_mut().unwrap().push(json!({
                    "bufferView": 2, "componentType": component, "count": 3, "type": kind,
                }));
                json["materials"] = json!([{ "pbrMetallicRoughness": {
                    "baseColorFactor": factor, "metallicFactor": 0.0,
                } }]);
                json["meshes"][0]["primitives"][0]["material"] = 0.into();
                json["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"] = 2.into();
            });
            let (document, warnings) = open(&bytes, "gltf");
            assert_eq!(warnings, []);
            let id = document.object_ids().next().unwrap();
            let material = document.palette_of(id).unwrap().material(0).unwrap();
            let color = document.material(material).unwrap().look.color.0;
            let coats = document.mesh_of(id).unwrap().coats();
            let painted: Vec<_> = coats.iter().copied().filter(|it| it[3] > 0).collect();
            (color, painted)
        };
        let red = [255, 0, 0];
        let half = vec![[188, 0, 0, 255]];
        let bytes = [255, 0, 0, 9, 255, 0, 0, 9, 128, 0, 0, 9];
        assert_eq!(read("VEC4", 5121, &bytes, json!([1, 1, 1, 1])), (red, half));
        let floats = [1.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.5, 0.0, 0.0];
        let floats = floats.map(f32::to_le_bytes);
        let half = vec![[188, 0, 0, 255]];
        let white = json!([1, 1, 1, 1]);
        assert_eq!(
            read("VEC3", 5126, floats.as_flattened(), white),
            (red, half)
        );
        // The material lets only half of it through.
        let (color, painted) = read("VEC3", 5126, floats.as_flattened(), json!([0.5, 1, 1, 1]));
        assert_eq!((color, painted), ([188, 0, 0], vec![[137, 0, 0, 255]]));
    }

    #[test]
    fn places_count_from_above_and_wrong_ones_are_left_out() {
        let uvs = |accessor: Value| {
            let bytes = changed(|json| {
                json["accessors"].as_array_mut().unwrap().push(accessor);
                json["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"] = 2.into();
            });
            let (document, _) = open(&bytes, "gltf");
            let id = document.object_ids().next().unwrap();
            document.mesh_of(id).unwrap().uvs().to_vec()
        };
        let of = |kind: &str, count: u32| json!({ "bufferView": 0, "componentType": 5126, "count": count, "type": kind });
        assert_eq!(uvs(of("VEC2", 3)), [[0.0, 1.0], [0.0, 0.0], [0.0, 1.0]]);
        assert!(uvs(of("VEC3", 3)).is_empty());
        assert!(uvs(of("VEC2", 30)).is_empty());
    }

    /// The place of the middle of a triangle and of one of its corners, in tenths of a millimetre.
    type Corner = [[i64; 3]; 2];

    /// For every corner of every triangle the file of the picture there and which part of it.
    fn shown(document: &Document) -> BTreeMap<Corner, (Vec<u8>, [f32; 2])> {
        let mut all = BTreeMap::new();
        for id in document.object_ids() {
            let place = super::super::placing(&document.object(id).unwrap().transform);
            let mesh = document.mesh_of(id).unwrap();
            let palette = document.palette_of(id).unwrap();
            for_each_triangle(mesh, |face, triangle| {
                let material = palette.material(mesh.slot(face));
                let look = material.map(|id| document.material(id).unwrap().look);
                let Some(texture) = look.and_then(|look| look.texture) else {
                    return;
                };
                let file = document.image(texture.image).unwrap().bytes();
                let corners = triangle.map(|point| place(mesh.points()[point as usize]));
                let middle = corners.iter().sum::<DVec3>() / 3.0;
                for (point, corner) in triangle.into_iter().zip(corners) {
                    let points = mesh.faces().nth(face).unwrap();
                    let at = points.iter().position(|&it| it == point).unwrap();
                    let part = texture.place_in_picture(mesh.uvs_of(face)[at]);
                    let key = [middle, corner].map(|it| (it * 1e4).round().to_array());
                    let key = key.map(|it| it.map(|value| value as i64));
                    all.insert(key, (file.to_vec(), part));
                }
            });
        }
        all
    }

    fn assert_shown(actual: &Document, expected: &Document, file: &[u8]) {
        let (actual, expected) = (shown(actual), shown(expected));
        assert!(!expected.is_empty());
        assert!(actual.keys().eq(expected.keys()));
        for ((found, part), (_, wanted)) in actual.values().zip(expected.values()) {
            assert!(found == file);
            let gap = (part[0] - wanted[0]).abs() + (part[1] - wanted[1]).abs();
            assert!(gap < 1e-4, "{part:?} is not {wanted:?}");
        }
    }

    fn run(document: &mut Document, command: Command) {
        command.apply(document).unwrap();
    }

    fn adjusted(objects: Vec<ObjectId>, change: TextureAdjustment) -> Command {
        Command::PaintObjects {
            objects,
            paint: Paint::Change(LookChange {
                texture: Some(TextureChange::Adjust(change)),
                ..LookChange::default()
            }),
        }
    }

    #[test]
    fn a_picture_goes_through_the_file() {
        // All over the second cube, and smaller on the first one but for a side without a material.
        let mut document = painted_cubes();
        let ids: Vec<_> = document.object_ids().collect();
        let textured = |id| Command::TextureObjects {
            objects: vec![id],
            data: PIXEL.into(),
            map: None,
        };
        run(&mut document, textured(ids[1]));
        let blue = document.palette_of(ids[1]).unwrap().material(0).unwrap();
        let look = document.material(blue).unwrap().look;
        let texture = Texture {
            size: [0.5, 0.2],
            turn: 0.3,
            shift: [0.1, -0.7],
            ..look.texture.unwrap()
        };
        let red = document.palette_of(ids[0]).unwrap().material(0).unwrap();
        let look = MaterialLook {
            texture: Some(texture),
            ..document.material(red).unwrap().look
        };
        run(
            &mut document,
            Command::SetMaterial {
                material: red,
                look,
            },
        );
        let bytes = document.export(&export_options("gltf")).unwrap();
        let (json, binary) = json_and_binary(&bytes);
        assert_eq!(json["images"].as_array().unwrap().len(), 1);
        assert_eq!(json["images"][0]["mimeType"], "image/png");
        let view = json["images"][0]["bufferView"].as_u64().unwrap() as usize;
        let view = &json["bufferViews"][view];
        let start = view["byteOffset"].as_u64().unwrap() as usize;
        assert_eq!(view["byteLength"], PIXEL.len());
        assert!(view.get("target").is_none());
        assert_eq!(&binary[start..start + PIXEL.len()], PIXEL);
        for view in json["bufferViews"].as_array().unwrap() {
            assert_eq!(view["byteOffset"].as_u64().unwrap() % 4, 0);
        }

        let (back, warnings) = open(&bytes, "gltf");
        assert_eq!(warnings, []);
        assert_eq!(back.images().count(), 1);
        assert_shown(&back, &document, PIXEL);
        // Once more: now the places are those of the file.
        let again = back.export(&export_options("gltf")).unwrap();
        assert_shown(&open(&again, "gltf").0, &document, PIXEL);
    }

    #[test]
    fn copies_share_their_places_if_the_picture_lies_on_them_alike() {
        let mut document = Document::with_starting_cube().unwrap();
        let first = document.object_ids().next().unwrap();
        run(
            &mut document,
            Command::TextureObjects {
                objects: vec![first],
                data: PIXEL.into(),
                map: None,
            },
        );
        for number in [1.0, 2.0] {
            run(
                &mut document,
                Command::DuplicateObjects {
                    objects: vec![first],
                    offset: [0.0, 5.0 * number, 0.0],
                    linked: true,
                },
            );
        }
        let last = document.object_ids().last().unwrap();
        let half = TextureAdjustment {
            width: Some(0.5),
            ..TextureAdjustment::default()
        };
        run(&mut document, adjusted(vec![last], half));
        let bytes = document.export(&export_options("gltf")).unwrap();
        let (json, _) = json_and_binary(&bytes);
        let count = |name: &str| json[name].as_array().unwrap().len();
        // Positions, normals, places and triangles, for two shapes.
        assert_eq!((count("meshes"), count("accessors")), (2, 8));
        assert_eq!((count("images"), count("textures")), (1, 1));
        let (back, warnings) = open(&bytes, "gltf");
        assert_eq!(warnings, []);
        let meshes = back.object_ids().map(|id| back.object(id).unwrap().mesh);
        assert_eq!(meshes.collect::<BTreeSet<_>>().len(), 2);
        assert_shown(&back, &document, PIXEL);
    }

    #[test]
    fn a_logo_without_a_background_gets_a_white_one() {
        // Programs that read the file would show black there.
        let logo = see_through(1, &[[200, 0, 0, 255], [0; 4]]);
        let mut document = Document::with_starting_cube().unwrap();
        let first = document.object_ids().next().unwrap();
        run(
            &mut document,
            Command::TextureObjects {
                objects: vec![first],
                data: logo[..].into(),
                map: None,
            },
        );
        let bytes = document.export(&export_options("gltf")).unwrap();
        let (back, _) = open(&bytes, "gltf");
        let (_, image) = document.images().next().unwrap();
        let solid = Outgoing::of(image, Ground::White).bytes;
        assert_ne!(*solid, *logo);
        assert_shown(&back, &document, &solid);
    }

    #[test]
    fn holes_in_the_further_pictures_change_nothing() {
        let holes = [[200, 90, 30, 255], [200, 90, 30, 0]];
        let covered = |alpha: u8, maps: &[Option<MapKind>]| {
            let picture = see_through(1, &holes.map(|[r, g, b, a]| [r, g, b, a.max(alpha)]));
            let mut document = Document::with_starting_cube().unwrap();
            let cube = document.object_ids().next().unwrap();
            for &map in maps {
                let command = Command::TextureObjects {
                    objects: vec![cube],
                    data: picture[..].into(),
                    map,
                };
                run(&mut document, command);
            }
            let bytes = document.export(&export_options("gltf")).unwrap();
            let (json, _) = json_and_binary(&bytes);
            let count = json["images"].as_array().unwrap().len();
            let (back, _) = open(&bytes, "gltf");
            let look = back.materials().next().unwrap().1.look;
            let Texture { image, maps, .. } = look.texture.unwrap();
            let shown = [Some(image), maps.bumps, maps.roughness, maps.glow];
            let shown = shown.map(|id| pixels(back.image(id?).unwrap().bytes()).1.into());
            (count, shown)
        };
        let all = [
            None,
            Some(MapKind::Bumps),
            Some(MapKind::Roughness),
            Some(MapKind::Glow),
        ];
        let (count, shown) = covered(0, &all);
        let after = |second: [u8; 3]| Some([[200, 90, 30], second].concat());
        let numbers = after([200, 90, 30]);
        let expected = [after([255; 3]), numbers.clone(), numbers, after([0; 3])];
        assert_eq!((count, shown), (3, expected));
        // Without holes it is one picture, which stands there once.
        assert_eq!(covered(255, &all).0, 1);
    }

    #[test]
    fn further_pictures_go_through_the_file() {
        let mut document = Document::with_starting_cube().unwrap();
        let cube = document.object_ids().next().unwrap();
        let picture = |color: [u8; 3]| {
            let [red, green, blue] = color;
            see_through(1, &[[red, green, blue, 255]])
        };
        let colors = picture([200, 0, 0]);
        let [bumps, glow] = [picture([128, 128, 255]), picture([0, 90, 0])];
        let pictures = [
            (&colors, None),
            (&picture([30; 3]), Some(MapKind::Roughness)),
            (&picture([60; 3]), Some(MapKind::Metallic)),
            (&bumps, Some(MapKind::Bumps)),
            (&glow, Some(MapKind::Glow)),
        ];
        for (data, map) in pictures {
            run(
                &mut document,
                Command::TextureObjects {
                    objects: vec![cube],
                    data: data[..].into(),
                    map,
                },
            );
        }
        let bytes = document.export(&export_options("gltf")).unwrap();
        let (json, _) = json_and_binary(&bytes);
        // How rough it is and where it is metal are one of them.
        assert_eq!(json["images"].as_array().unwrap().len(), 4);
        let material = json["materials"].as_array().unwrap().iter();
        let mut material = material.filter(|it| it.get("normalTexture").is_some());
        let material = material.next().unwrap();
        assert_eq!(material["emissiveFactor"], json!([1.0, 1.0, 1.0]));

        let (back, warnings) = open(&bytes, "gltf");
        assert_eq!(warnings, []);
        assert_shown(&back, &document, &colors);
        let (_, found) = back.materials().next().unwrap();
        let look = found.look;
        assert_eq!((look.roughness, look.metallic, look.glow), (1.0, 1.0, 1.0));
        let maps = look.texture.unwrap().maps;
        let file = |id: Option<ImageId>| back.image(id.unwrap()).unwrap().bytes().to_vec();
        assert_eq!((file(maps.bumps), file(maps.glow)), (bumps, glow));
        assert_eq!(maps.roughness, maps.metallic);
        assert_eq!(pixels(&file(maps.roughness)).1, [255, 30, 60]);
        // Once more nothing has to be put together.
        let again = back.export(&export_options("gltf")).unwrap();
        let (again, _) = open(&again, "gltf");
        let shown = |document: &Document| -> BTreeSet<Vec<u8>> {
            let images = document.images().map(|(_, image)| image.bytes().to_vec());
            images.collect()
        };
        assert_eq!(shown(&again), shown(&back));
    }

    #[test]
    fn bumps_alone_are_understood() {
        let inside = |bytes: &[u8]| json!({ "uri": format!("data:image/png;base64,{}", base64::encode(bytes)) });
        let read = |place: Value| {
            let bytes = changed(|json| {
                json["accessors"].as_array_mut().unwrap().push(
                    json!({ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC2" }),
                );
                json["images"] = json!([inside(PIXEL), inside(WHITE_PICTURE)]);
                json["textures"] = json!([{ "source": 0 }, { "source": 1 }]);
                json["materials"] = json!([{
                    "pbrMetallicRoughness": {
                        "metallicFactor": 0.25,
                        "metallicRoughnessTexture": place,
                    },
                    "normalTexture": { "index": 0 },
                }]);
                let part = &mut json["meshes"][0]["primitives"][0];
                part["attributes"]["TEXCOORD_0"] = 2.into();
                part["material"] = 0.into();
            });
            let (document, warnings) = open(&bytes, "gltf");
            let (_, material) = document.materials().next().unwrap();
            let look = material.look;
            let maps = look.texture.unwrap().maps;
            assert!(maps.glow.is_none());
            let found = (look.metallic, maps.bumps.is_some(), maps.metallic.is_some());
            (found, short_names(&warnings))
        };
        assert_eq!(read(json!({ "index": 1 })), ((0.25, true, true), vec![]));
        // Pictures that lie elsewhere than the first one cannot be shown.
        let elsewhere = json!({ "index": 0, "extensions": {
            "KHR_texture_transform": { "scale": [2.0, 2.0] },
        } });
        let left_out = vec![("textures", 1)];
        assert_eq!(read(elsewhere), ((0.25, false, true), left_out));
    }

    #[test]
    fn pictures_of_other_programs_are_understood() {
        let inside = |bytes: &[u8]| json!({ "uri": format!("data:image/png;base64,{}", base64::encode(bytes)) });
        // Which part each corner shows, if there is a picture, and what got lost.
        let read = |material: Value, image: Value, set: &str| {
            let bytes = changed(|json| {
                json["accessors"].as_array_mut().unwrap().push(
                    json!({ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC2" }),
                );
                json["images"] = json!([image]);
                json["textures"] = json!([{ "source": 0 }]);
                json["materials"] = json!([material]);
                let part = &mut json["meshes"][0]["primitives"][0];
                part["attributes"][set] = 2.into();
                part["material"] = 0.into();
            });
            let (document, warnings) = open(&bytes, "gltf");
            let id = document.object_ids().next().unwrap();
            let material = document.palette_of(id).unwrap().material(0).unwrap();
            let texture = document.material(material).unwrap().look.texture;
            let mesh = document.mesh_of(id).unwrap();
            let parts = texture.map(|texture| {
                let part = |&place: &[f32; 2]| texture.place_in_picture(place);
                mesh.uvs().iter().map(part).collect::<Vec<_>>()
            });
            (parts, short_names(&warnings))
        };
        let of =
            |texture: Value| json!({ "pbrMetallicRoughness": { "baseColorTexture": texture } });
        let plain = || of(json!({ "index": 0 }));
        let lost = (None, vec![("textures", 1)]);

        // From above in the file: these are (0, 0), (0, 1) and (0, 0).
        let expected = vec![[0.0, 1.0], [0.0, 0.0], [0.0, 1.0]];
        let found = read(plain(), inside(PIXEL), "TEXCOORD_0");
        assert_eq!(found, (Some(expected.clone()), vec![]));
        let second = of(json!({ "index": 0, "texCoord": 1 }));
        let found = read(second.clone(), inside(PIXEL), "TEXCOORD_1");
        assert_eq!(found, (Some(expected.clone()), vec![]));
        let old = json!({ "extensions": { "KHR_materials_pbrSpecularGlossiness": {
            "diffuseTexture": { "index": 0 },
        } } });
        let found = read(old, inside(PIXEL), "TEXCOORD_0");
        assert_eq!(found, (Some(expected), vec![]));

        // The part itself does not say where it is.
        assert_eq!(read(second, inside(PIXEL), "TEXCOORD_0"), lost);
        assert_eq!(read(plain(), inside(PIXEL), "TEXCOORD_1"), lost);
        assert_eq!(
            read(of(json!({ "index": 7 })), inside(PIXEL), "TEXCOORD_0"),
            lost
        );
        assert_eq!(read(of(json!([1])), inside(PIXEL), "TEXCOORD_0"), lost);
        assert_eq!(read(plain(), inside(b"RIFF WEBP"), "TEXCOORD_0"), lost);
        assert_eq!(read(plain(), json!({ "uri": "a.png" }), "TEXCOORD_0"), lost);
        assert_eq!(
            read(plain(), json!({ "bufferView": 9 }), "TEXCOORD_0"),
            lost
        );
        assert_eq!(read(plain(), json!({}), "TEXCOORD_0"), lost);

        // Twice as often, a quarter of a turn to the left, then a little to the right: the corner
        // that was at (0, 1) from above goes to (3, 0), and all of them by a tenth.
        let moved = of(json!({ "index": 0, "extensions": { TEXTURE_TRANSFORM: {
            "offset": [0.1, 0.0], "rotation": std::f64::consts::FRAC_PI_2, "scale": [2.0, 3.0],
        } } }));
        let (parts, _) = read(moved, inside(PIXEL), "TEXCOORD_0");
        for ([u, v], [x, y]) in parts
            .unwrap()
            .into_iter()
            .zip([[0.1, 1.0], [3.1, 1.0], [0.1, 1.0]])
        {
            assert!(
                (u - x).abs() + (v - y).abs() < 1e-5,
                "{u} {v} is not {x} {y}"
            );
        }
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
            // The colours of the points, and it has none.
            json["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"] = 1.into();
            json["meshes"].as_array_mut().unwrap().push(json!({ "primitives": [
                { "attributes": { "POSITION": 0, "COLOR_0": 0 }, "mode": 0, "targets": [{}, {}] },
            ]}));
        });
        let expected = [
            ("looseParts", 1),
            ("emptyObjects", 1),
            ("materials", 1),
            ("textures", 1),
            ("skins", 1),
            ("animations", 2),
            ("shapeKeys", 2),
            ("unknownExtensions", 1),
        ];
        assert_eq!(losses(&bytes), expected);
    }

    /// The look of the only object, whose material is this one.
    fn look(material: Value) -> Option<(Option<String>, MaterialLook)> {
        let bytes = changed(|json| {
            json["materials"] = json!([material]);
            json["meshes"][0]["primitives"][0]["material"] = 0.into();
        });
        let (document, _) = open(&bytes, "gltf");
        let id = document.object_ids().next().unwrap();
        let material = document.palette_of(id).unwrap().material(0)?;
        let material = document.material(material).unwrap();
        Some((material.name.custom.clone(), material.look))
    }

    #[test]
    fn materials_are_understood_as_the_standard_means_them() {
        let usual = MaterialLook::default();
        let white = MaterialLook {
            color: Color([255; 3]),
            metallic: 1.0,
            roughness: 1.0,
            ..usual
        };
        let of = |material: Value| look(material).unwrap();
        assert_eq!(look(json!({ "name": PLAIN_MATERIAL })), None);
        assert_eq!(of(json!({})), (None, white));
        // Nothing in it is a reason to refuse the file.
        let odd = json!({
            "name": "Tuhaf",
            "pbrMetallicRoughness": {
                "baseColorFactor": [1, [2], "a", null, {}, 7],
                "metallicFactor": { "a": [1] },
                "roughnessFactor": true,
            },
            "emissiveFactor": [],
            "extensions": null,
        });
        assert_eq!(of(odd), (Some("Tuhaf".into()), white));

        let glass = of(json!({
            "pbrMetallicRoughness": {
                "baseColorFactor": [0.5, 0.0, 0.0, 0.5], "metallicFactor": 0, "roughnessFactor": 0.1,
            },
            "alphaMode": "BLEND",
            "emissiveFactor": [0.0, 1.0, 0.0],
            "extensions": {
                "KHR_materials_transmission": { "transmissionFactor": 0.5 },
                "KHR_materials_emissive_strength": { "emissiveStrength": 5.0 },
            },
        }));
        let expected = MaterialLook {
            color: Color([188, 0, 0]),
            metallic: 0.0,
            roughness: 0.1,
            glow: 5.0,
            glow_color: Some(Color([0, 255, 0])),
            transparency: 0.75,
            texture: None,
        };
        assert_eq!(glass.1, expected);
        // Only what is blended is seen through.
        let solid = json!({ "pbrMetallicRoughness": { "baseColorFactor": [1.0, 1.0, 1.0, 0.0] } });
        assert_eq!(of(solid).1, white);

        // Where a picture says it, neither metal nor light may cover everything.
        let pictures = json!({
            "pbrMetallicRoughness": { "metallicRoughnessTexture": { "index": 0 } },
            "emissiveFactor": [1.0, 1.0, 1.0],
            "emissiveTexture": { "index": 0 },
        });
        let expected = MaterialLook {
            color: Color([255; 3]),
            ..usual
        };
        assert_eq!(of(pictures).1, expected);
        let old = json!({ "extensions": { "KHR_materials_pbrSpecularGlossiness": {
            "diffuseFactor": [0.0, 0.0, 1.0, 1.0], "glossinessFactor": 0.75,
        } } });
        let expected = MaterialLook {
            color: Color([0, 0, 255]),
            metallic: 0.0,
            roughness: 0.25,
            ..usual
        };
        assert_eq!(of(old).1, expected);
    }

    #[test]
    fn copies_in_other_colours_stay_linked() {
        let mut document = painted_cubes();
        let first = document.object_ids().next().unwrap();
        Command::DuplicateObjects {
            objects: vec![first],
            offset: [0.0, 5.0, 0.0],
            linked: true,
        }
        .apply(&mut document)
        .unwrap();
        let copy = document.object_ids().last().unwrap();
        let blue = MaterialLook {
            color: Color([0, 0, 255]),
            ..MaterialLook::default()
        };
        // All over, so that the parts of this copy are alike and those of the other are not.
        Command::PaintObjects {
            objects: vec![copy],
            paint: Paint::Look(blue),
        }
        .apply(&mut document)
        .unwrap();
        let bytes = document.export(&export_options("gltf")).unwrap();
        let (json, _) = json_and_binary(&bytes);
        assert_eq!(json["meshes"].as_array().unwrap().len(), 3);
        // Positions, normals and two slots for each of the two shapes.
        assert_eq!(json["accessors"].as_array().unwrap().len(), 8);

        let (back, warnings) = open(&bytes, "gltf");
        assert_eq!(warnings, []);
        let ids: Vec<_> = back.object_ids().collect();
        let mesh = |id| back.object(id).unwrap().mesh;
        assert_eq!(mesh(ids[0]), mesh(ids[2]));
        assert_ne!(mesh(ids[0]), mesh(ids[1]));
        assert_eq!(looks(&back), looks(&document));
    }

    #[test]
    fn a_file_with_countless_parts_ends_with_as_many_materials_as_allowed() {
        let count = MAX_MATERIALS + 20;
        let bytes = changed(|json| {
            let part = |number| json!({ "attributes": { "POSITION": 0 }, "indices": 1, "material": number });
            let color = |number: usize| {
                let factor = [number as f64 / count as f64, 0.0, 0.0, 1.0];
                json!({ "name": format!("{number}"), "pbrMetallicRoughness": { "baseColorFactor": factor } })
            };
            json["meshes"][0]["primitives"] = (0..count).map(part).collect();
            json["materials"] = (0..count).map(color).collect();
        });
        let (document, warnings) = open(&bytes, "gltf");
        assert!(
            short_names(&warnings).contains(&("materials", 20)),
            "{warnings:?}"
        );
        assert_eq!(document.materials().count(), MAX_MATERIALS);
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
