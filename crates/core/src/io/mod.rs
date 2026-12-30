//! Import and export: bytes in, bytes out, no disk. What a file says is never trusted: damaged
//! or hostile content gives an error, not a panic, and no number in it decides how much memory
//! is taken.
//!
//! A new format is a file in this folder and a line in [`FORMATS`]. Axes and units change in
//! `space`, cleaning and limits are in `draft`, so a format only deals with its own syntax.

mod base64;
mod draft;
mod finish;
mod gltf;
mod mtl;
mod obj;
mod paint;
mod parcel;
mod pictures;
mod ply;
mod problem;
mod space;
mod stl;
mod svg;
mod three_mf;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::command::{Command, ImportedObject};
use crate::document::{Document, ImageId, MeshId, ObjectId};
use crate::error::CoreError;
use crate::evaluate::Evaluated;
use crate::image::Image;
use crate::mesh::{Bounds, MeshData};
use crate::printing::PrintOptions;
use crate::render::face_normal;
use crate::shapes::SIZE_RANGE;
use crate::transform::Transform;
use crate::triangulate::triangulate;
use draft::Draft;
pub(crate) use draft::{MAX_MATERIALS, MAX_OBJECTS};
pub(crate) use finish::PLAIN_COLOR;
pub(crate) use finish::new_material;
use finish::{Finish, Finishes};
pub use problem::{FilePart, ImportError, ImportWarning};
use space::{Space, placing, to_f32};
pub use space::{Unit, UpAxis};

/// The order is the one in which the window offers them.
static FORMATS: &[Format] = &[
    gltf::FORMAT,
    obj::FORMAT,
    three_mf::FORMAT,
    stl::FORMAT,
    ply::FORMAT,
    svg::FORMAT,
];

/// Reading more than this needs too much of the memory that WASM can have.
const MAX_FILE_MEGABYTES: u32 = 512;

type Read = fn(&[u8], &mut Draft) -> Result<(), ImportError>;
type Write = fn(&Model, &Space, &ExportOptions) -> Result<Vec<u8>, CoreError>;

struct Format {
    /// Lessons, settings and tools store it: never change one.
    id: &'static str,
    extensions: &'static [&'static str],
    /// What the numbers and axes mean unless the user says otherwise.
    unit: Unit,
    up: UpAxis,
    /// The rest is fixed by the format.
    options: &'static [FormatOption],
    read: Option<Read>,
    write: Option<Write>,
    beside: Option<Beside>,
    /// Whether the pictures on surfaces are written too.
    pictures: bool,
}

/// How a format that has no place for materials keeps them in a second file.
struct Beside {
    /// What the second files are called that a file mentions.
    names: fn(&[u8]) -> Vec<String>,
    /// Told what the first one is called, without its ending.
    write: fn(&Model, &str) -> Companion,
}

impl Format {
    fn find(id: &str) -> Result<&'static Self, CoreError> {
        let found = FORMATS.iter().find(|format| format.id == id);
        found.ok_or_else(|| CoreError::UnknownFormat(id.to_owned()))
    }

    fn space(&self, unit: Option<Unit>, up: Option<UpAxis>) -> Space {
        let allows = |option| self.options.contains(&option);
        Space::new(
            unit.filter(|_| allows(FormatOption::Unit))
                .unwrap_or(self.unit),
            up.filter(|_| allows(FormatOption::Up)).unwrap_or(self.up),
        )
    }
}

/// A choice that a format leaves to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum FormatOption {
    /// The files do not say it.
    Unit,
    /// The files do not say it.
    Up,
    /// Everything as one body, or every object as a part of its own.
    Separate,
}

/// What the window and other programs need to know to offer a format.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FormatInfo {
    /// `gltf`, `obj`, `3mf`…
    pub id: &'static str,
    /// Lower case, without a dot. New files get the first one.
    pub extensions: Vec<&'static str>,
    pub can_import: bool,
    pub can_export: bool,
    /// Used when the user chooses no unit.
    pub unit: Unit,
    /// Used when the user chooses no axis.
    pub up: UpAxis,
    /// What can be chosen; the rest is ignored.
    pub options: Vec<FormatOption>,
    /// Whether the pictures on surfaces are written too.
    pub pictures: bool,
}

/// Every format this version knows.
pub fn formats() -> Vec<FormatInfo> {
    let info = |format: &Format| FormatInfo {
        id: format.id,
        extensions: format.extensions.to_vec(),
        can_import: format.read.is_some(),
        can_export: format.write.is_some(),
        unit: format.unit,
        up: format.up,
        options: format.options.to_vec(),
        pictures: format.pictures,
    };
    FORMATS.iter().map(info).collect()
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, optional_fields))]
pub struct ImportOptions {
    /// `id` of a [`FormatInfo`].
    pub format: String,
    /// For objects that have no name in the file; usually the name of the file.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<String>"))]
    pub name: String,
    /// What 1 means in the file. Without it: the unit in [`FormatInfo`].
    pub unit: Option<Unit>,
    /// What points up in the file. Without it: the axis in [`FormatInfo`].
    pub up: Option<UpAxis>,
    /// The text of the files that belong to it, see [`companions`]. Without them their materials
    /// are missing.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<String>>"))]
    pub companions: Vec<String>,
}

