//! OBJ: text with points and polygons that share them. The format has no units and no axes; most
//! programs read it with Y up, and Blender writes metres.
//!
//! Lines: `v x y z` a point, or `v x y z r g b` with a colour from 0 to 1 as many programs write it, `vn x y z` a normal, `vt u v` a place in a picture, `f 1 2 3` a face by
//! point numbers from 1 (or from -1 backwards), `f 1/6/4 2/7/4 3/8/5` one with the numbers of its
//! places and normals (`1//4` without a place), `o` and `g` begin an object or a group, `s 1` a
//! curved surface and `s off` flat faces. `usemtl name` says which
//! material the next faces have; what it looks like is in a second file (`mtl.rs`).

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::ops::Range;

use glam::Vec3;

use super::draft::{Draft, MAX_OBJECTS, MeshBuilder, NO_NORMAL, NO_PLACE};
use super::finish::from_shown;
use super::mtl::{self, Library};
use super::problem::{FilePart, ImportError, Loss};
use super::space::{Space, Unit, UpAxis, placing, to_f32};
use super::stl::parse_number;
use super::{Beside, ExportOptions, Format, FormatOption, Model, Piece};
use crate::error::CoreError;
use crate::material::Color;
use crate::render::{curved_normals, face_normal, surfaces};

pub(super) const FORMAT: Format = Format {
    id: "obj",
    extensions: &["obj"],
    unit: Unit::Metre,
    up: UpAxis::Y,
    options: &[FormatOption::Unit, FormatOption::Up],
    read: Some(read),
    write: Some(write),
    beside: Some(Beside {
        names: mtl::names,
        write: mtl::write,
    }),
    pictures: false,
};

fn write(model: &Model, space: &Space, options: &ExportOptions) -> Result<Vec<u8>, CoreError> {
    let mut text = String::from("# Made with Polyfinch\n");
    let library = options.file_name.as_ref().filter(|_| !model.is_plain());
    // Writing into a `String` cannot fail.
    write_text(&mut text, model, space, library).map_err(|_| CoreError::ExportTooLarge)?;
    Ok(text.into_bytes())
}

/// `library`: what the file with the materials is called, if there will be one.
fn write_text(
    text: &mut String,
    model: &Model,
    space: &Space,
    library: Option<&String>,
) -> std::fmt::Result {
    let mut materials = vec![];
    if let Some(library) = library {
        writeln!(text, "mtllib {}", mtl::file_name(library))?;
        materials = mtl::names_of(&model.finishes);
    }
    // Numbers go through the whole file, whatever object they belong to.
    let mut first_point = 1;
    let mut known = Known::default();
    for piece in &model.pieces {
        writeln!(text, "o {}", safe_name(&piece.name))?;
        let place = placing(&piece.transform);
        let points = piece.mesh.points().iter();
        let points: Vec<_> = points
            .map(|&point| to_f32(space.point_to_file(place(point))))
            .collect();
        let colors = match piece.is_painted() {
            true => piece.point_colors(&model.finishes),
            false => vec![],
        };
        for (number, [x, y, z]) in points.iter().enumerate() {
            // The shortest text that gives the same f32 again.
            write!(text, "v {x} {y} {z}")?;
            // Not in the standard, but many programs know it: how bright the screen is there.
            if let Some(color) = colors.get(number) {
                let part = |part: u8| (f64::from(part) / 255.0 * 1e4).round() / 1e4;
                let [red, green, blue] = color.0.map(part);
                write!(text, " {red} {green} {blue}")?;
            }
            text.push('\n');
        }
        first_point += write_faces(text, piece, points, first_point, &mut known, &materials)?;
    }
    Ok(())
}

/// The numbers of what is in the file already.
#[derive(Default)]
struct Known {
    /// By ten thousandths.
    normals: HashMap<[i32; 3], usize>,
    /// By the bits of the places in a picture.
    places: HashMap<[u32; 2], usize>,
}

