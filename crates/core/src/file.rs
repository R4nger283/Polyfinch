//! The `.polyfinch` file.
//!
//! Only bytes go in and out, the disk belongs to the shell. A file may come from anywhere, so
//! reading trusts nothing: whatever is wrong with it ends in a [`FileError`].

pub(crate) mod parcel;
pub(crate) mod parts;
pub(crate) mod zip;

pub use parcel::Parcel;
pub use parts::Source;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

use self::parts::{
    Block, StoredData, StoredEdit, StoredGroup, StoredMaterial, StoredObject, pack, pack_image,
    unpack,
};
use self::zip::{ZipReader, ZipWriter};
use crate::document::{Blocks, Document, ImageId, MeshId, Object, ObjectId};
use crate::error::CoreError;
use crate::evaluate::Patience;
use crate::image::ImageFormat;
use crate::mesh::{MeshData, MeshError};

/// Goes up with every change that an older program would not understand, additions included,
/// because unknown content is refused. The old form then stays readable: see [`read`].
pub const FORMAT_VERSION: u64 = 6;

/// All parts together, unpacked: about 30 million triangles. It stops a small file that unpacks
/// to endless data before the memory of the window, 4 GB at most, is full.
pub(crate) const MAX_UNPACKED: usize = 512 * 1024 * 1024;

/// For `document.json`, about 100 000 objects. Its numbers and names need several times more
/// memory once they are read.
const MAX_JSON: usize = 32 * 1024 * 1024;

const FORMAT: &str = "polyfinch";
const MANIFEST: &str = "manifest.json";
const DOCUMENT: &str = "document.json";
const THUMBNAIL: &str = "thumb.png";
const IMAGES: &str = "images/";
const PNG_START: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Why a file cannot be written or read. The texts are for logs.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum FileError {
    #[error("not a Polyfinch file")]
    NotPolyfinch,
    #[error("format version {version} is newer than {supported}")]
    TooNew { version: u64, supported: u64 },
    #[error("too large for one file")]
    TooLarge,
    #[error("this program does not know data of the kind {0:?}")]
    UnknownContent(String),
    #[error("{0} is missing")]
    MissingPart(String),
    #[error("{part} cannot be read: {reason}")]
    Unreadable { part: String, reason: String },
    #[error("the id {id} is used twice")]
    DuplicateId { id: u64 },
    #[error("the id {id} leads nowhere or was never given out")]
    WrongId { id: u64 },
    #[error("object {id} has an impossible name or place")]
    ImpossibleObject { id: u64 },
    #[error("material {id} has an impossible name or look")]
    ImpossibleMaterial { id: u64 },
    #[error("a group is inside itself, or an object follows itself")]
    GoesInCircles,
    #[error("mesh {id}: {error}")]
    Mesh { id: u64, error: MeshError },
}

impl FileError {
    pub(crate) fn unreadable(part: &str, reason: &str) -> Self {
        Self::Unreadable {
            part: part.to_owned(),
            reason: reason.to_owned(),
        }
    }

    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::NotPolyfinch => "file.notPolyfinch",
            Self::TooNew { .. } => "file.tooNew",
            Self::TooLarge => "file.tooLarge",
            Self::UnknownContent(_) => "file.unknownContent",
            Self::MissingPart(_) => "file.missingPart",
            Self::Unreadable { .. } => "file.unreadable",
            Self::DuplicateId { .. } => "file.duplicateId",
            Self::WrongId { .. } => "file.wrongId",
            Self::ImpossibleObject { .. } => "file.impossibleObject",
            Self::ImpossibleMaterial { .. } => "file.impossibleMaterial",
            Self::GoesInCircles => "file.goesInCircles",
            Self::Mesh { error, .. } => error.code(),
        }
    }
}

/// How the parts of a file are stored. Both are complete files with the same content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packing {
    /// Compressed, for the disk. Takes most of the time that saving takes.
    Tight,
    /// As they are: several times larger, but made and read in a moment.
    Loose,
}

impl Packing {
    /// Pictures are compressed already.
    fn compresses(self, name: &str) -> bool {
        self == Self::Tight && name != THUMBNAIL && !name.starts_with(IMAGES)
    }
}