/// The names of other files that a file needs and that lie next to it, without any folder: what a
/// file says must not lead anywhere else.
pub fn companions(bytes: &[u8], format: &str) -> Result<Vec<String>, CoreError> {
    let beside = Format::find(format)?.beside.as_ref();
    Ok(beside.map_or(vec![], |beside| (beside.names)(bytes)))
}

/// What was found in a file. See [`Imported::to_parcel`].
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    /// Adds what was found; nothing has changed until it is carried out. [`Self::command_for`]
    /// also looks for a place.
    pub command: Command,
    /// Whether the file says where things stand. A drawing does not.
    pub is_placed: bool,
    /// What the file had and the scene will not have; empty when everything came along.
    pub warnings: Vec<ImportWarning>,
}

/// Hears now and then how much of a file has been read, from 0 to 1.
pub type Progress<'a> = &'a dyn Fn(f32);

/// Reads a file without touching any document.
pub fn import(bytes: &[u8], options: &ImportOptions) -> Result<Imported, CoreError> {
    import_with_progress(bytes, options, &|_| ())
}

/// The same for a file that may take a while.
pub fn import_with_progress(
    bytes: &[u8],
    options: &ImportOptions,
    progress: Progress,
) -> Result<Imported, CoreError> {
    let format = Format::find(&options.format)?;
    let read = format
        .read
        .ok_or_else(|| CoreError::UnknownFormat(options.format.clone()))?;
    if bytes.len() as u64 > u64::from(MAX_FILE_MEGABYTES) << 20 {
        return Err(ImportError::FileTooLarge {
            max_megabytes: MAX_FILE_MEGABYTES,
        }
        .into());
    }
    let space = format.space(options.unit, options.up);
    let mut draft = Draft::new(space, &options.name, progress);
    draft.companions = &options.companions;
    read(bytes, &mut draft)?;
    if draft.objects.is_empty() {
        return Err(ImportError::Empty.into());
    }
    refuse_specks(&draft)?;

    let warnings = draft.losses.iter().map(|(loss, &count)| ImportWarning {
        message_key: loss.message_key().into(),
        count,
    });
    Ok(Imported {
        warnings: warnings.collect(),
        is_placed: draft.is_placed,
        command: Command::ImportObjects {
            group: draft.group(),
            meshes: draft.meshes,
            objects: draft.objects,
            materials: draft.materials,
            images: draft.images,
        },
    })
}

/// A model that nobody can see or pick was read in the wrong unit. The upper end is checked
/// point by point while reading.
fn refuse_specks(draft: &Draft) -> Result<(), ImportError> {
    let largest_side = |object: &ImportedObject| {
        let bounds = draft.meshes.get(object.mesh as usize)?.bounds()?;
        let sides = bounds.size().into_iter().zip(object.transform.scale);
        sides.map(|(side, factor)| side * factor).reduce(f32::max)
    };
    let mut sides = draft.objects.iter().filter_map(largest_side);
    if sides.any(|side| side >= *SIZE_RANGE.start()) {
        Ok(())
    } else {
        Err(ImportError::size_out_of_range())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, optional_fields))]
pub struct ExportOptions {
    /// `id` of a [`FormatInfo`].
    pub format: String,
    /// Without it: everything visible.
    pub objects: Option<Vec<ObjectId>>,
    /// What each object is called on the screen. The core cannot know it, because default names
    /// depend on the language. Objects that are missing here are called "Object 7".
    #[serde(default)]
    #[cfg_attr(test, ts(optional, type = "Record<ObjectId, string>"))]
    pub names: BTreeMap<ObjectId, String>,
    /// What 1 means in the file. Without it: the unit in [`FormatInfo`].
    pub unit: Option<Unit>,
    /// What points up in the file. Without it: the axis in [`FormatInfo`].
    pub up: Option<UpAxis>,
    /// Width, depth and height of what the printer has room for, in metres. Formats for printers
    /// put the model in the middle. Without it: what most printers at home can do.
    pub plate: Option<[f32; 3]>,
    /// Every object becomes a part of its own, as for printing in several colours.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
    pub separate: bool,
    /// What the file will be called, without its ending. OBJ needs it to mention the second file
    /// that has the materials ([`Document::export_companion`]); without it they are left out.
    pub file_name: Option<String>,
}

/// A second file that belongs to an exported one and has to lie next to it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Companion {
    /// With its ending. The first file mentions it, so it must be called like this.
    pub name: String,
    pub text: String,
}

impl ExportOptions {
    fn plate(&self) -> Result<[f32; 3], CoreError> {
        let usual = PrintOptions::default();
        let plate = self.plate.unwrap_or(usual.plate);
        PrintOptions { plate, ..usual }
            .checked()
            .map(|options| options.plate)
    }
}

/// The real measures of what an export would contain, along the axes of the scene.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ExportMeasures {
    /// Along X, in metres.
    pub width: f32,
    /// Along Y, in metres.
    pub depth: f32,
    /// Along Z, in metres.
    pub height: f32,
    pub object_count: u32,
    pub triangle_count: u32,
}

/// One object on its way into a file.
struct Piece<'a> {
    name: String,
    transform: Transform,
    /// Linked copies have the same one.
    mesh_id: MeshId,
    mesh: &'a MeshData,
    /// For every slot of the mesh the place of its material in [`Model::finishes`].
    finishes: Vec<usize>,
}