/// Answers how many points there were. `materials` are the names of all finishes, or nothing if
/// they are to be left out.
fn write_faces(
    text: &mut String,
    piece: &Piece,
    points: Vec<[f32; 3]>,
    first_point: usize,
    known: &mut Known,
    materials: &[String],
) -> Result<usize, std::fmt::Error> {
    // Without normals many programs would show edges as if they were round.
    writeln!(text, "s off")?;
    let count = points.len();
    // As they stand in the file, so that stretched objects have the right normals too.
    let placed = piece.mesh.with_points(points);
    let placed = placed.map_err(|_| std::fmt::Error)?;
    let curved = curved_normals(&placed);
    let surfaces = surfaces(&placed);
    // Some programs make a part of its own whenever the material changes.
    let by_material = (!materials.is_empty()).then(|| {
        let mut faces: Vec<_> = (0..placed.face_count()).collect();
        faces.sort_by_key(|&face| piece.finish(face));
        faces
    });
    let mut last_material = None;
    let mut last_surface = 0;
    let mut positions = Vec::new();
    let mut numbers = Vec::new();
    let mut places = Vec::new();
    for turn in 0..placed.face_count() {
        let sorted = by_material.as_ref().and_then(|faces| faces.get(turn));
        let index = sorted.copied().unwrap_or(turn);
        let (Some(face), Some(&start)) = (placed.face(index), placed.face_starts().get(index))
        else {
            return Err(std::fmt::Error);
        };
        let material = materials.get(piece.finish(index));
        if material != last_material {
            last_material = material;
            writeln!(text, "usemtl {}", material.map_or("", String::as_str))?;
        }
        positions.clear();
        let place = |&point: &u32| placed.points().get(point as usize);
        positions.extend(face.iter().filter_map(place));
        let flat = face_normal(&positions);
        numbers.clear();
        for corner in (start as usize..).take(face.len()) {
            let curved = curved.as_ref().and_then(|all| all.get(corner));
            let rounded = curved
                .unwrap_or(&flat)
                .map(|value| (value * 1e4).round() as i32);
            let next = known.normals.len() + 1;
            let number = *known.normals.entry(rounded).or_insert(next);
            if number == next {
                let [x, y, z] = rounded.map(|value| f64::from(value) / 1e4);
                writeln!(text, "vn {x} {y} {z}")?;
            }
            numbers.push(number);
        }
        places.clear();
        for place in piece.mesh.uvs_of(index) {
            let next = known.places.len() + 1;
            let bits = place.map(f32::to_bits);
            let number = *known.places.entry(bits).or_insert(next);
            if number == next {
                let [u, v] = place;
                writeln!(text, "vt {u} {v}")?;
            }
            places.push(number);
        }
        let surface = surfaces.get(index).copied().unwrap_or(0);
        if surface != last_surface {
            last_surface = surface;
            match surface {
                0 => writeln!(text, "s off")?,
                surface => writeln!(text, "s {surface}")?,
            }
        }
        text.push('f');
        for (corner, (&point, normal)) in face.iter().zip(&numbers).enumerate() {
            write!(text, " {}/", first_point + point as usize)?;
            if let Some(place) = places.get(corner) {
                write!(text, "{place}")?;
            }
            write!(text, "/{normal}")?;
        }
        text.push('\n');
    }
    Ok(count)
}

/// Some programs read a name only up to the first space and would join "Leg 1" and "Leg 2". `#`
/// starts a comment and `\` continues a line.
pub(super) fn safe_name(name: &str) -> String {
    let is_unsafe = |letter: char| {
        letter.is_whitespace() || letter.is_control() || matches!(letter, '#' | '\\')
    };
    let safe = name.trim().replace(is_unsafe, "_");
    if safe.is_empty() { "_".into() } else { safe }
}

/// Names without faces are no objects, but keeping millions of them would eat the memory.
const MAX_NAMES: usize = 10 * MAX_OBJECTS;

/// Which names apply from a face on.
struct Section {
    first_face: usize,
    /// Counts the `o` lines: two objects may have the same name.
    object: Option<usize>,
    group: Option<usize>,
}

#[derive(Default)]
struct Contents<'a> {
    points: Vec<[f32; 3]>,
    /// Face `f` owns the corners `starts[f]..starts[f + 1]`.
    starts: Vec<u32>,
    corners: Vec<u32>,
    /// For every corner the number of its normal, counted from 1; 0 if there is none.
    corner_normals: Vec<u32>,
    normals: Vec<Vec3>,
    /// The same for places in a picture. Ends at the last corner that has one.
    corner_places: Vec<u32>,
    places: Vec<[f32; 2]>,
    /// For every face the number of the curved surface that it belongs to; 0 if it is flat.
    surfaces: Vec<u32>,
    /// For every face the number of its material, counted from 1; 0 if there is none.
    painted: Vec<u32>,
    sections: Vec<Section>,
    objects: Vec<&'a [u8]>,
    /// A group may be left and entered again, so equal names mean the same one.
    groups: Vec<&'a [u8]>,
    materials: Vec<&'a [u8]>,
    /// Of the points, which may have some behind their place. Ends at the last one that has any.
    colors: Vec<Option<[f32; 3]>>,
    loose_parts: usize,
    curves: usize,
}

fn read(bytes: &[u8], draft: &mut Draft) -> Result<(), ImportError> {
    // Text never contains zero bytes.
    if bytes.get(..512).unwrap_or(bytes).contains(&0) {
        return Err(ImportError::WrongFormat);
    }
    let contents = parse(bytes, draft)?;
    draft.lose(Loss::LooseParts, contents.loose_parts);
    draft.lose(Loss::Curves, contents.curves);

    let colors = contents.point_colors();
    let mut library = Library::read(draft.companions);
    // Which material of the draft each one of the file is, as soon as a face has it.
    let mut materials = vec![None; contents.materials.len()];
    let mut paint = |draft: &mut Draft, face: usize| {
        let number = contents
            .painted
            .get(face)
            .map_or(0, |&number| number as usize);
        let number = number.checked_sub(1)?;
        let name = contents.materials.get(number)?;
        let known: &mut Option<Option<u32>> = materials.get_mut(number)?;
        *known.get_or_insert_with(|| library.take(&String::from_utf8_lossy(name), draft))
    };

    // Where each file point is in the mesh under construction, and which mesh that was.
    let mut own = vec![(usize::MAX, 0_u32); contents.points.len()];
    let mut face_corners = Vec::new();
    for (number, (name, runs)) in contents.split().into_iter().enumerate() {
        let mut builder = MeshBuilder::default();
        for index in runs.into_iter().flatten() {
            let damaged = ImportError::Damaged {
                part: FilePart::Face,
                index,
            };
            face_corners.clear();
            for &corner in contents.face(index) {
                let position = contents.points.get(corner as usize);
                let known = own.get_mut(corner as usize);
                let (Some(&position), Some(known)) = (position, known) else {
                    return Err(damaged);
                };
                if known.0 != number {
                    // Points that share a spot stay apart: OBJ can say which ones belong together.
                    *known = (number, builder.point(position));
                }
                face_corners.push(known.1);
            }
            builder.paint(paint(draft, index));
            builder.surface = contents.surfaces.get(index).copied().unwrap_or(0);
            builder.normals.clear();
            if builder.surface != 0 && !contents.normals.is_empty() {
                builder.normals.extend(contents.normals_of(index));
            }
            builder.places.clear();
            builder.places.extend(contents.places_of(index));
            builder.colors.clear();
            if !colors.is_empty() {
                let color = |&point: &u32| colors.get(point as usize).copied().flatten();
                builder
                    .colors
                    .extend(contents.face(index).iter().map(color));
            }
            builder.face(&face_corners);
        }
        draft.add_standing(&String::from_utf8_lossy(name), builder)?;
    }
    Ok(())
}