/// The same file with its parts packed the other way. Does not look into them, so this is all
/// that has to be done away from the window.
pub fn repack(file: &[u8], packing: Packing) -> Result<Vec<u8>, CoreError> {
    let mut archive = Archive {
        zip: ZipReader::new(file)?,
        left: MAX_UNPACKED,
    };
    if !archive.zip.contains(MANIFEST) {
        return Err(FileError::NotPolyfinch.into());
    }
    let mut copy = ZipWriter::default();
    for name in archive.zip.names().collect::<Vec<_>>() {
        let name = name?;
        let part = archive.part(name, MAX_UNPACKED)?;
        copy.add(name, &part, packing.compresses(name))?;
    }
    Ok(copy.finish()?)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredDocument {
    last_id: u64,
    selection: Vec<ObjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edit: Option<StoredEdit>,
    objects: Vec<StoredObject>,
    groups: Vec<StoredGroup>,
    /// Since version 3.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    materials: Vec<StoredMaterial>,
    data: Vec<StoredData>,
}

impl Document {
    /// The document as a `.polyfinch` file. The same document always gives the same bytes.
    ///
    /// `thumbnail` is a PNG. Anything else is left out: a picture must never be the reason why
    /// somebody cannot save.
    pub fn to_file(&self, thumbnail: Option<&[u8]>) -> Result<Vec<u8>, CoreError> {
        self.packed(thumbnail, Packing::Tight)
    }

    pub(crate) fn packed(
        &self,
        thumbnail: Option<&[u8]>,
        packing: Packing,
    ) -> Result<Vec<u8>, CoreError> {
        let bytes = write(self, thumbnail, packing)?;
        // A file that nobody can open again is the worst that can happen here.
        debug_assert_eq!(read(&bytes), Ok(self.without_results()));
        Ok(bytes)
    }

    /// Opens what [`to_file`] made; the result equals the document that was saved.
    ///
    /// [`to_file`]: Document::to_file
    pub fn from_file(bytes: &[u8]) -> Result<Self, CoreError> {
        Self::from_file_with(bytes, Patience::default())
    }

    /// What effects make of it may have to wait.
    pub(crate) fn from_file_with(bytes: &[u8], patience: Patience) -> Result<Self, CoreError> {
        let mut document = read(bytes)?;
        document.results.patience = patience;
        document.refresh_results();
        Ok(document)
    }
}

/// The preview picture of a file, a PNG, without opening the document. `None` when there is none.
pub fn thumbnail(file: &[u8]) -> Result<Option<Vec<u8>>, CoreError> {
    let archive = ZipReader::new(file)?;
    if !archive.contains(THUMBNAIL) {
        return Ok(None);
    }
    let png = archive.read(THUMBNAIL, MAX_UNPACKED)?;
    Ok(png.starts_with(PNG_START).then(|| png.into_owned()))
}

/// The lowest version that can hold the document, so that an older program still opens what it
/// can understand. 2 brought effects, holes and texts, 3 materials, 4 pictures on surfaces, 5
/// paint, 6 seams and places in a picture that do not show how they have come about.
pub(crate) fn version_for(document: &Document) -> u64 {
    let has_seams = |mesh: &MeshData| mesh.seams().next().is_some();
    let is_new = |mesh: &MeshData| has_seams(mesh) || mesh.laid_unseen().is_some();
    if document.meshes().any(|(_, mesh)| is_new(mesh)) {
        return 6;
    }
    if document.meshes().any(|(_, mesh)| !mesh.coats().is_empty()) {
        return 5;
    }
    let mut materials = document.materials();
    if document.meshes().any(|(_, mesh)| !mesh.uvs().is_empty())
        || materials.any(|(_, material)| material.look.texture.is_some())
    {
        return 4;
    }
    let has_slots = |mesh: &MeshData| mesh.slot_count() > 1;
    let mut meshes = document.meshes();
    if document.materials().next().is_some() || meshes.any(|(_, mesh)| has_slots(mesh)) {
        return 3;
    }
    let is_new = |object: &Object| object.hole || !object.modifiers.is_empty();
    let has_new = document.objects().any(|(_, object)| is_new(object));
    match has_new || document.meshes().any(|(_, mesh)| mesh.text().is_some()) {
        true => 2,
        false => 1,
    }
}

fn write(
    document: &Document,
    thumbnail: Option<&[u8]>,
    packing: Packing,
) -> Result<Vec<u8>, FileError> {
    let mut archive = ZipWriter::default();
    let mut add = |name: &str, bytes: &[u8]| archive.add(name, bytes, packing.compresses(name));
    let mut left = MAX_UNPACKED;
    // Later versions must keep the first two, or this program could not say that a file is too
    // new for it. The last one is only for people who look for a mistake.
    let manifest = json!({
        "format": FORMAT,
        "formatVersion": version_for(document),
        "appVersion": env!("CARGO_PKG_VERSION"),
    });
    add(MANIFEST, manifest.to_string().as_bytes())?;

    let mut data = Vec::new();
    // Copies share their geometry in memory until one of them changes, and so they do here.
    let mut written: BTreeMap<*const MeshData, StoredData> = BTreeMap::new();
    for (id, mesh) in document.meshes() {
        let stored = match written.get(&Arc::as_ptr(mesh)) {
            Some(same) => StoredData {
                id: id.0,
                ..same.clone()
            },
            None => {
                let (kind, content, bytes) = pack(mesh);
                let buffer = format!("buffers/{}.bin", id.0);
                left = left.checked_sub(bytes.len()).ok_or(FileError::TooLarge)?;
                add(&buffer, &bytes)?;
                let stored = StoredData {
                    id: id.0,
                    kind: kind.to_owned(),
                    content,
                    buffer,
                };
                written.insert(Arc::as_ptr(mesh), stored.clone());
                stored
            }
        };
        data.push(stored);
    }
    for (id, image) in document.images() {
        let (kind, content, bytes) = pack_image(image);
        let ending = match image.format() {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
        };
        let buffer = format!("{IMAGES}{}.{ending}", id.0);
        left = left.checked_sub(bytes.len()).ok_or(FileError::TooLarge)?;
        add(&buffer, bytes)?;
        data.push(StoredData {
            id: id.0,
            kind: kind.to_owned(),
            content,
            buffer,
        });
    }
    let document = StoredDocument {
        last_id: document.last_id(),
        selection: document.selection().iter().copied().collect(),
        edit: document.edit().map(StoredEdit::new),
        objects: document
            .objects()
            .map(|(id, object)| StoredObject::new(id, object))
            .collect(),
        groups: document
            .groups()
            .map(|(id, group)| StoredGroup::new(id, group))
            .collect(),
        materials: document
            .materials()
            .map(|(id, material)| StoredMaterial::new(id, material))
            .collect(),
        data,
    };
    let document = serde_json::to_vec(&document)
        .map_err(|error| FileError::unreadable(DOCUMENT, &error.to_string()))?;
    if document.len() > left.min(MAX_JSON) {
        return Err(FileError::TooLarge);
    }
    add(DOCUMENT, &document)?;

    if let Some(png) = thumbnail.filter(|png| png.starts_with(PNG_START)) {
        add(THUMBNAIL, png)?;
    }
    archive.finish()
}

fn read(bytes: &[u8]) -> Result<Document, FileError> {
    let mut archive = Archive {
        zip: ZipReader::new(bytes)?,
        left: MAX_UNPACKED,
    };
    if !archive.zip.contains(MANIFEST) {
        return Err(FileError::NotPolyfinch);
    }
    let manifest: Value = archive.json(MANIFEST)?;
    if manifest.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(FileError::NotPolyfinch);
    }
    match manifest.get("formatVersion").and_then(Value::as_u64) {
        // Each version only adds to the one before. If a later one changes something, an arm of its
        // own reads the old form and turns it into the new one.
        Some(1..=FORMAT_VERSION) => read_document(&mut archive),
        Some(version) if version > FORMAT_VERSION => Err(FileError::TooNew {
            version,
            supported: FORMAT_VERSION,
        }),
        _ => Err(FileError::unreadable(MANIFEST, "no usable formatVersion")),
    }
}