impl Piece<'_> {
    fn finish(&self, face: usize) -> usize {
        let slot = usize::from(self.mesh.slot(face));
        self.finishes.get(slot).copied().unwrap_or(0)
    }
}

/// Everything that goes into a file.
struct Model<'a> {
    pieces: Vec<Piece<'a>>,
    finishes: Vec<Finish>,
    /// Those that the finishes show.
    images: BTreeMap<ImageId, &'a Image>,
}

impl Model<'_> {
    /// Without any material.
    fn is_plain(&self) -> bool {
        self.finishes.iter().all(|finish| finish.look.is_none())
    }
}

/// Walks through the faces with their positions and the one normal that the viewer uses for the
/// whole face, also when it is bent.
fn for_each_face(mesh: &MeshData, mut visit: impl FnMut(&[u32], &[[f32; 3]], [f32; 3])) {
    let mut positions = Vec::new();
    for face in mesh.faces() {
        let place = |&point: &u32| mesh.points().get(point as usize).copied();
        positions.clear();
        positions.extend(face.iter().filter_map(place));
        visit(face, &positions, face_normal(&positions));
    }
}

/// The faces cut the way the viewer cuts them: the number of the face, and those of the points.
fn for_each_triangle(mesh: &MeshData, mut visit: impl FnMut(usize, [u32; 3])) {
    let mut number = 0;
    for_each_face(mesh, |face, positions, normal| {
        triangulate(positions, normal.map(f64::from), |triangle| {
            visit(number, triangle.map(|corner| face[corner as usize]));
        });
        number += 1;
    });
}

impl Document {
    /// The content of a new file. The document does not change.
    pub fn export(&self, options: &ExportOptions) -> Result<Vec<u8>, CoreError> {
        let format = Format::find(&options.format)?;
        let write = format
            .write
            .ok_or_else(|| CoreError::UnknownFormat(options.format.clone()))?;
        let model = self.model(options)?;
        write(&model, &format.space(options.unit, options.up), options)
    }

    /// What has to be saved next to the file that [`export`](Self::export) gives for the same
    /// options, if anything.
    pub fn export_companion(
        &self,
        options: &ExportOptions,
    ) -> Result<Option<Companion>, CoreError> {
        let beside = Format::find(&options.format)?.beside.as_ref();
        let (Some(beside), Some(name)) = (beside, &options.file_name) else {
            return Ok(None);
        };
        let model = self.model(options)?;
        Ok((!model.is_plain()).then(|| (beside.write)(&model, name)))
    }

    /// Exact, also for turned objects. `None` means everything visible, as in [`ExportOptions`].
    pub fn export_measures(
        &self,
        objects: Option<&[ObjectId]>,
    ) -> Result<ExportMeasures, CoreError> {
        let ids = self.exported(objects)?;
        let mut bounds: Option<Bounds> = None;
        let mut triangles = 0;
        for &id in &ids {
            let mesh = self.mesh_of(id)?;
            triangles += mesh.triangle_count();
            let place = placing(&self.object(id)?.transform);
            for &point in mesh.points() {
                let point = to_f32(place(point));
                bounds = Some(bounds.map_or(Bounds::around(point), |all| all.including(point)));
            }
        }
        let [width, depth, height] = bounds.unwrap_or_default().size();
        Ok(ExportMeasures {
            width,
            depth,
            height,
            object_count: ids.len() as u32,
            triangle_count: u32::try_from(triangles).unwrap_or(u32::MAX),
        })
    }

    /// Which of these objects are part of the model, or of all visible ones without a list. An
    /// error if there is none.
    pub(crate) fn exported(
        &self,
        objects: Option<&[ObjectId]>,
    ) -> Result<Vec<ObjectId>, CoreError> {
        let ids: BTreeSet<ObjectId> = match objects {
            Some([]) => return Err(CoreError::NothingSelected),
            Some(objects) => objects.iter().copied().collect(),
            None => self.visible_objects().map(|(id, _)| id).collect(),
        };
        let is_solid = self.solids();
        let mut found = Vec::with_capacity(ids.len());
        for id in ids {
            // Reference pictures are for modelling along them, not part of the model. What holes
            // do is seen in the others.
            let is_card = self.object(id)?.image.is_some();
            if self.evaluated(id)?.mesh.face_count() > 0 && !is_card && is_solid(id) {
                found.push(id);
            }
        }
        match found.is_empty() {
            true => Err(CoreError::NothingToExport),
            false => Ok(found),
        }
    }