fn parse<'a>(bytes: &'a [u8], draft: &mut Draft) -> Result<Contents<'a>, ImportError> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut contents = Contents {
        starts: vec![0],
        ..Contents::default()
    };
    let mut group_numbers: BTreeMap<&[u8], usize> = BTreeMap::new();
    let mut material_numbers: BTreeMap<&[u8], u32> = BTreeMap::new();
    let mut material = 0;
    let (mut object, mut group) = (None, None);
    let mut surface = 0;
    // A line that ends with a backslash goes on in the next one; only long faces do that.
    let mut is_continued = false;
    let mut place = 0;

    for (index, line) in bytes.split(|&byte| byte == b'\n').enumerate() {
        draft.tell(index, place, bytes.len());
        place += line.len() + 1;
        let bad_line = || ImportError::bad_line(bytes, index + 1);
        let line = line.trim_ascii();
        let (line, continues) = match line.strip_suffix(b"\\") {
            Some(line) => (line, true),
            None => (line, false),
        };
        let mut words = line
            .split(u8::is_ascii_whitespace)
            .filter(|word| !word.is_empty())
            .take_while(|word| !word.starts_with(b"#"));
        let keyword = if is_continued {
            &b"f"[..]
        } else {
            words.next().unwrap_or_default()
        };
        let name = line.get(keyword.len()..).unwrap_or_default().trim_ascii();
        match keyword {
            b"v" => {
                let position = [words.next(), words.next(), words.next()].map(parse_number);
                let [Some(x), Some(y), Some(z)] = position else {
                    return Err(bad_line());
                };
                // One more number is a weight, three or four are a colour.
                let color = [words.next(), words.next(), words.next()].map(parse_number);
                if let [Some(red), Some(green), Some(blue)] = color {
                    contents.colors.resize(contents.points.len(), None);
                    contents.colors.push(Some([red, green, blue]));
                }
                contents.points.push([x, y, z]);
                Draft::check_point_count(contents.points.len())?;
            }
            b"vn" => {
                let normal = [words.next(), words.next(), words.next()].map(parse_number);
                let normal = match normal {
                    [Some(x), Some(y), Some(z)] => Vec3::new(x, y, z).try_normalize(),
                    _ => None,
                };
                contents.normals.push(normal.unwrap_or(NO_NORMAL));
            }
            b"vt" => {
                // The second number may be missing, a third one is for solid patterns.
                let [u, v] = [words.next(), words.next().or(Some(&b"0"[..]))].map(parse_number);
                let place = u.zip(v).map_or(NO_PLACE, |(u, v)| [u, v]);
                contents.places.push(place);
                Draft::check_point_count(contents.places.len())?;
            }
            b"f" => {
                let start = contents.starts.last().copied().unwrap_or(0) as usize;
                for word in words {
                    let point = resolve(word, contents.points.len()).ok_or_else(bad_line)?;
                    if let Some(place @ 1..) = resolve_extra(word, 1, contents.places.len()) {
                        contents.corner_places.resize(contents.corners.len(), 0);
                        contents.corner_places.push(place);
                    }
                    contents.corners.push(point);
                    let normal = resolve_extra(word, 2, contents.normals.len());
                    contents.corner_normals.push(normal.unwrap_or(0));
                    if contents.corners.len() >= start + 3 {
                        draft.take_triangles(1)?;
                    }
                }
                if !continues && contents.corners.len() >= start + 3 {
                    contents.starts.push(contents.corners.len() as u32);
                    contents.surfaces.push(surface);
                    contents.painted.push(material);
                } else if !continues {
                    contents.corners.truncate(start);
                    contents.corner_normals.truncate(start);
                    contents.corner_places.truncate(start);
                    draft.lose(Loss::BrokenFaces, 1);
                }
                is_continued = continues;
            }
            b"o" => {
                object = Some(contents.objects.len());
                contents.objects.push(name);
                contents.begin_section(object, group)?;
            }
            b"g" => {
                let next = contents.groups.len();
                let number = *group_numbers.entry(name).or_insert(next);
                if number == next {
                    contents.groups.push(name);
                }
                group = Some(number);
                contents.begin_section(object, group)?;
            }
            b"s" => {
                // `off`, or a number; 0 means the same as `off`.
                let number = words.next().and_then(|word| std::str::from_utf8(word).ok());
                surface = number.and_then(|word| word.parse().ok()).unwrap_or(0);
            }
            b"usemtl" => {
                let next = contents.materials.len() as u32 + 1;
                let known = material_numbers.get(name).copied();
                material = known.unwrap_or(0);
                if known.is_none() && contents.materials.len() < MAX_NAMES {
                    material_numbers.insert(name, next);
                    contents.materials.push(name);
                    material = next;
                }
            }
            b"l" | b"p" => contents.loose_parts += 1,
            b"curv" | b"curv2" | b"surf" => contents.curves += 1,
            // Whatever other programs add.
            _ => {}
        }
    }
    if is_continued {
        return Err(ImportError::Incomplete { bytes: bytes.len() });
    }
    Ok(contents)
}