fn read_document(archive: &mut Archive) -> Result<Document, FileError> {
    let stored: StoredDocument = archive.json(DOCUMENT)?;
    let mut blocks = Blocks::default();
    let mut known: BTreeMap<String, (StoredData, Block)> = BTreeMap::new();
    for data in stored.data {
        let same = known
            .get(&data.buffer)
            .filter(|(other, _)| (&other.kind, &other.content) == (&data.kind, &data.content));
        let block = match same {
            Some((_, block)) => block.clone(),
            None => {
                let bytes = archive.part(&data.buffer, MAX_UNPACKED)?;
                unpack(&data, &bytes)?
            }
        };
        match block.clone() {
            Block::Mesh(mesh) => blocks.meshes.push((MeshId(data.id), mesh)),
            Block::Image(image) => blocks.images.push((ImageId(data.id), image)),
        }
        known.insert(data.buffer.clone(), (data, block));
    }
    let objects = stored.objects.into_iter();
    blocks.objects = objects.map(StoredObject::into_object).collect();
    let groups = stored.groups.into_iter();
    blocks.groups = groups.map(StoredGroup::into_group).collect();
    let materials = stored.materials.into_iter();
    blocks.materials = materials.map(StoredMaterial::into_material).collect();
    let edit = stored.edit.map(StoredEdit::into_edit);
    Document::assemble(blocks, stored.selection, edit, stored.last_id)
}

struct Archive<'a> {
    zip: ZipReader<'a>,
    /// How many bytes may still be unpacked.
    left: usize,
}