    fn model(&self, options: &ExportOptions) -> Result<Model<'_>, CoreError> {
        let mut finishes = Finishes::default();
        let mut pieces = vec![];
        for id in self.exported(options.objects.as_deref())? {
            let Evaluated { id: mesh_id, mesh } = self.evaluated(id)?;
            let name = options.names.get(&id).cloned();
            pieces.push(Piece {
                name: name.unwrap_or_else(|| format!("Object {}", id.0)),
                transform: self.object(id)?.transform,
                mesh_id,
                mesh,
                finishes: finishes.of(self, self.palette_of(id)?, mesh)?,
            });
        }
        let textures = finishes.list.iter().filter_map(|it| it.look?.texture);
        let images = textures.flat_map(|it| it.images());
        let images = images.map(|id| Ok((id, &**self.image(id)?)));
        let images = images.collect::<Result<_, CoreError>>()?;
        Ok(Model {
            pieces,
            images,
            finishes: finishes.list,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use glam::DVec3;

    use super::*;
    use crate::command::ImportedMaterial;
    use crate::material::{Color, MaterialLook};
    use crate::shapes::Shape;

    pub(super) fn import_options(format: &str) -> ImportOptions {
        ImportOptions {
            format: format.into(),
            name: "file".into(),
            unit: None,
            up: None,
            companions: vec![],
        }
    }

    pub(super) fn export_options(format: &str) -> ExportOptions {
        ExportOptions {
            format: format.into(),
            ..ExportOptions::default()
        }
    }

    /// `materials` for `warning.import.materials`.
    pub(super) fn short_names(warnings: &[ImportWarning]) -> Vec<(&'static str, u32)> {
        let short = |warning: &ImportWarning| match warning.message_key {
            Cow::Borrowed(key) => (key.strip_prefix("warning.import.").unwrap(), warning.count),
            Cow::Owned(_) => panic!("only a parcel brings its own text along"),
        };
        warnings.iter().map(short).collect()
    }

    /// Carries the import out in an empty scene.
    pub(super) fn open(bytes: &[u8], format: &str) -> (Document, Vec<ImportWarning>) {
        open_with(bytes, &import_options(format))
    }

    fn open_with(bytes: &[u8], options: &ImportOptions) -> (Document, Vec<ImportWarning>) {
        let imported = import(bytes, options).unwrap();
        let mut document = Document::default();
        imported.command.apply(&mut document).unwrap();
        (document, imported.warnings)
    }

    /// Two of them: one red but for a side without a material, one blue and half seen through but
    /// for a red side. The first one is called "Kırmızı", the other has no name.
    pub(super) fn painted_cubes() -> Document {
        let cube = |slots: [u16; 6]| {
            let cube = Shape::Cube { size: 1.0 }.mesh().unwrap();
            cube.with_slots(slots.to_vec()).unwrap()
        };
        let object = |mesh: u32, materials: Vec<Option<u32>>| ImportedObject {
            name: format!("Kutu {mesh}"),
            mesh,
            transform: Transform::at([3.0 * mesh as f32, 0.0, 0.5]),
            materials,
        };
        let material = |name: &str, color, transparency| ImportedMaterial {
            name: name.into(),
            look: MaterialLook {
                color: Color(color),
                transparency,
                metallic: 0.25,
                roughness: 0.75,
                ..MaterialLook::default()
            },
        };
        let command = Command::ImportObjects {
            meshes: vec![cube([0, 0, 1, 0, 0, 0]), cube([1, 0, 0, 0, 0, 0])],
            objects: vec![
                object(0, vec![Some(0), None]),
                object(1, vec![Some(1), Some(0)]),
            ],
            materials: vec![
                material("Kırmızı", [200, 20, 20], 0.0),
                material("", [20, 40, 200], 0.5),
            ],
            images: vec![],
            group: None,
        };
        let mut document = Document::default();
        command.apply(&mut document).unwrap();
        document
    }

    /// For every triangle, by the place of its middle in tenths of a millimetre, the name and the
    /// look of its material.
    pub(super) fn looks(
        document: &Document,
    ) -> BTreeMap<[i64; 3], Option<(Option<String>, MaterialLook)>> {
        let mut looks = BTreeMap::new();
        for id in document.object_ids() {
            let place = placing(&document.object(id).unwrap().transform);
            let mesh = document.mesh_of(id).unwrap();
            let palette = document.palette_of(id).unwrap();
            for_each_triangle(mesh, |face, triangle| {
                let corners = triangle.map(|point| place(mesh.points()[point as usize]));
                let middle = corners.iter().sum::<DVec3>() / 3.0;
                let material = palette.material(mesh.slot(face));
                let material = material.map(|id| document.material(id).unwrap());
                let look = material.map(|it| (it.name.custom.clone(), it.look));
                looks.insert((middle * 1e4).round().to_array().map(|it| it as i64), look);
            });
        }
        looks
    }

    #[test]
    fn every_face_keeps_its_material_in_every_format_that_has_them() {
        let document = painted_cubes();
        let expected = looks(&document);
        assert_eq!(expected.len(), 24);
        for format in ["gltf", "obj", "ply"] {
            let mut options = export_options(format);
            options.file_name = Some("Boyalı küp".into());
            let bytes = document.export(&options).unwrap();
            let beside = document.export_companion(&options).unwrap();
            assert_eq!(beside.is_some(), format == "obj");
            let mut options = import_options(format);
            let names: Vec<_> = beside.iter().map(|it| it.name.clone()).collect();
            assert_eq!(companions(&bytes, format).unwrap(), names);
            options.companions = beside.into_iter().map(|it| it.text).collect();
            let (back, warnings) = open_with(&bytes, &options);
            assert_eq!(warnings, [], "{format}");
            let found = looks(&back);
            assert!(found.keys().eq(expected.keys()), "{format}");
            for (place, wanted) in &expected {
                let hint = format!("{format} {place:?}");
                let (Some((name, look)), Some((wanted_name, wanted))) = (&found[place], wanted)
                else {
                    assert_eq!(found[place].is_some(), wanted.is_some(), "{hint}");
                    continue;
                };
                assert_eq!(look.color, wanted.color, "{hint}");
                if format != "ply" {
                    assert_eq!((name, look), (wanted_name, wanted), "{hint}");
                }
            }
        }
        // STL has no place for them, and nobody expects them there.
        let bytes = document.export(&export_options("stl")).unwrap();
        assert!(looks(&open(&bytes, "stl").0).values().all(Option::is_none));
    }

    /// Three spheres: one that is red with paint on it, a plain one with paint, and a red one.
    pub(super) fn spheres_with_paint() -> Document {
        let sphere = Shape::Sphere {
            radius: 0.5,
            segments: 12,
            rings: 8,
        };
        let sphere = sphere.mesh().unwrap();
        let coat = |point: usize| match point % 7 {
            0 => [0, 0, 200, 255],
            1 => [0, 200, 0, 90],
            _ => [0; 4],
        };
        let coats = (0..sphere.point_count()).map(coat).collect();
        let painted = sphere.clone().with_coats(coats).unwrap();
        let object = |place: f32, mesh: u32, materials: Vec<Option<u32>>| ImportedObject {
            name: format!("Top {place}"),
            mesh,
            transform: Transform::at([place, 0.0, 0.5]),
            materials,
        };
        let command = Command::ImportObjects {
            meshes: vec![painted, sphere],
            objects: vec![
                object(0.0, 0, vec![Some(0)]),
                object(2.0, 0, vec![]),
                object(4.0, 1, vec![Some(0)]),
            ],
            materials: vec![ImportedMaterial {
                name: "Kırmızı".into(),
                look: MaterialLook {
                    color: Color([200, 20, 20]),
                    metallic: 0.25,
                    glow: 0.5,
                    ..MaterialLook::default()
                },
            }],
            images: vec![],
            group: None,
        };
        let mut document = Document::default();
        command.apply(&mut document).unwrap();
        document
    }

    /// What can be seen at every corner of every triangle, by the places of its middle and of the
    /// corner in tenths of a millimetre.
    pub(super) fn seen(document: &Document) -> BTreeMap<[[i64; 3]; 2], Color> {
        let mut seen = BTreeMap::new();
        for id in document.object_ids() {
            let place = placing(&document.object(id).unwrap().transform);
            let mesh = document.mesh_of(id).unwrap();
            let palette = document.palette_of(id).unwrap();
            for_each_triangle(mesh, |face, triangle| {
                let material = palette.material(mesh.slot(face));
                let below = material.map(|id| document.material(id).unwrap().look.color);
                let below = below.unwrap_or(finish::PLAIN_COLOR);
                let corners = triangle.map(|point| place(mesh.points()[point as usize]));
                let middle = corners.iter().sum::<DVec3>() / 3.0;
                for (point, corner) in triangle.into_iter().zip(corners) {
                    let key = [middle, corner].map(|it| (it * 1e4).round().to_array());
                    let key = key.map(|it| it.map(|value| value as i64));
                    seen.insert(key, paint::color_at(mesh, point, below));
                }
            });
        }
        seen
    }

    #[test]
    fn paint_goes_through_every_format_that_has_colours_for_points() {
        let document = spheres_with_paint();
        let expected = seen(&document);
        let different: BTreeSet<_> = expected.values().collect();
        assert_eq!(different.len(), 5);
        for format in ["gltf", "obj", "ply"] {
            let mut options = export_options(format);
            options.file_name = Some("Toplar".into());
            let bytes = document.export(&options).unwrap();
            let beside = document.export_companion(&options).unwrap();
            let mut options = import_options(format);
            options.companions = beside.into_iter().map(|it| it.text).collect();
            let (back, warnings) = open_with(&bytes, &options);
            assert_eq!(warnings, [], "{format}");
            let found = seen(&back);
            assert!(found.keys().eq(expected.keys()), "{format}");
            for (place, wanted) in &expected {
                assert_eq!(&found[place], wanted, "{format} {place:?}");
            }
        }
    }

    #[test]
    fn materials_beside_a_file_need_its_name() {
        let document = painted_cubes();
        let mut options = export_options("obj");
        let text = |options: &ExportOptions| {
            let bytes = document.export(options).unwrap();
            String::from_utf8(bytes).unwrap()
        };
        assert_eq!(document.export_companion(&options).unwrap(), None);
        assert!(!text(&options).contains("mtl"));
        options.file_name = Some("a/b c".into());
        let beside = document.export_companion(&options).unwrap().unwrap();
        assert_eq!(beside.name, "a_b_c.mtl");
        assert!(text(&options).contains("mtllib a_b_c.mtl\n"));

        // Without materials nothing changes.
        let plain = Document::with_starting_cube().unwrap();
        assert_eq!(plain.export_companion(&options).unwrap(), None);
        let named = plain.export(&options).unwrap();
        assert_eq!(named, plain.export(&export_options("obj")).unwrap());
    }

    #[test]
    fn a_large_file_tells_how_far_it_is() {
        let mut document = Document::default();
        document.replace_with_test_grid(200).unwrap();
        for format in exchanged() {
            let file = document.export(&export_options(format)).unwrap();
            let heard = std::cell::RefCell::new(Vec::new());
            let progress = |part| heard.borrow_mut().push(part);
            import_with_progress(&file, &import_options(format), &progress).unwrap();
            let heard = heard.into_inner();
            assert!(heard.len() > 2, "{format}: {heard:?}");
            assert!(heard.is_sorted(), "{format}: {heard:?}");
            assert!(heard.iter().all(|part| (0.0..=1.0).contains(part)));
        }
    }

    /// Different along every axis and in every direction, so that a swapped or mirrored axis
    /// cannot go unnoticed: a flag. Its pole stands on the origin, the cloth points right, and a
    /// nose at the top looks to the front.
    pub(super) fn flag() -> MeshData {
        let points = vec![
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 3.0],
            [1.5, 0.0, 3.0],
            [1.5, 0.0, 2.0],
            [0.25, 0.0, 2.0],
            [0.0, -0.5, 3.0],
        ];
        // The cloth bends inwards and faces the front; the nose faces right.
        let faces = vec![0, 4, 3, 2, 1, 0, 1, 5];
        MeshData::new(points, vec![0, 5, 8], faces).unwrap()
    }

    /// The formats that can be written and read again.
    fn exchanged() -> impl Iterator<Item = &'static str> {
        let both = |format: &&Format| format.write.is_some() && format.read.is_some();
        FORMATS.iter().filter(both).map(|format| format.id)
    }