/// The number of a point, counted from 0, from `7`, `7/1`, `7//3`, `7/1/3` or `-1`.
/// Points may be listed after the faces that use them, so too large numbers show up later.
fn resolve(word: &[u8], point_count: usize) -> Option<u32> {
    let number = word.split(|&byte| byte == b'/').next()?;
    let number: i64 = std::str::from_utf8(number).ok()?.parse().ok()?;
    let index = match number {
        1.. => number - 1,
        0 => return None,
        _ => number.checked_add(point_count as i64)?,
    };
    u32::try_from(index).ok()
}

/// What stands behind the number of a point: `7/1/3` has 1 for its place in a picture (part 1) and 3
/// for its normal (part 2), and each may be missing or count backwards. Counted from 1. Whatever makes
/// no sense counts as missing: it only says how the surface looks.
fn resolve_extra(word: &[u8], part: usize, count: usize) -> Option<u32> {
    let number = word.split(|&byte| byte == b'/').nth(part)?;
    let number: i64 = std::str::from_utf8(number).ok()?.parse().ok()?;
    let number = match number {
        0.. => number,
        _ => number.checked_add(count as i64 + 1)?,
    };
    u32::try_from(number).ok()
}

impl<'a> Contents<'a> {
    fn begin_section(
        &mut self,
        object: Option<usize>,
        group: Option<usize>,
    ) -> Result<(), ImportError> {
        if self.objects.len().max(self.groups.len()) > MAX_NAMES {
            return Err(ImportError::TooManyObjects { max: MAX_OBJECTS });
        }
        let first_face = self.starts.len() - 1;
        self.sections.pop_if(|last| last.first_face == first_face);
        self.sections.push(Section {
            first_face,
            object,
            group,
        });
        Ok(())
    }

    fn face(&self, index: usize) -> &[u32] {
        self.of_face(&self.corners, index)
    }

    /// Nothing if they say nothing.
    fn point_colors(&self) -> Vec<Option<Color>> {
        if self.colors.iter().flatten().next().is_none() {
            return vec![];
        }
        // Most of them write numbers from 0 to 1, and a few from 0 to 255.
        let is_large = |color: &[f32; 3]| color.iter().any(|&part| part > 1.0);
        let most = match self.colors.iter().flatten().any(is_large) {
            true => 255.0,
            false => 1.0,
        };
        // Some programs write white for all points, whatever the materials are. Any other colour
        // was meant, also if it is the same everywhere.
        let mut known = self.colors.iter().flatten();
        if !self.materials.is_empty() && known.all(|color| color == &[most as f32; 3]) {
            return vec![];
        }
        let shown = |color: [f32; 3]| from_shown(color.map(|part| f64::from(part) / most));
        let colors = self.colors.iter();
        colors.map(|color| color.map(shown)).collect()
    }

    fn normals_of(&self, index: usize) -> impl Iterator<Item = Vec3> {
        let numbers = self.of_face(&self.corner_normals, index).iter();
        numbers.map(|&number| {
            let normal = self.normals.get((number as usize).wrapping_sub(1));
            normal.copied().unwrap_or(NO_NORMAL)
        })
    }

    fn places_of(&self, index: usize) -> impl Iterator<Item = [f32; 2]> {
        let numbers = self.of_face(&self.corner_places, index).iter();
        numbers.map(|&number| {
            let place = self.places.get((number as usize).wrapping_sub(1));
            place.copied().unwrap_or(NO_PLACE)
        })
    }