impl<'a> Archive<'a> {
    fn part(&mut self, name: &str, limit: usize) -> Result<Cow<'a, [u8]>, FileError> {
        let bytes = self.zip.read(name, self.left.min(limit))?;
        self.left -= bytes.len();
        Ok(bytes)
    }

    fn json<T: DeserializeOwned>(&mut self, name: &str) -> Result<T, FileError> {
        serde_json::from_slice(&self.part(name, MAX_JSON)?)
            .map_err(|error| FileError::unreadable(name, &error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::frames::Around;
    use crate::session::Session;
    use crate::shapes::Shape;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really a picture";

    fn run(session: &mut Session, command: Command) -> Vec<ObjectId> {
        session.execute(command).unwrap();
        session.document().selection().iter().copied().collect()
    }

    /// Every shape, turned, stretched, named, hidden, and copies of both kinds.
    fn scene() -> Document {
        let mut session = Session::default();
        let shapes = [
            r#"{"kind":"cube","size":0.1}"#,
            r#"{"kind":"plane","size":3,"segments":4}"#,
            r#"{"kind":"sphere","radius":0.7,"segments":8,"rings":5}"#,
            r#"{"kind":"icosphere","radius":0.3,"subdivisions":2}"#,
            r#"{"kind":"cylinder","radius":0.5,"height":2,"segments":9}"#,
            r#"{"kind":"cone","radius":0.5,"height":1.1,"segments":7}"#,
            r#"{"kind":"torus","radius":1,"tubeRadius":0.2,"segments":6,"tubeSegments":5}"#,
            r#"{"kind":"star","radius":0.5,"innerRadius":0.2,"height":0.2,"points":5}"#,
            r#"{"kind":"gear","toothSize":0.06,"teeth":8,"height":0.2,"holeRadius":0.1}"#,
            r#"{"kind":"screw","radius":0.2,"length":0.3,"pitch":0.1}"#,
            r#"{"kind":"nut","screwRadius":0.2,"height":0.3,"pitch":0.1,"gap":0.006}"#,
        ];
        let mut all = Vec::new();
        for (index, shape) in shapes.iter().enumerate() {
            let shape: Shape = serde_json::from_str(shape).unwrap();
            let position = [index as f32 / 3.0, -0.0, 1e-3];
            let objects = run(&mut session, Command::add(shape, position));
            let (axis, factor) = ([0.3, index as f32, 1.0], [0.7, 1.0, 1.3]);
            let (angle, pivot) = (index as f32 * 0.7, [0.1, 0.2, 0.3]);
            let turn = Command::RotateObjects {
                objects: objects.clone(),
                axis,
                angle,
                pivot,
                around: Around::Pivot,
                axes: None,
                axes_of: None,
            };
            run(&mut session, turn);
            let resize = Command::ResizeObjects {
                objects: objects.clone(),
                factor,
                pivot,
                around: Around::Pivot,
                axes: None,
                axes_of: None,
            };
            run(&mut session, resize);
            all.extend(objects);
        }
        for linked in [false, true] {
            let (objects, offset) = (all[..3].to_vec(), [0.0, 4.0, 0.0]);
            run(
                &mut session,
                Command::DuplicateObjects {
                    objects,
                    offset,
                    linked,
                },
            );
        }
        let text = "Masa ayağı \u{1F600} \"1\"".to_owned();
        run(
            &mut session,
            Command::RenameObject {
                object: all[0],
                text: text.clone(),
            },
        );
        run(
            &mut session,
            Command::RenameObject {
                object: all[1],
                text,
            },
        );
        run(
            &mut session,
            Command::SetVisible {
                objects: vec![all[2]],
                visible: false,
            },
        );
        run(
            &mut session,
            Command::DeleteObjects {
                objects: vec![all[3]],
            },
        );
        run(
            &mut session,
            Command::SetSelection {
                objects: all[4..6].to_vec(),
            },
        );
        session.document().clone()
    }

    #[test]
    fn a_scene_comes_back_exactly() {
        let document = scene();
        let bytes = document.to_file(None).unwrap();
        let back = Document::from_file(&bytes).unwrap();
        assert_eq!(back, document);
        // Comparing numbers takes -0 for 0; the bytes tell them apart.
        assert_eq!(back.to_file(None).unwrap(), bytes);
        assert_eq!(back.last_id(), document.last_id());
        assert!(!back.selection().is_empty());

        // Copies share their geometry as before: linked ones by id, the others in memory only.
        let blocks = |document: &Document| {
            let blocks: std::collections::BTreeSet<_> = document
                .meshes()
                .map(|(_, mesh)| Arc::as_ptr(mesh))
                .collect();
            (document.meshes().count(), blocks.len())
        };
        assert_eq!(blocks(&document), (13, 10));
        assert_eq!(blocks(&back), (13, 10));
    }

    #[test]
    fn packing_changes_the_size_and_nothing_else() {
        let document = scene();
        let packed = |packing| document.packed(Some(PNG), packing).unwrap();
        let (tight, loose) = (packed(Packing::Tight), packed(Packing::Loose));
        assert!(tight.len() < loose.len());
        assert_eq!(repack(&loose, Packing::Tight), Ok(tight.clone()));
        assert_eq!(repack(&tight, Packing::Loose), Ok(loose.clone()));
        assert_eq!(Document::from_file(&loose), Ok(document));
        assert_eq!(thumbnail(&loose).unwrap().as_deref(), Some(PNG));

        assert_eq!(
            repack(b"nothing", Packing::Loose),
            Err(FileError::NotPolyfinch.into())
        );
        let mut other = ZipWriter::default();
        other.add("word/document.xml", b"<w/>", true).unwrap();
        let other = other.finish().unwrap();
        assert_eq!(
            repack(&other, Packing::Loose),
            Err(FileError::NotPolyfinch.into())
        );
        let half = &tight[..tight.len() / 2];
        assert!(repack(half, Packing::Loose).is_err());
    }

    #[test]
    fn an_empty_scene_and_an_empty_mesh_are_files_too() {
        let mut document = Document::default();
        assert_eq!(
            Document::from_file(&document.to_file(None).unwrap()),
            Ok(document.clone())
        );
        let nothing = MeshData::new(vec![], vec![0], vec![]).unwrap();
        document.add_mesh_object("shape.cube", nothing, Default::default());
        assert_eq!(
            Document::from_file(&document.to_file(None).unwrap()),
            Ok(document)
        );
    }

    #[test]
    fn the_preview_picture_can_be_read_alone_and_never_prevents_saving() {
        let document = scene();
        let with = document.to_file(Some(PNG)).unwrap();
        assert_eq!(thumbnail(&with).unwrap().as_deref(), Some(PNG));
        assert_eq!(Document::from_file(&with).unwrap(), document);
        for none in [None, Some(&b"GIF89a"[..]), Some(&[])] {
            let without = document.to_file(none).unwrap();
            assert_eq!(thumbnail(&without), Ok(None));
        }
        assert!(thumbnail(b"nothing").is_err());
    }

    #[test]
    fn long_names_from_other_programs_are_cut_so_that_the_file_opens_again() {
        let mut document = Document::with_starting_cube().unwrap();
        let id = document.object_ids().next().unwrap();
        let mut object = crate::document::Object::clone(document.object(id).unwrap());
        object.name.custom = Some("ş".repeat(300));
        for number in [1, 2] {
            let id = document.add_object(object.clone());
            let name = &document.object(id).unwrap().name;
            assert_eq!(name.custom.as_ref().unwrap().chars().count(), 100);
            assert_eq!(name.number, number);
        }
        assert!(document.to_file(None).is_ok());
    }

    /// Packs parts as they are, however wrong they may be.
    fn archive(parts: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::default();
        for (name, data) in parts {
            writer.add(name, data, true).unwrap();
        }
        writer.finish().unwrap()
    }

    const MANIFEST_1: &[u8] = br#"{"format":"polyfinch","formatVersion":1}"#;

    /// One triangle.
    fn numbers() -> Vec<u8> {
        let points = [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = [0_u32, 3, 0, 1, 2];
        let points = points.iter().flat_map(|value| value.to_le_bytes());
        points
            .chain(indices.iter().flat_map(|value| value.to_le_bytes()))
            .collect()
    }

    fn triangle() -> Value {
        json!({
            "lastId": 5,
            "selection": [2],
            "objects": [{
                "id": 2,
                "name": { "key": "shape.cube", "custom": null, "number": 1 },
                "transform": { "position": [0, 0, 0], "rotation": [0, 0, 0, 1], "scale": [1, 1, 1] },
                "visible": true,
                "data": 1,
                "group": null,
                "follows": null,
            }],
            "groups": [],
            "data": [{
                "id": 1,
                "kind": "mesh",
                "content": { "points": 3, "faces": 1, "corners": 3 },
                "buffer": "buffers/1.bin",
            }],
        })
    }

    fn group(id: u64, number: u32, parent: Option<u64>) -> Value {
        let name = json!({ "key": "object.group", "custom": null, "number": number });
        json!({ "id": id, "name": name, "parent": parent })
    }

    /// A list with one of them.
    fn material(id: u64, color: &str, roughness: f32) -> Value {
        let name = json!({ "key": "material.color", "custom": null, "number": 1 });
        let look = json!({ "color": color, "roughness": roughness });
        json!([{ "id": id, "name": name, "look": look }])
    }

    fn opened(document: &Value, numbers: &[u8]) -> Result<Document, FileError> {
        let document = document.to_string();
        read(&archive(&[
            (MANIFEST, MANIFEST_1),
            (DOCUMENT, document.as_bytes()),
            ("buffers/1.bin", numbers),
        ]))
    }

    /// The triangle with the value at one place, e.g. `/objects/0/id`, replaced or added.
    fn with(place: &str, value: Value) -> Value {
        let mut document = triangle();
        if let Some(old) = document.pointer_mut(place) {
            *old = value;
        } else {
            let (parent, key) = place.rsplit_once('/').unwrap();
            match document.pointer_mut(parent).unwrap() {
                Value::Array(items) => items.push(value),
                parent => parent[key] = value,
            }
        }
        document
    }

    #[test]
    fn a_file_by_another_program_may_be_less_tidy() {
        let document = opened(&triangle(), &numbers()).unwrap();
        assert_eq!(document.object_infos().unwrap()[0].triangle_count, 1);

        // A rotation that is not of unit length, a tenth of a turn too long.
        let turned = with("/objects/0/transform/rotation", json!([0, 0, 3, 4]));
        let document = opened(&turned, &numbers()).unwrap();
        let rotation = document.object(ObjectId(2)).unwrap().transform.rotation;
        assert_eq!(rotation, [0.0, 0.0, 0.6, 0.8]);

        // Tied to itself, as version 0.1.0 could do it.
        let tied = opened(&with("/objects/0/follows", json!(2)), &numbers()).unwrap();
        assert_eq!(tied.object(ObjectId(2)).unwrap().follows, None);

        // Geometry that nothing shows is dropped.
        let unused = json!({
            "id": 3, "kind": "mesh", "buffer": "buffers/1.bin",
            "content": { "points": 3, "faces": 1, "corners": 3 },
        });
        let document = opened(&with("/groups/0", group(3, 1, None)), &numbers()).unwrap();
        assert_eq!(document.groups().count(), 0, "nothing is in the group");

        let document = opened(&with("/data/1", unused), &numbers()).unwrap();
        assert_eq!(document.meshes().count(), 1);

        // Unknown parts, a long comment behind the archive.
        let text = triangle().to_string();
        let mut bytes = archive(&[
            ("desktop.ini", b"x"),
            ("buffers/1.bin", &numbers()),
            (DOCUMENT, text.as_bytes()),
            (
                MANIFEST,
                br#"{"formatVersion":1,"format":"polyfinch","later":{}}"#,
            ),
        ]);
        let length = bytes.len();
        bytes[length - 2..].copy_from_slice(&60_000_u16.to_le_bytes());
        bytes.extend([b'P'; 60_000]);
        assert!(read(&bytes).is_ok());
    }

    #[test]
    fn everything_wrong_in_the_description_is_refused() {
        let far = json!({ "position": [2e6, 0, 0], "rotation": [0, 0, 0, 1], "scale": [1, 1, 1] });
        let flat = json!({ "position": [0, 0, 0], "rotation": [0, 0, 0, 1], "scale": [1, 0, 1] });
        let still = json!({ "position": [0, 0, 0], "rotation": [0, 0, 0, 0], "scale": [1, 1, 1] });
        let object = &triangle()["objects"][0];
        let mut twin = object.clone();
        twin["id"] = json!(3);
        let long = "ş".repeat(101);
        for (place, value, code) in [
            ("/objects/1", object.clone(), "file.duplicateId"),
            ("/objects/0/id", json!(1), "file.duplicateId"),
            ("/objects/0/id", json!(0), "file.wrongId"),
            ("/objects/0/id", json!(6), "file.wrongId"),
            ("/objects/0/data", json!(4), "file.wrongId"),
            ("/objects/0/data", json!(2), "file.wrongId"),
            ("/data/1", triangle()["data"][0].clone(), "file.duplicateId"),
            ("/selection", json!([2, 3]), "file.wrongId"),
            ("/lastId", json!(1), "file.wrongId"),
            ("/lastId", json!(u64::MAX), "file.wrongId"),
            ("/objects/1", twin, "file.impossibleObject"),
            ("/objects/0/name/number", json!(0), "file.impossibleObject"),
            (
                "/objects/0/name/custom",
                json!(long),
                "file.impossibleObject",
            ),
            ("/objects/0/name/key", json!(long), "file.impossibleObject"),
            ("/objects/0/transform", far, "file.impossibleObject"),
            ("/objects/0/transform", flat, "file.impossibleObject"),
            ("/objects/0/transform", still, "file.impossibleObject"),
            (
                "/objects/0/transform/position",
                json!([null, 0, 0]),
                "file.unreadable",
            ),
            (
                "/objects/0/transform/position",
                json!([0, 0]),
                "file.unreadable",
            ),
            ("/objects/0/visible", json!("yes"), "file.unreadable"),
            ("/objects/0/parent", json!(7), "file.unreadable"),
            ("/objects/0/group", json!(3), "file.wrongId"),
            ("/objects/0/group", json!(2), "file.wrongId"),
            ("/objects/0/follows", json!(3), "file.wrongId"),
            ("/groups/0", group(2, 1, None), "file.duplicateId"),
            ("/groups/0", group(6, 1, None), "file.wrongId"),
            ("/groups/0", group(3, 0, None), "file.impossibleObject"),
            ("/groups/0", group(3, 1, Some(4)), "file.wrongId"),
            ("/groups/0", group(3, 1, Some(3)), "file.goesInCircles"),
            ("/objects", json!({}), "file.unreadable"),
            ("/lights", json!([]), "file.unreadable"),
            ("/materials", json!({}), "file.unreadable"),
            ("/materials", material(6, "#ff0000", 0.5), "file.wrongId"),
            (
                "/materials",
                material(2, "#ff0000", 0.5),
                "file.duplicateId",
            ),
            ("/materials", material(3, "red", 0.5), "file.unreadable"),
            (
                "/materials",
                material(3, "#ff0000", 1.5),
                "file.impossibleMaterial",
            ),
            ("/objects/0/materials", json!([3]), "file.wrongId"),
            ("/objects/0/materials", json!(3), "file.unreadable"),
            ("/data/0/kind", json!("sketch"), "file.unknownContent"),
            ("/data/0/buffer", json!("buffers/9.bin"), "file.missingPart"),
            ("/data/0/buffer", json!(MANIFEST), "file.unreadable"),
            ("/data/0/content", json!([]), "file.unreadable"),
            ("/data/0/content/uv", json!(1), "file.unreadable"),
            ("/data/0/content/points", json!(-1), "file.unreadable"),
            ("/data/0/content/points", json!(2), "file.unreadable"),
            ("/data/0/content/points", json!(u64::MAX), "file.unreadable"),
            (
                "/data/0/content/points",
                json!(u64::MAX / 3),
                "file.unreadable",
            ),
            ("/data/0/content/faces", json!(u64::MAX), "file.unreadable"),
            (
                "/data/0/content/faces",
                json!(4_000_000_000_u32),
                "file.unreadable",
            ),
            (
                "/data/0/content/corners",
                json!(4_000_000_000_u32),
                "file.unreadable",
            ),
            // One face more and one corner less add up, but do not mean a mesh.
            (
                "/data/0/content",
                json!({ "points": 3, "faces": 2, "corners": 2 }),
                "mesh.faceStartsMismatch",
            ),
        ] {
            let error = opened(&with(place, value.clone()), &numbers()).unwrap_err();
            assert_eq!(error.code(), code, "{place} = {value}: {error}");
        }
    }

    #[test]
    fn everything_wrong_in_the_numbers_is_refused() {
        for (at, value, code) in [
            (4, f32::NAN.to_le_bytes(), "mesh.pointNotFinite"),
            (20, f32::INFINITY.to_le_bytes(), "mesh.pointNotFinite"),
            (36, 1_u32.to_le_bytes(), "mesh.faceStartsMismatch"),
            (40, u32::MAX.to_le_bytes(), "mesh.faceStartsMismatch"),
            (44, 3_u32.to_le_bytes(), "mesh.pointOutOfRange"),
            (44, u32::MAX.to_le_bytes(), "mesh.pointOutOfRange"),
            (44, 1_u32.to_le_bytes(), "mesh.repeatedPoint"),
        ] {
            let mut numbers = numbers();
            numbers[at..at + 4].copy_from_slice(&value);
            let error = opened(&triangle(), &numbers).unwrap_err();
            assert_eq!(error.code(), code, "{at}: {error}");
            // The text of `mesh.*` speaks about an action, which would be wrong here.
            let report = CoreError::from(error).report();
            assert_eq!(report.message_key, "error.file.damaged");
        }
        let numbers = numbers();
        for wrong in [
            &[][..],
            &numbers[1..],
            &numbers[4..],
            &[&numbers[..], &[0; 4]].concat(),
        ] {
            let error = opened(&triangle(), wrong).unwrap_err();
            assert_eq!(error.code(), "file.unreadable", "{} bytes", wrong.len());
        }
    }

    /// So that one without them goes on opening in the program that was there first.
    #[test]
    fn a_file_says_a_higher_version_only_if_it_needs_it() {
        let version = |document: &Document| {
            let file = document.to_file(None).unwrap();
            let archive = ZipReader::new(&file).unwrap();
            let manifest = archive.read(MANIFEST, MAX_JSON).unwrap();
            let manifest: Value = serde_json::from_slice(&manifest).unwrap();
            manifest["formatVersion"].as_u64()
        };
        let mut session = Session::new(scene());
        assert_eq!(version(session.document()), Some(1));
        let id = session.document().object_ids().next().unwrap();
        let json = format!(
            r#"{{"name":"modifier.add","params":{{"objects":[{}],"modifier":{{"kind":"mirror"}}}}}}"#,
            id.0
        );
        run(&mut session, serde_json::from_str(&json).unwrap());
        assert_eq!(version(session.document()), Some(2));
        let import = r#"{"name":"object.import","params":{
            "meshes":[{"points":[[0,0,0],[1,0,0],[0,1,0]],"faces":[[0,1,2]],
                "uvs":[[0,0],[1,0],[0,1]]}],
            "objects":[{"name":"","mesh":0,"transform":{
                "position":[0,0,0],"rotation":[0,0,0,1],"scale":[1,1,1]}}]}}"#;
        run(&mut session, serde_json::from_str(import).unwrap());
        assert_eq!(version(session.document()), Some(4));
    }

    #[test]
    fn only_polyfinch_files_of_a_known_version_open() {
        let refused = |manifest: &str| {
            let document = triangle().to_string();
            let parts = [
                (MANIFEST, manifest.as_bytes()),
                (DOCUMENT, document.as_bytes()),
                ("buffers/1.bin", &numbers()),
            ];
            read(&archive(&parts)).unwrap_err()
        };
        let newer = refused(r#"{"format":"polyfinch","formatVersion":7,"new":[]}"#);
        assert_eq!(
            newer,
            FileError::TooNew {
                version: 7,
                supported: 6
            }
        );
        for version in ["0", "-1", "1.5", "\"1\"", "null", "1e99"] {
            let error = refused(&format!(
                r#"{{"format":"polyfinch","formatVersion":{version}}}"#
            ));
            assert_eq!(error.code(), "file.unreadable", "{version}");
        }
        assert_eq!(
            refused(r#"{"format":"polyfinch"}"#).code(),
            "file.unreadable"
        );
        assert_eq!(refused("{").code(), "file.unreadable");
        for foreign in [
            "{}",
            "[]",
            r#"{"manifest_version":3}"#,
            r#"{"format":"other","formatVersion":1}"#,
        ] {
            assert_eq!(refused(foreign), FileError::NotPolyfinch, "{foreign}");
        }

        assert_eq!(read(b""), Err(FileError::NotPolyfinch));
        assert_eq!(read(b"solid cube"), Err(FileError::NotPolyfinch));
        assert_eq!(read(&[0; 5000]), Err(FileError::NotPolyfinch));
        assert_eq!(
            read(&archive(&[("word/document.xml", b"<w/>")])),
            Err(FileError::NotPolyfinch)
        );
        let alone = read(&archive(&[(MANIFEST, MANIFEST_1)]));
        assert_eq!(alone, Err(FileError::MissingPart(DOCUMENT.into())));
    }

    #[test]
    fn a_file_that_was_cut_off_or_changed_never_ends_in_a_panic() {
        let mut document = Document::with_starting_cube().unwrap();
        document.add_mesh_object(
            "shape.plane",
            Shape::Plane {
                size: 1.0,
                segments: 2,
            }
            .mesh()
            .unwrap(),
            Default::default(),
        );
        let bytes = document.to_file(Some(PNG)).unwrap();
        for length in 0..bytes.len() {
            let error = read(&bytes[..length]).unwrap_err();
            let expected = if length < 2 {
                "file.notPolyfinch"
            } else {
                "file.unreadable"
            };
            assert_eq!(error.code(), expected, "{length} bytes");
        }
        let mut refused = 0;
        for at in 0..bytes.len() {
            for change in [0x01, 0x80, 0xff] {
                let mut bytes = bytes.clone();
                bytes[at] ^= change;
                // Some bytes do not matter, such as the date. The others must not be believed.
                match read(&bytes) {
                    Ok(back) => assert_eq!(back, document, "byte {at}"),
                    Err(_) => refused += 1,
                }
                let _ = thumbnail(&bytes);
            }
        }
        assert!(refused > bytes.len(), "{refused} of {}", 3 * bytes.len());
    }

    /// Damage that the checksums do not show, because somebody packed it again.
    #[test]
    fn whatever_opens_can_be_used() {
        let try_out = |document: Result<Document, FileError>| {
            let Ok(document) = document else { return 0 };
            for info in document.object_infos().unwrap() {
                document.render_buffers(info.mesh_id).unwrap();
            }
            let mut session = Session::new(document.clone());
            let (shape, position) = (Shape::Cube { size: 1.0 }, [0.0; 3]);
            run(&mut session, Command::add(shape, position));
            assert_eq!(
                Document::from_file(&document.to_file(None).unwrap()),
                Ok(document)
            );
            1
        };
        let (text, numbers) = (triangle().to_string(), numbers());
        let mut opened = 0;
        for at in 0..text.len() {
            for byte in *b"019-.e\"[]{},x" {
                let mut text = text.clone().into_bytes();
                text[at] = byte;
                opened += try_out(read(&archive(&[
                    (MANIFEST, MANIFEST_1),
                    (DOCUMENT, &text),
                    ("buffers/1.bin", &numbers),
                ])));
            }
        }
        for at in 0..numbers.len() {
            for change in [0x01, 0x40, 0x80, 0xff] {
                let mut numbers = numbers.clone();
                numbers[at] ^= change;
                opened += try_out(self::opened(&triangle(), &numbers));
            }
        }
        assert!(opened > 200, "only {opened} files opened");
    }

    #[test]
    fn sizes_in_the_file_are_not_believed() {
        let zeros = vec![0; 1_000_000];
        let bytes = archive(&[(MANIFEST, MANIFEST_1), (DOCUMENT, &zeros)]);
        assert!(bytes.len() < 10_000);
        let reader = ZipReader::new(&bytes).unwrap();
        assert_eq!(reader.read(DOCUMENT, 999_999), Err(FileError::TooLarge));
        assert_eq!(reader.read(DOCUMENT, 1_000_000).unwrap(), zeros);

        // The size stands in the table of contents, 24 bytes after its signature.
        let signature = |window: &[u8]| window == b"PK\x01\x02";
        let second = bytes.windows(4).rposition(signature).unwrap();
        for (size, code) in [
            (10_u32, "file.unreadable"),
            (999_999, "file.unreadable"),
            (1_000_001, "file.unreadable"),
            (30_000_000, "file.unreadable"),
            (u32::MAX, "file.tooLarge"),
        ] {
            let mut bytes = bytes.clone();
            bytes[second + 24..second + 28].copy_from_slice(&size.to_le_bytes());
            assert_eq!(read(&bytes).unwrap_err().code(), code, "{size}");
        }

        // Every part counts, however often the same one is asked for.
        let mut archive = Archive {
            zip: ZipReader::new(&bytes).unwrap(),
            left: 2_500_000,
        };
        assert!(archive.part(DOCUMENT, MAX_UNPACKED).is_ok());
        assert!(archive.part(DOCUMENT, MAX_UNPACKED).is_ok());
        assert_eq!(
            archive.part(DOCUMENT, MAX_UNPACKED),
            Err(FileError::TooLarge)
        );
    }

    #[test]
    fn odd_archives_are_refused() {
        let twice = archive(&[(MANIFEST, MANIFEST_1), (MANIFEST, MANIFEST_1)]);
        assert_eq!(read(&twice).unwrap_err().code(), "file.unreadable");
        for text in [
            "[".repeat(100_000),
            "[".repeat(100) + &"]".repeat(100),
            "\0".into(),
        ] {
            let bytes = archive(&[(MANIFEST, MANIFEST_1), (DOCUMENT, text.as_bytes())]);
            assert_eq!(read(&bytes).unwrap_err().code(), "file.unreadable");
        }
        // Encrypted, and an unknown way of compressing.
        let good = archive(&[(MANIFEST, MANIFEST_1)]);
        let entry = good
            .windows(4)
            .position(|window| window == b"PK\x01\x02")
            .unwrap();
        for (field, value) in [(8, 1), (10, 14)] {
            let mut bytes = good.clone();
            bytes[entry + field] = value;
            assert_eq!(read(&bytes).unwrap_err().code(), "file.unreadable");
        }
    }

    /// Run with `cargo test --release -p polyfinch-core -- --ignored --nocapture measure`.
    #[test]
    #[ignore = "only measures"]
    fn measure_a_million_triangles() {
        let mut document = Document::default();
        document.replace_with_test_grid(708).unwrap();
        for _ in 0..3 {
            let start = std::time::Instant::now();
            let bytes = document.to_file(None).unwrap();
            let saved = start.elapsed();
            let start = std::time::Instant::now();
            Document::from_file(&bytes).unwrap();
            let opened = start.elapsed();
            println!(
                "{} bytes, saved in {saved:?}, opened in {opened:?}",
                bytes.len()
            );
        }
    }
}