    fn turned() -> Transform {
        Transform::at([4.0, -3.0, 0.5])
            .with_degrees([30.0, -40.0, 75.0])
            .and_then(|turned| turned.resized([2.0, 0.5, 1.25], [4.0, -3.0, 0.5]))
            .unwrap()
    }

    fn shapes() -> [Shape; 7] {
        let (radius, segments) = (0.5, 12);
        [
            Shape::Cube { size: 1.0 },
            Shape::Plane {
                size: 2.0,
                segments: 3,
            },
            Shape::Sphere {
                radius,
                segments,
                rings: 6,
            },
            Shape::Icosphere {
                radius,
                subdivisions: 2,
            },
            Shape::Cylinder {
                radius,
                height: 2.0,
                segments,
            },
            Shape::Cone {
                radius,
                height: 2.0,
                segments,
            },
            Shape::Torus {
                radius,
                tube_radius: 0.2,
                segments,
                tube_segments: 6,
            },
        ]
    }

    /// The points of the whole scene, in the order of the meshes.
    fn world_points(document: &Document) -> Vec<DVec3> {
        let place = |id| {
            let object = document.object(id).unwrap();
            let points = document.mesh_of(id).unwrap().points().to_vec();
            points.into_iter().map(placing(&object.transform))
        };
        document.object_ids().flat_map(place).collect()
    }