    fn of_face<'b>(&self, of_corners: &'b [u32], index: usize) -> &'b [u32] {
        let range = self.starts.get(index).zip(self.starts.get(index + 1));
        range
            .and_then(|(&start, &end)| of_corners.get(start as usize..end as usize))
            .unwrap_or_default()
    }

    /// Name and faces of every object. Groups only count in files without objects: programs that
    /// write both use groups for parts of an object.
    fn split(&self) -> Vec<(&'a [u8], Vec<Range<usize>>)> {
        let names = if self.objects.is_empty() {
            &self.groups
        } else {
            &self.objects
        };
        let mut parts: Vec<(&[u8], Vec<Range<usize>>)> = vec![(b"", Vec::new())];
        parts.extend(names.iter().map(|&name| (name, Vec::new())));

        let face_count = self.starts.len() - 1;
        let first = self.sections.first().map_or(face_count, |s| s.first_face);
        if let Some((_, runs)) = parts.first_mut() {
            runs.push(0..first);
        }
        let ends = self.sections.iter().skip(1).map(|s| s.first_face);
        for (section, end) in self.sections.iter().zip(ends.chain([face_count])) {
            let number = if self.objects.is_empty() {
                section.group
            } else {
                section.object
            };
            // 0 is for faces that come before the first name.
            if let Some((_, runs)) = parts.get_mut(number.map_or(0, |number| number + 1)) {
                runs.push(section.first_face..end);
            }
        }
        // Lines like `o Camera` name nothing that has faces.
        parts.retain(|(_, runs)| runs.iter().any(|run| !run.is_empty()));
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{export_options, flag, import_options, open, short_names};
    use super::super::{companions, import};
    use super::*;
    use crate::document::{Document, ObjectInfo};
    use crate::edit::Topology;
    use crate::mesh::{Look, MeshData};
    use crate::shapes::Shape;
    use crate::transform::Transform;
    use crate::unwrap::{Laid, Layout};

    fn read_infos(text: &str) -> Vec<ObjectInfo> {
        open(text.as_bytes(), "obj").0.object_infos().unwrap()
    }

    fn losses(text: &str) -> Vec<(&'static str, u32)> {
        short_names(&open(text.as_bytes(), "obj").1)
    }

    fn refusal(text: &str) -> CoreError {
        import(text.as_bytes(), &import_options("obj")).unwrap_err()
    }

    const SQUARE: &str = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\n";

    #[test]
    fn the_text_keeps_polygons_names_and_shared_points() {
        let mut document = Document::default();
        let id = document.add_mesh_object("a", flag(), Transform::at([1.0, 0.0, 0.0]));
        let mut options = export_options("obj");
        options.names.insert(id, " Bayrak #1\\\n".into());
        let text = String::from_utf8(document.export(&options).unwrap()).unwrap();
        // Y is up and the nose, which looks to the front, points to +Z.
        let expected = "# Made with Polyfinch
o Bayrak__1_
v 1 0 0
v 1 3 0
v 2.5 3 0
v 2.5 2 0
v 1.25 2 0
v 1 3 0.5
s off
vn 0 0 1
f 1//1 5//1 4//1 3//1 2//1
vn 1 0 0
f 1//2 2//2 6//2
";
        assert_eq!(text, expected);
    }

    /// A roof with a slight bend, and a wall that hangs down from one of its sides.
    const ROOF: &str =
        "v 0 0 0\nv 1 0.2 0\nv 2 0 0\nv 0 0 1\nv 1 0.2 1\nv 2 0 1\nv 2 -1 0\nv 2 -1 1\n";

    #[test]
    fn numbered_surfaces_are_smooth_and_end_where_the_next_one_begins() {
        let read = |lines: &str| {
            let document = open(format!("{ROOF}{lines}").as_bytes(), "obj").0;
            let id = document.object_ids().next().unwrap();
            crate::mesh::MeshData::clone(document.mesh_of(id).unwrap())
        };
        let (left, right, wall) = ("f 1 4 5 2\n", "f 2 5 6 3\n", "f 3 6 8 7\n");
        let one = read(&format!("s 1\n{left}{right}s off\n{wall}"));
        let smooth: Vec<_> = (0..3).map(|face| one.is_smooth(face)).collect();
        assert_eq!(smooth, [true, true, false]);
        assert!(one.edge_marks().is_empty());
        // The ridge is hardly bent, but the file says that two surfaces meet there. The angle at
        // the wall is sharp anyway.
        let two = read(&format!("s 1\n{left}s 2\n{right}{wall}"));
        assert!((0..3).all(|face| two.is_smooth(face)));
        let place = |point: u32| two.points()[point as usize][2];
        let marked: Vec<_> = two.edge_looks().collect();
        let [([a, b], Look::Sharp)] = marked[..] else {
            panic!("only the ridge is marked");
        };
        assert!(place(a) > 1.1 && place(b) > 1.1);
        for flat in ["", "s 0\n", "s off\n", "s\n", "s x\n"] {
            let mesh = read(&format!("{flat}{left}{right}{wall}"));
            assert!(!mesh.has_smooth_faces(), "{flat}");
        }

        // There and back again.
        let mut document = Document::default();
        document.add_mesh_object("a", two.clone(), Transform::default());
        let text = document.export(&export_options("obj")).unwrap();
        let text = String::from_utf8(text).unwrap();
        let surfaces: Vec<_> = text.lines().filter(|line| line.starts_with("s ")).collect();
        assert_eq!(surfaces, ["s off", "s 1", "s 2", "s 3"]);
        let back = open(text.as_bytes(), "obj").0;
        let id = back.object_ids().next().unwrap();
        assert_eq!(back.mesh_of(id).unwrap().edge_looks().count(), 1);
        assert!((0..3).all(|face| back.mesh_of(id).unwrap().is_smooth(face)));
    }

    fn read_mesh(text: &str) -> MeshData {
        let document = open(text.as_bytes(), "obj").0;
        let id = document.object_ids().next().unwrap();
        MeshData::clone(document.mesh_of(id).unwrap())
    }

    /// How many edges have the look.
    fn count(mesh: &MeshData, look: Look) -> usize {
        mesh.edges_that_look(look).count()
    }

    #[test]
    fn normals_say_which_edges_are_sharp() {
        let normals = "vn 0 1 0\nvn 1 0 0\n vn 0.5 0.5 0.7\n";
        let read = |left: &str, right: &str, wall: &str| {
            read_mesh(&format!("{ROOF}{normals}s 1\n{left}\n{right}\n{wall}\n"))
        };
        let wall = "f 3//2 6//2 8//2 7//2";
        // The same ones on both sides of the ridge, and others at the wall, which is sharp anyway.
        let round = read("f 1//1 4//1 5//1 2//1", "f 2//1 5//1 6//1 3//1", wall);
        assert!((0..3).all(|face| round.is_smooth(face)) && round.edge_marks().is_empty());
        // Different ones at the ridge, or only at one of its ends: a crease that runs out.
        for right in ["f 2//3 5//3 6//1 3//1", "f 2//3 5//1 6//1 3//1"] {
            let creased = read("f 1//1 4//1 5//1 2//1", right, wall);
            assert_eq!(count(&creased, Look::Sharp), 1, "{right}");
            assert_eq!(count(&creased, Look::Soft), 0, "{right}");
        }
        // The light goes on around the corner to the wall.
        let soft = read(
            "f 1//1 4//1 5//1 2//1",
            "f 2//1 5//1 6//3 3//3",
            "f 3//3 6//3 8//2 7//2",
        );
        assert_eq!(
            (count(&soft, Look::Soft), count(&soft, Look::Sharp)),
            (1, 0)
        );

        // Some programs write every corner's normal again, or count from the end of the list.
        let again = "vn 0 1 0\nvn 0.00001 1 0\n";
        let text =
            format!("{ROOF}{again}s 1\nf 1//1 4//1 5//1 2//1\nf 2/9/-1 5/9/-1 6/9/-1 3/9/-1\n");
        assert!(read_mesh(&text).edge_marks().is_empty());
        // Normals that are missing or make no sense say nothing, and are no reason to refuse.
        for normal in [
            "",
            "/",
            "//",
            "//9",
            "//-9",
            "//0",
            "//x",
            "//2",
            "//99999999999",
        ] {
            let text = format!(
                "{ROOF}vn 0 1 0\nvn 0 x\ns 1\nf 1//1 4//1 5//1 2//1\nf 2{normal} 5{normal} 6 3\n"
            );
            let mesh = read_mesh(&text);
            assert!(
                mesh.is_smooth(0) && mesh.edge_marks().is_empty(),
                "{normal}"
            );
        }
        // Nothing curved, whatever the normals say.
        let text = format!("{ROOF}{normals}f 1//1 4//1 5//1 2//1\nf 2//1 5//1 6//1 3//1\n");
        assert!(!read_mesh(&text).has_smooth_faces());
    }

    #[test]
    fn marks_come_back_from_the_file() {
        let column = Shape::Cylinder {
            radius: 0.5,
            height: 1.0,
            segments: 12,
        };
        let column = column.mesh().unwrap();
        // One crease down the wall: the surface goes on around the other side, so it is still one
        // and only the normals tell. The rims may be round.
        let topology = Topology::of(&column);
        let place = |point: u32| column.points()[point as usize];
        let marked = |looks: &[(bool, Look)]| {
            let mut upright = 0;
            let mut all = vec![];
            for &[a, b] in topology.edges() {
                let is_rim = place(a)[2] == place(b)[2];
                upright += usize::from(!is_rim);
                let look = looks.iter().find(|&&(of_rim, _)| of_rim == is_rim);
                all.extend(
                    look.filter(|_| is_rim || upright == 1)
                        .map(|it| ([a, b], it.1)),
                );
            }
            let smooth = vec![true; column.face_count()];
            let mesh = column.clone().with_smooth(smooth).unwrap();
            mesh.with_edge_looks(all).unwrap()
        };
        for (looks, sharp, soft) in [
            (&[][..], 0, 0),
            (&[(false, Look::Sharp)], 1, 0),
            (&[(true, Look::Soft)], 0, 24),
            // Over the round rims the light goes around both ends of the crease. Nobody can see
            // it, and nothing in the file tells of it.
            (&[(true, Look::Soft), (false, Look::Sharp)], 0, 24),
        ] {
            let mesh = marked(looks);
            let mut document = Document::default();
            let mut place = Transform::at([1.0, 2.0, 3.0]);
            place.scale = [1.0, 1.2, 0.5];
            document.add_mesh_object("a", mesh, place);
            let text = document.export(&export_options("obj")).unwrap();
            let back = read_mesh(&String::from_utf8(text).unwrap());
            let found = (count(&back, Look::Sharp), count(&back, Look::Soft));
            assert_eq!(found, (sharp, soft), "{looks:?}");
        }
    }

    #[test]
    fn places_in_a_picture_go_through_the_file() {
        let uvs: Vec<_> = (0..8).map(|corner| [corner as f32 / 8.0, 0.1]).collect();
        let mesh = flag().with_uvs(uvs.clone()).unwrap();
        let mut document = Document::default();
        for name in ["a", "b"] {
            document.add_mesh_object(name, mesh.clone(), Transform::at([1.0, 0.0, 0.0]));
        }
        let text = String::from_utf8(document.export(&export_options("obj")).unwrap()).unwrap();
        // The second one has the same places.
        assert_eq!(text.matches("\nvt ").count(), 8);
        assert!(
            text.contains("\nvt 0.5 0.1\nf 1/1/1 5/2/1 4/3/1 3/4/1 2/5/1\n"),
            "{text}"
        );
        assert_eq!(read_mesh(&text).uvs(), uvs);
    }

    #[test]
    fn places_may_be_missing_or_make_no_sense() {
        let places = "vt 0.5\nvt 1 0.25 0\nvt x 1\nvt 1 1\n";
        let uvs = |face: &str| {
            let mesh = read_mesh(&format!("{SQUARE}{places}f {face}\n"));
            mesh.uvs().to_vec()
        };
        assert_eq!(uvs("1/1 2/2 3/-1"), [[0.5, 0.0], [1.0, 0.25], [1.0, 1.0]]);
        assert!(uvs("1 2 3").is_empty());
        assert!(uvs("1/9 2/x 3//").is_empty());
        // Without all of them the face is seen straight on: here from the front, in metres.
        let guessed = uvs("1/1 2/3 3/4");
        assert_eq!(guessed.len(), 3);
        let [a, b, c] = [0, 1, 2].map(|corner| guessed[corner]);
        assert_eq!([b[0] - a[0], c[1] - b[1]], [1.0, 1.0]);
    }

    /// A picture may be repeated or mirrored: files count in pictures, not in metres.
    #[test]
    fn whatever_the_places_are_somebody_has_laid_them_out_for_one_picture() {
        for places in ["0 0", "-1 -1"] {
            let text = format!("{SQUARE}vt {places}\nvt 2 0\nvt 2 2\nf 1/1 2/2 3/3\n");
            let laid = Laid {
                layout: Layout::Square,
                by_hand: true,
            };
            assert_eq!(read_mesh(&text).laid(), Some(laid), "{places}");
        }
        let without = read_mesh(&format!("{SQUARE}f 1 2 3\n"));
        assert_eq!(without.laid(), None);
    }

    #[test]
    fn all_ways_to_write_a_face_mean_the_same() {
        for face in [
            "f 1 2 3 4",
            "f 1/1 2/2 3/3 4/4",
            "f 1//1 2//1 3//1 4//1",
            "f 1/1/1 2/2/1 3/3/1 4/4/1",
            "f -4 -3 -2 -1",
            "f\t1  2 3 4   # a comment",
            "f 1 2 \\\n 3 4",
            "f 1 2 3 4\r",
        ] {
            let info = &read_infos(&format!("{SQUARE}{face}\n"))[0];
            assert_eq!((info.point_count, info.face_count), (4, 1), "{face}");
            // Lies on its back in the file and stands upright here, facing the front.
            assert_eq!(info.size, [1.0, 0.0, 1.0], "{face}");
        }
        // Faces may come before their points, and the last line may lack its end.
        let info = &read_infos(format!("f 1 2 3 4\n{SQUARE}").trim_end())[0];
        assert_eq!(info.face_count, 1);
    }

    #[test]
    fn objects_come_first_and_groups_only_without_them() {
        let names = |text: String| -> Vec<Option<String>> {
            let infos = read_infos(&text);
            infos.into_iter().map(|info| info.name.custom).collect()
        };
        let both = "o Masa\ng ayak\nf 1 2 3\ng tabla\nf 1 3 4\no Kamera\no Kase\nf 1 2 3\n";
        assert_eq!(
            names(format!("{SQUARE}{both}")),
            [Some("Masa".into()), Some("Kase".into())]
        );
        // Going back to a group continues it.
        let groups = "g a\nf 1 2 3\ng b\nf 1 3 4\ng a\nf 2 3 4\n";
        let infos = read_infos(&format!("{SQUARE}{groups}"));
        let counts: Vec<_> = infos.iter().map(|info| info.face_count).collect();
        assert_eq!(counts, [2, 1]);
        // Each object only gets the points it uses.
        assert_eq!((infos[0].point_count, infos[1].point_count), (4, 3));
        assert_eq!(
            names(format!("{SQUARE}f 1 2 3\ng rest\nf 1 3 4\n")),
            [Some("file".into()), Some("rest".into())]
        );
    }

    #[test]
    fn what_cannot_come_along_is_counted() {
        let text = format!(
            "\u{feff}mtllib a.mtl\n{SQUARE}usemtl red\nf 1 2 3 4\nusemtl blue\nusemtl red\n\
             f 1 2\nf 1 1 2\nl 1 2\np 1\ncurv 0 1 1 2\nvt 0 0\nsomething new\n"
        );
        let expected = [
            ("brokenFaces", 2),
            ("looseParts", 2),
            ("curves", 1),
            // No face has the other one.
            ("materials", 1),
        ];
        assert_eq!(losses(&text), expected);
        assert_eq!(losses("v 0 0 0 1\nv 1 0 0 1\nv 1 1 0 1\nf 1 2 3\n"), []);
    }

    #[test]
    fn points_may_have_colours() {
        let of = |colors: [&str; 4], material: &str| {
            let points = ["0 0 0", "1 0 0", "1 1 0", "0 1 0"].iter().zip(colors);
            let points: String = points
                .map(|(at, color)| format!("v {at} {color}\n"))
                .collect();
            let text = format!("{points}{material}f 1 2 3\nf 1 3 4\n");
            let (document, warnings) = open(text.as_bytes(), "obj");
            assert_eq!(
                short_names(&warnings).len(),
                usize::from(!material.is_empty())
            );
            let id = document.object_ids().next().unwrap();
            let palette = document.palette_of(id).unwrap();
            let material = palette.material(0).map(|id| document.material(id).unwrap());
            let mesh = document.mesh_of(id).unwrap();
            (material.map(|it| it.look.color.0), mesh.coats().to_vec())
        };
        let (red, blue) = ("1 0 0", "0 0 1 1");
        assert_eq!(of([red; 4], ""), (Some([255, 0, 0]), vec![]));
        let coats = vec![[0; 4], [0; 4], [0; 4], [0, 0, 255, 255]];
        assert_eq!(
            of([red, red, red, blue], ""),
            (Some([255, 0, 0]), coats.clone())
        );
        // Also if they count to 255, or if there is a material that nobody knows.
        let large = ["200 0 0", "200 0 0", "200 0 0", "0 0 255"];
        assert_eq!(of(large, ""), (Some([200, 0, 0]), coats.clone()));
        assert_eq!(of([red, red, red, blue], "usemtl a\n").1, coats);
        // The same white everywhere says nothing about a material.
        assert_eq!(of(["1 1 1"; 4], "usemtl a\n"), (None, vec![]));
        assert_eq!(of(["255 255 255"; 4], "usemtl a\n"), (None, vec![]));
        // Another colour is what somebody painted all of it with.
        assert_eq!(of([red; 4], "usemtl a\n"), (Some([255, 0, 0]), vec![]));
        // Some points without any are no reason to paint the others.
        assert_eq!(of([red, "", "0.5", red], ""), (Some([255, 0, 0]), vec![]));
    }

    /// The looks by slot, with the names, and the slot of every face of the only object.
    fn painted(text: &str, library: &str) -> (Vec<Option<(String, String)>>, Vec<u16>) {
        let mut options = import_options("obj");
        options.companions = vec![library.to_owned()];
        let imported = import(text.as_bytes(), &options).unwrap();
        assert_eq!(imported.warnings, []);
        let mut document = Document::default();
        imported.command.apply(&mut document).unwrap();
        let id = document.object_ids().next().unwrap();
        let mesh = document.mesh_of(id).unwrap();
        let palette = document.palette_of(id).unwrap();
        let slots = (0..mesh.slot_count() as u16).map(|slot| {
            let material = document.material(palette.material(slot)?).unwrap();
            let name = material.name.custom.clone().unwrap_or_default();
            Some((name, material.look.color.to_string()))
        });
        let faces = (0..mesh.face_count()).map(|face| mesh.slot(face));
        (slots.collect(), faces.collect())
    }

    #[test]
    fn faces_get_the_materials_of_the_second_file() {
        let faces = "f 1 2 3\nusemtl Mavi boya\nf 1 3 4\nusemtl _ff0000\nf 1 2 4\n\
                     usemtl Mavi boya\nf 2 3 4\n";
        let library = "newmtl _ff0000\nKd 1 0 0\nnewmtl Mavi boya\nKd 0 0 1\nnewmtl x\n";
        let (slots, of_faces) = painted(&format!("mtllib a.mtl\n{SQUARE}{faces}"), library);
        let named = |name: &str, color: &str| Some((name.to_owned(), color.to_owned()));
        // A name that only says the colour is none.
        let expected = [None, named("Mavi boya", "#0000ff"), named("", "#ff0000")];
        assert_eq!(slots, expected);
        assert_eq!(of_faces, [0, 1, 2, 1]);
        assert_eq!(companions(b"mtllib a.mtl", "obj").unwrap(), ["a.mtl"]);
        assert!(companions(b"mtllib a.mtl", "stl").unwrap().is_empty());
    }

    #[test]
    fn open_and_crowded_edges_are_welcome() {
        // Three faces at one edge, one of them the wrong way round, and two on top of each other.
        let text = format!("{SQUARE}v 0 0 1\nv 0 0 -1\nf 1 2 3 4\nf 1 2 5\nf 1 2 6\nf 1 2 6\n");
        assert_eq!(read_infos(&text)[0].face_count, 4);
        // Corners on one line enclose nothing but are allowed.
        let line = "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 0 1 0\nf 1 2 3\nf 1 2 4\n";
        assert_eq!(read_infos(line)[0].face_count, 2);
    }

    #[test]
    fn damaged_files_say_where() {
        for (line, text) in [
            (5, "v 1 2"),
            (5, "v 1 2 x"),
            (5, "v 1 nan 2"),
            (5, "v 1 2 1e39"),
            (5, "v 1,5 2 3"),
            (5, "f 1 2 0"),
            (5, "f 1 2 -5"),
            (5, "f 1 2 x"),
            (5, "f 1 2 99999999999"),
            (6, "f 1 2 3\nf 1 2 /3"),
        ] {
            let error = refusal(&format!("{SQUARE}{text}\n"));
            assert_eq!(error, ImportError::BadLine { line }.into(), "{text}");
        }
        let part = FilePart::Face;
        assert_eq!(
            refusal(&format!("{SQUARE}f 1 2 3\nf 1 2 5\n")),
            ImportError::Damaged { part, index: 1 }.into()
        );
        let cut = refusal(&format!("{SQUARE}f 1 2 \\"));
        assert!(matches!(
            refusal(&format!("{SQUARE}f 1 2 3\nv 1 0.")),
            CoreError::Import(ImportError::Incomplete { .. })
        ));
        assert!(matches!(
            cut,
            CoreError::Import(ImportError::Incomplete { .. })
        ));
    }

    #[test]
    fn files_without_faces_or_text_are_refused() {
        for text in ["", "\n\n", "hello", SQUARE, "o Kamera\n"] {
            assert_eq!(refusal(text), ImportError::Empty.into(), "{text}");
        }
        assert_eq!(refusal("PK\u{3}\u{4}\0\0"), ImportError::WrongFormat.into());
    }

    #[test]
    fn endless_lists_of_names_are_refused() {
        let error = ImportError::TooManyObjects { max: MAX_OBJECTS };
        assert_eq!(refusal(&"o\n".repeat(200_000)), error.clone().into());
        let faces = "o\nf 1 2 3\n".repeat(MAX_OBJECTS + 1);
        assert_eq!(refusal(&format!("{SQUARE}{faces}")), error.into());
    }
}