    /// Of the space between the faces and the origin; the sign tells inside from outside.
    fn volume(document: &Document) -> f64 {
        let mut total = 0.0;
        for id in document.object_ids() {
            let place = placing(&document.object(id).unwrap().transform);
            for_each_face(document.mesh_of(id).unwrap(), |_, positions, normal| {
                triangulate(positions, normal.map(f64::from), |triangle| {
                    let [a, b, c] = triangle.map(|corner| place(positions[corner as usize]));
                    total += a.dot(b.cross(c)) / 6.0;
                });
            });
        }
        total
    }

    /// Same points at the same places, whatever their order, and faces that look the same way.
    fn assert_same(actual: &Document, expected: &Document, hint: &str) {
        let (points, wanted) = (world_points(actual), world_points(expected));
        assert_eq!(points.len(), wanted.len(), "{hint}");
        for point in wanted {
            let nearest = points.iter().map(|other| other.distance(point));
            let nearest = nearest.fold(f64::INFINITY, f64::min);
            assert!(nearest < 2e-6, "{hint}: {point} is {nearest} away");
        }
        let (volume, wanted) = (volume(actual), volume(expected));
        assert!((volume - wanted).abs() < 1e-5, "{hint}: {volume} {wanted}");
        let measure = |document: &Document| document.export_measures(None).unwrap();
        let (measures, wanted) = (measure(actual), measure(expected));
        assert_eq!(measures.triangle_count, wanted.triangle_count, "{hint}");
        for (side, wanted) in [
            (measures.width, wanted.width),
            (measures.depth, wanted.depth),
            (measures.height, wanted.height),
        ] {
            assert!((side - wanted).abs() < 4e-6, "{hint}: {side} {wanted}");
        }
    }

    #[test]
    fn every_shape_comes_back_from_every_format() {
        for format in exchanged() {
            for shape in shapes() {
                let hint = format!("{format} {shape:?}");
                let mut document = Document::default();
                let mesh = shape.mesh().unwrap();
                let face_count = mesh.face_count();
                let id = document.add_mesh_object(shape.name_key(), mesh, turned());
                let mut options = export_options(format);
                options.names.insert(id, "Kutu".into());
                let bytes = document.export(&options).unwrap();
                let (back, warnings) = open(&bytes, format);
                assert_eq!(warnings, [], "{hint}");
                assert_same(&back, &document, &hint);

                let info = &back.object_infos().unwrap()[0];
                let name = info.name.custom.as_deref();
                let has_names = !["stl", "ply"].contains(&format);
                assert_eq!(name, Some(if has_names { "Kutu" } else { "file" }));
                if format == "obj" {
                    assert_eq!(info.face_count as usize, face_count, "{hint}");
                }
                // The second time nothing is left to change.
                let id = back.object_ids().next().unwrap();
                options.names = [(id, "Kutu".into())].into();
                let again = back.export(&options).unwrap();
                assert_same(&open(&again, format).0, &back, &hint);
            }
        }
    }

    #[test]
    fn the_flag_keeps_its_directions_in_every_format_unit_and_axis() {
        for transform in [Transform::default(), turned()] {
            let mut document = Document::default();
            document.add_mesh_object("flag", flag(), transform);
            for format in exchanged() {
                for unit in [None, Some(Unit::Centimetre), Some(Unit::Inch)] {
                    for up in [None, Some(UpAxis::Y), Some(UpAxis::Z)] {
                        let bytes = document.export(&ExportOptions {
                            unit,
                            up,
                            ..export_options(format)
                        });
                        let options = ImportOptions {
                            unit,
                            up,
                            ..import_options(format)
                        };
                        let (back, _) = open_with(&bytes.unwrap(), &options);
                        assert_same(&back, &document, &format!("{format} {unit:?} {up:?}"));
                    }
                }
            }
        }
    }

    #[test]
    fn several_objects_keep_their_names_places_and_shared_geometry() {
        let mut document = Document::default();
        let first = document.add_mesh_object("shape.cube", flag(), turned());
        let copy = crate::document::Object {
            transform: Transform::at([-5.0, 0.0, 0.0]),
            ..crate::document::Object::clone(document.object(first).unwrap())
        };
        let second = document.add_object(copy);
        let names = [
            (first, "Masa ayağı".to_owned()),
            (second, "Masa ayağı 2".to_owned()),
        ];
        for (format, expected) in [
            ("gltf", ["Masa ayağı", "Masa ayağı 2"]),
            ("obj", ["Masa_ayağı", "Masa_ayağı_2"]),
        ] {
            let bytes = document.export(&ExportOptions {
                names: names.clone().into(),
                ..export_options(format)
            });
            let (back, _) = open(&bytes.unwrap(), format);
            assert_same(&back, &document, format);
            let infos = back.object_infos().unwrap();
            let found: Vec<_> = infos.iter().map(|info| info.name.custom.clone()).collect();
            assert_eq!(found, expected.map(|name| Some(name.to_owned())));
            assert_eq!(infos[0].mesh_id == infos[1].mesh_id, format == "gltf");
        }
    }

    #[test]
    fn only_what_is_chosen_or_visible_is_exported() {
        let mut document = Document::default();
        let cube = || Shape::Cube { size: 1.0 }.mesh().unwrap();
        let small = document.add_mesh_object("a", cube(), Transform::default());
        let far = Transform::at([10.0, 0.0, 0.0]);
        let hidden = document.add_mesh_object("b", cube(), far);
        document.object_mut(hidden).unwrap().visible = false;

        let width = |objects: Option<&[ObjectId]>| {
            let measures = document.export_measures(objects).unwrap();
            for format in exchanged() {
                let bytes = document.export(&ExportOptions {
                    objects: objects.map(<[_]>::to_vec),
                    ..export_options(format)
                });
                let back = open(&bytes.unwrap(), format).0;
                let back = back.export_measures(None).unwrap();
                assert_eq!(back.width, measures.width);
                assert_eq!(back.triangle_count, measures.triangle_count);
            }
            (measures.width, measures.object_count)
        };
        assert_eq!(width(None), (1.0, 1));
        // Twice the same object is still one.
        assert_eq!(width(Some(&[small, hidden, small])), (11.0, 2));

        let refused = |objects: Option<Vec<ObjectId>>, document: &Document| {
            document.export(&ExportOptions {
                objects,
                ..export_options("stl")
            })
        };
        let missing = ObjectId(99);
        assert_eq!(
            refused(Some(vec![]), &document),
            Err(CoreError::NothingSelected)
        );
        assert_eq!(
            refused(Some(vec![missing]), &document),
            Err(CoreError::ObjectNotFound(missing))
        );
        let nothing = Document::default();
        assert_eq!(refused(None, &nothing), Err(CoreError::NothingToExport));
        assert_eq!(
            nothing.export_measures(None),
            Err(CoreError::NothingToExport)
        );
    }

    #[test]
    fn measures_are_exact_for_turned_objects() {
        let mut document = Document::default();
        let transform = Transform::default().with_degrees([0.0, 0.0, 45.0]).unwrap();
        let tube = Shape::Cylinder {
            radius: 0.1,
            height: 0.3,
            segments: 64,
        };
        document.add_mesh_object("a", tube.mesh().unwrap(), transform);
        let measures = document.export_measures(None).unwrap();
        // A box around the turned box would be 28 cm wide.
        assert!((measures.width - 0.2).abs() < 1e-6, "{measures:?}");
        assert!((measures.height - 0.3).abs() < 1e-6);
        assert_eq!((measures.object_count, measures.triangle_count), (1, 252));
    }

    #[test]
    fn formats_are_listed_and_unknown_ones_refused() {
        let list = formats();
        let ids: Vec<_> = list.iter().map(|info| info.id).collect();
        assert_eq!(ids, ["gltf", "obj", "3mf", "stl", "ply", "svg"]);
        assert_eq!(list[0].extensions, ["glb", "gltf"]);
        let without = |can: fn(&FormatInfo) -> bool| {
            let infos = list.iter().filter(|info| !can(info));
            infos.map(|info| info.id).collect::<Vec<_>>()
        };
        assert_eq!(without(|info| info.can_import), ["3mf"]);
        // Drawings are flat, models are not.
        assert_eq!(without(|info| info.can_export), ["svg"]);
        assert_eq!(without(|info| !info.pictures), ["gltf"]);
        assert_eq!((list[3].unit, list[3].up), (Unit::Millimetre, UpAxis::Z));
        assert!(list[0].options.is_empty());

        let unknown = CoreError::UnknownFormat("blend".into());
        assert_eq!(import(&[], &import_options("blend")), Err(unknown.clone()));
        let document = Document::with_starting_cube().unwrap();
        assert_eq!(document.export(&export_options("blend")), Err(unknown));
    }

    #[test]
    fn options_arrive_as_json_and_may_be_left_out() {
        let options: ExportOptions = serde_json::from_str(
            r#"{"format":"stl","objects":[3],"names":{"3":"Küp"},"unit":"centimetre","up":"y"}"#,
        )
        .unwrap();
        assert_eq!(options.names[&ObjectId(3)], "Küp");
        assert_eq!(
            (options.unit, options.up),
            (Some(Unit::Centimetre), Some(UpAxis::Y))
        );
        let options: ExportOptions = serde_json::from_str(r#"{"format":"stl"}"#).unwrap();
        assert_eq!(options, export_options("stl"));
        let options: ExportOptions =
            serde_json::from_str(r#"{"format":"3mf","plate":[0.2,0.3,0.4],"separate":true}"#)
                .unwrap();
        assert_eq!(
            (options.plate, options.separate),
            (Some([0.2, 0.3, 0.4]), true)
        );
        let options: ImportOptions = serde_json::from_str(r#"{"format":"stl"}"#).unwrap();
        assert_eq!((options.name.as_str(), options.unit), ("", None));
    }

    #[test]
    fn a_model_in_the_wrong_unit_is_refused_when_nobody_could_see_or_place_it() {
        let mut document = Document::default();
        let mesh = |size: f32| Shape::Cube { size }.mesh().unwrap();
        document.add_mesh_object("a", mesh(1e5), Transform::default());
        let read = |document: &Document, written, read| {
            let bytes = document.export(&ExportOptions {
                unit: Some(written),
                ..export_options("stl")
            });
            let options = ImportOptions {
                unit: Some(read),
                ..import_options("stl")
            };
            import(&bytes.unwrap(), &options).map(|_| ())
        };
        let refused = Err(ImportError::size_out_of_range().into());
        assert_eq!(read(&document, Unit::Millimetre, Unit::Metre), refused);
        let mut document = Document::default();
        document.add_mesh_object("a", mesh(1e-5), Transform::default());
        assert_eq!(read(&document, Unit::Metre, Unit::Millimetre), refused);
        assert_eq!(read(&document, Unit::Metre, Unit::Metre), Ok(()));
    }

    /// Nothing in a file may cause a panic, and whatever is accepted must work.
    #[test]
    fn damaged_files_never_cause_a_panic() {
        // A fixed sequence, so that a failure can be repeated.
        let mut state = 1_u32;
        let mut random = move |below: usize| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as usize % below
        };
        let mut document = Document::default();
        document.add_mesh_object("a", flag(), turned());
        let cone = Shape::Cone {
            radius: 1.0,
            height: 1.0,
            segments: 5,
        };
        document.add_mesh_object("b", cone.mesh().unwrap(), Transform::default());

        let mut samples: Vec<(&str, Vec<u8>)> = ["gltf", "obj", "stl"]
            .map(|format| (format, document.export(&export_options(format)).unwrap()))
            .into();
        samples.push(("gltf", gltf::sample_text()));
        samples.push(("stl", stl::SAMPLE_TEXT.into()));
        samples.push(("svg", svg::SAMPLE.into()));
        for (format, bytes) in samples {
            assert!(import(&bytes, &import_options(format)).is_ok(), "{format}");
            let mut refused = 0;
            let mut check = |bytes: &[u8]| {
                if let Ok(imported) = import(bytes, &import_options(format)) {
                    let mut document = Document::default();
                    imported.command.apply(&mut document).unwrap();
                    document.object_infos().unwrap();
                    document.export(&export_options("gltf")).unwrap();
                } else {
                    refused += 1;
                }
            };
            for end in 0..bytes.len() {
                check(&bytes[..end]);
            }
            for _ in 0..20_000 {
                let mut damaged = bytes.clone();
                for _ in 0..=random(3) {
                    let at = random(damaged.len());
                    damaged[at] = match random(4) {
                        0 => 0,
                        1 => 255,
                        // Text stays readable more often, which gets further into the reader.
                        2 => b"0123456789-.,e/\n []{}"[random(21)],
                        _ => random(256) as u8,
                    };
                }
                check(&damaged);
            }
            assert!(refused > 100, "{format}: only {refused} were refused");
        }
    }
}
