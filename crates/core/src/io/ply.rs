//! PLY: the points and faces of one model, for programs that scan, measure and repair. The format
//! has no units and no axes; Blender reads it as metres with Z up.
//!
//! A header in text says which parts there are and which numbers belong to each of them, and the
//! numbers follow, as text or as bytes in either order:
//!
//! ```text
//! ply
//! format ascii 1.0
//! element vertex 3
//! property float x
//! property float y
//! property float z
//! element face 1
//! property list uchar int vertex_indices
//! end_header
//! 0 0 0
//! 1 0 0
//! 0 1 0
//! 3 0 1 2
//! ```
//!
//! Faces and points may have a colour, but nothing says how they shine.

use std::collections::HashMap;

use super::draft::{Draft, MeshBuilder};
use super::finish::{Finish, PLAIN_COLOR, from_shown};
use super::paint::color_at;
use super::problem::{FilePart, ImportError};
use super::space::{Space, Unit, UpAxis, placing, to_f32};
use super::{ExportOptions, Format, FormatOption, Model, Piece, for_each_triangle};
use crate::error::CoreError;
use crate::material::Color;

pub(super) const FORMAT: Format = Format {
    id: "ply",
    extensions: &["ply"],
    unit: Unit::Metre,
    up: UpAxis::Z,
    options: &[FormatOption::Unit, FormatOption::Up],
    read: Some(read),
    write: Some(write),
    beside: None,
    pictures: false,
};

// ---------------------------------------------------------------------------------- writing

fn write(model: &Model, space: &Space, _: &ExportOptions) -> Result<Vec<u8>, CoreError> {
    let pieces = &model.pieces;
    let is_painted = model.is_painted();
    let painted: Vec<_> = match is_painted {
        true => {
            let painted = |piece| Painted::of(piece, &model.finishes);
            pieces.iter().map(painted).collect()
        }
        false => vec![],
    };
    let colours: Vec<_> = model
        .finishes
        .iter()
        .map(|finish| finish.color().0)
        .collect();
    // Programs that read both would not know which of them is right.
    let has_colours = !model.is_plain() && !is_painted;
    let colour = "property uchar red\nproperty uchar green\nproperty uchar blue\n";
    let of_points = if is_painted { colour } else { "" };
    let of_faces = if has_colours { colour } else { "" };
    let point_count: usize = match is_painted {
        true => painted.iter().map(|it| it.points.len()).sum(),
        false => pieces.iter().map(|piece| piece.mesh.point_count()).sum(),
    };
    let triangle_count = pieces.iter().map(|piece| piece.mesh.triangle_count());
    let triangle_count: usize = triangle_count.sum();
    if i32::try_from(point_count).is_err() {
        return Err(CoreError::ExportTooLarge);
    }
    let mut bytes = format!(
        "ply\nformat binary_little_endian 1.0\ncomment Made with Polyfinch\n\
         element vertex {point_count}\n\
         property float x\nproperty float y\nproperty float z\n{of_points}\
         element face {triangle_count}\n\
         property list uchar int vertex_indices\n{of_faces}end_header\n"
    )
    .into_bytes();
    if is_painted {
        for (piece, painted) in pieces.iter().zip(&painted) {
            let place = placing(&piece.transform);
            for &(point, colour) in &painted.points {
                let point = piece.mesh.points().get(point as usize).copied();
                let point = to_f32(space.point_to_file(place(point.unwrap_or_default())));
                bytes.extend(point.iter().flat_map(|value| value.to_le_bytes()));
                bytes.extend(colour.0);
            }
        }
        let mut first = 0;
        for painted in &painted {
            for triangle in &painted.triangles {
                bytes.push(3);
                let points = triangle.iter().map(|point| first + point);
                bytes.extend(points.flat_map(u32::to_le_bytes));
            }
            first += painted.points.len() as u32;
        }
        return Ok(bytes);
    }
    for piece in pieces {
        let place = placing(&piece.transform);
        for &point in piece.mesh.points() {
            let point = to_f32(space.point_to_file(place(point)));
            bytes.extend(point.iter().flat_map(|value| value.to_le_bytes()));
        }
    }
    let mut first = 0;
    for piece in pieces {
        // Not every program knows faces with more corners, or with different numbers of them.
        for_each_triangle(piece.mesh, |face, triangle| {
            bytes.push(3);
            bytes.extend(
                triangle
                    .iter()
                    .flat_map(|point| (first + point).to_le_bytes()),
            );
            if has_colours {
                bytes.extend(colours[piece.finish(face)]);
            }
        });
        first += piece.mesh.point_count() as u32;
    }
    Ok(bytes)
}

/// One object with paint on it, or beside one that has some.
struct Painted {
    /// Which points of the mesh these are, and what they look like. Where faces of different
    /// colours meet, a point is there once for each of them.
    points: Vec<(u32, Color)>,
    triangles: Vec<[u32; 3]>,
}

impl Painted {
    fn of(piece: &Piece, finishes: &[Finish]) -> Self {
        let mut painted = Self {
            points: Vec::with_capacity(piece.mesh.point_count()),
            triangles: Vec::with_capacity(piece.mesh.triangle_count()),
        };
        let mut numbers = HashMap::new();
        for_each_triangle(piece.mesh, |face, triangle| {
            let below = finishes.get(piece.finish(face));
            let below = below.map_or(PLAIN_COLOR, Finish::color);
            painted.triangles.push(triangle.map(|point| {
                let point = (point, color_at(piece.mesh, point, below));
                *numbers.entry(point).or_insert_with(|| {
                    painted.points.push(point);
                    painted.points.len() as u32 - 1
                })
            }));
        });
        painted
    }
}

// ---------------------------------------------------------------------------------- reading

/// Real ones have a few hundred bytes.
const MAX_HEADER_SIZE: usize = 1 << 16;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Number {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Number {
    fn of(name: &str) -> Option<Self> {
        Some(match name {
            "char" | "int8" => Self::I8,
            "uchar" | "uint8" => Self::U8,
            "short" | "int16" => Self::I16,
            "ushort" | "uint16" => Self::U16,
            "int" | "int32" => Self::I32,
            "uint" | "uint32" => Self::U32,
            "float" | "float32" => Self::F32,
            "double" | "float64" => Self::F64,
            _ => return None,
        })
    }

    /// What stands for as bright as possible: the largest number, or 1 where there are fractions.
    fn brightest(self) -> f64 {
        match self {
            Self::I8 => i8::MAX.into(),
            Self::U8 => u8::MAX.into(),
            Self::I16 => i16::MAX.into(),
            Self::U16 => u16::MAX.into(),
            Self::I32 => i32::MAX.into(),
            Self::U32 => u32::MAX.into(),
            Self::F32 | Self::F64 => 1.0,
        }
    }
}

/// What a property is good for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Meaning {
    /// Of a point along X, Y or Z.
    Coordinate(usize),
    /// The points of a face.
    Corners,
    /// How much red, green or blue a point or a face has.
    Colour(usize),
    Nothing,
}

struct Property {
    meaning: Meaning,
    number: Number,
    /// A list begins with its length, a number of this type.
    length: Option<Number>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Points,
    Faces,
    Other,
}

struct Element {
    part: Part,
    count: usize,
    properties: Vec<Property>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Encoding {
    Text,
    LowestFirst,
    HighestFirst,
}

struct Header {
    encoding: Encoding,
    elements: Vec<Element>,
}

fn read(bytes: &[u8], draft: &mut Draft) -> Result<(), ImportError> {
    let (header, rest) = Header::read(bytes)?;
    let mut values = Values {
        rest,
        encoding: header.encoding,
    };
    let incomplete = || ImportError::Incomplete { bytes: bytes.len() };

    // Many programs write a point again for every colour or direction in which it is seen.
    let mut builder = MeshBuilder::default();
    let mut points = vec![];
    // Those of the points end at the last one that has any.
    let mut point_colours: Vec<Option<Color>> = vec![];
    let mut starts = vec![0];
    let mut corners: Vec<u32> = vec![];
    let mut colours: Vec<Option<Color>> = vec![];
    let mut number = 0;
    for element in &header.elements {
        // What takes no space could be there any number of times.
        if element.properties.is_empty() {
            continue;
        }
        for index in 0..element.count {
            draft.tell(number, bytes.len() - values.rest.len(), bytes.len());
            number += 1;
            let mut position = [0.0; 3];
            let mut colour = [None; 3];
            for property in &element.properties {
                let Some(length) = property.length else {
                    let value = values.next(property.number).ok_or_else(incomplete)?;
                    match property.meaning {
                        Meaning::Coordinate(axis) => position[axis] = value as f32,
                        Meaning::Colour(part) => {
                            colour[part] = Some(value / property.number.brightest());
                        }
                        _ => {}
                    }
                    continue;
                };
                let length = values.next(length).ok_or_else(incomplete)? as usize;
                let is_outline = property.meaning == Meaning::Corners;
                if is_outline {
                    draft.take_triangles(length.saturating_sub(2))?;
                }
                for _ in 0..length {
                    let value = values.next(property.number).ok_or_else(incomplete)?;
                    if is_outline {
                        // What is no number of a point becomes one that no point has.
                        let is_number = value >= 0.0 && value.fract() == 0.0;
                        corners.push(if is_number { value as u32 } else { u32::MAX });
                    }
                }
            }
            let colour = match colour {
                [Some(red), Some(green), Some(blue)] => Some(from_shown([red, green, blue])),
                _ => None,
            };
            match element.part {
                Part::Points => {
                    let damaged = ImportError::Damaged {
                        part: FilePart::Point,
                        index,
                    };
                    if !position.iter().all(|value| value.is_finite()) {
                        return Err(damaged);
                    }
                    Draft::check_point_count(points.len() + 1)?;
                    if colour.is_some() {
                        point_colours.resize(points.len(), None);
                        point_colours.push(colour);
                    }
                    points.push(builder.merged_point(position));
                }
                Part::Faces => {
                    starts.push(corners.len());
                    colours.push(colour);
                }
                Part::Other => {}
            }
        }
    }

    let mut outline = vec![];
    for (index, ends) in starts.windows(2).enumerate() {
        let part = FilePart::Face;
        let damaged = ImportError::Damaged { part, index };
        let numbers = corners.get(ends[0]..ends[1]).unwrap_or_default();
        let known = numbers.iter().map(|&number| points.get(number as usize));
        outline.clear();
        outline.extend(known.map_while(|point| point.copied()));
        if outline.len() < numbers.len() {
            return Err(damaged);
        }
        // What a face says is more exact than what its points say.
        let own = colours.get(index).copied().flatten();
        let of_point = |&number: &u32| point_colours.get(number as usize).copied().flatten();
        builder.colors.clear();
        if own.is_some() || !point_colours.is_empty() {
            let of_corner = |number| own.or_else(|| of_point(number));
            builder.colors.extend(numbers.iter().map(of_corner));
        }
        builder.face(&outline);
    }
    draft.add_standing("", builder)
}

impl Header {
    /// Also answers what follows it.
    fn read(bytes: &[u8]) -> Result<(Self, &[u8]), ImportError> {
        let mut rest = bytes;
        let mut number = 0;
        let mut line = || {
            number += 1;
            let read = bytes.len() - rest.len();
            let end = rest.iter().position(|&byte| byte == b'\n')?;
            let (line, others) = rest.split_at(end);
            rest = &others[1..];
            let text = std::str::from_utf8(line).unwrap_or("comment");
            (read < MAX_HEADER_SIZE).then_some((number, text.trim_ascii()))
        };
        if !line().is_some_and(|(_, text)| text == "ply") {
            return Err(ImportError::WrongFormat);
        }
        let mut encoding = None;
        let mut elements: Vec<Element> = vec![];
        loop {
            let (number, text) = line().ok_or(ImportError::Incomplete { bytes: bytes.len() })?;
            let bad_line = || ImportError::BadLine { line: number };
            let words: Vec<_> = text.split_ascii_whitespace().collect();
            match words[..] {
                ["end_header"] => break,
                [] | ["comment" | "obj_info", ..] => {}
                ["format", name, _] => {
                    encoding = Some(match name {
                        "ascii" => Encoding::Text,
                        "binary_little_endian" => Encoding::LowestFirst,
                        "binary_big_endian" => Encoding::HighestFirst,
                        _ => return Err(bad_line()),
                    });
                }
                ["element", name, count] => elements.push(Element {
                    part: match name {
                        "vertex" => Part::Points,
                        "face" => Part::Faces,
                        _ => Part::Other,
                    },
                    count: count.parse().map_err(|_| bad_line())?,
                    properties: vec![],
                }),
                ["property", ref kind @ .., name] => {
                    let element = elements.last_mut().ok_or_else(bad_line)?;
                    let (length, number) = match kind {
                        [number] => (None, *number),
                        ["list", length, number] => (Some(*length), *number),
                        _ => return Err(bad_line()),
                    };
                    let known = |name| Number::of(name).ok_or_else(bad_line);
                    let length = length.map(known).transpose()?;
                    let meaning = Meaning::of(element.part, name, length.is_some());
                    element.properties.push(Property {
                        meaning,
                        number: known(number)?,
                        length,
                    });
                }
                _ => return Err(bad_line()),
            }
        }
        let header = Self {
            encoding: encoding.ok_or(ImportError::WrongFormat)?,
            elements,
        };
        Ok((header, rest))
    }
}

impl Meaning {
    fn of(part: Part, name: &str, is_list: bool) -> Self {
        match (part, name, is_list) {
            (Part::Points, "x", false) => Self::Coordinate(0),
            (Part::Points, "y", false) => Self::Coordinate(1),
            (Part::Points, "z", false) => Self::Coordinate(2),
            (Part::Faces, "vertex_indices" | "vertex_index", true) => Self::Corners,
            (Part::Points | Part::Faces, "red", false) => Self::Colour(0),
            (Part::Points | Part::Faces, "green", false) => Self::Colour(1),
            (Part::Points | Part::Faces, "blue", false) => Self::Colour(2),
            _ => Self::Nothing,
        }
    }
}

struct Values<'a> {
    rest: &'a [u8],
    encoding: Encoding,
}

impl Values<'_> {
    /// `None` at the end. A word that is no number gives NaN.
    fn next(&mut self, number: Number) -> Option<f64> {
        if self.encoding == Encoding::Text {
            let word = self.rest.trim_ascii_start();
            let end = word.iter().position(u8::is_ascii_whitespace);
            let (word, rest) = word.split_at(end.unwrap_or(word.len()));
            self.rest = rest;
            let value = std::str::from_utf8(word).map(str::parse);
            return (!word.is_empty())
                .then(|| value.map_or(f64::NAN, |value| value.unwrap_or(f64::NAN)));
        }
        Some(match number {
            Number::I8 => i8::from_le_bytes(self.take()?).into(),
            Number::U8 => u8::from_le_bytes(self.take()?).into(),
            Number::I16 => i16::from_le_bytes(self.take()?).into(),
            Number::U16 => u16::from_le_bytes(self.take()?).into(),
            Number::I32 => i32::from_le_bytes(self.take()?).into(),
            Number::U32 => u32::from_le_bytes(self.take()?).into(),
            Number::F32 => f32::from_le_bytes(self.take()?).into(),
            Number::F64 => f64::from_le_bytes(self.take()?),
        })
    }

    /// Lowest first, whatever the file does.
    fn take<const SIZE: usize>(&mut self) -> Option<[u8; SIZE]> {
        let (&bytes, rest) = self.rest.split_first_chunk::<SIZE>()?;
        self.rest = rest;
        let mut bytes = bytes;
        if self.encoding == Encoding::HighestFirst {
            bytes.reverse();
        }
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::super::import;
    use super::super::tests::{export_options, flag, import_options, open, short_names};
    use super::*;
    use crate::document::Document;
    use crate::shapes::Shape;
    use crate::transform::Transform;

    /// A square and the triangle above it, as a scanner writes them: with colours, a list for every
    /// point, and something in between that nobody else knows.
    const HEADER: &str = "comment by hand\nobj_info nothing\n\
        element vertex 5\nproperty double x\nproperty uchar red\nproperty float y\n\
        property float32 z\nproperty list uchar short echoes\n\
        element camera 1\nproperty float view\nproperty list ushort double angles\n\
        element nothing 4000000000\n\
        element face 2\nproperty int8 flags\nproperty list uint8 int32 vertex_index\nend_header\n";

    /// Written by `put` as the type that the header promises.
    fn body(mut put: impl FnMut(Number, f64)) {
        let points = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 0.5, 3.0],
        ];
        for (index, [x, y, z]) in points.into_iter().enumerate() {
            put(Number::F64, x);
            put(Number::U8, 200.0);
            put(Number::F32, y);
            put(Number::F32, z);
            put(Number::U8, index as f64);
            (0..index).for_each(|echo| put(Number::I16, -300.0 * echo as f64));
        }
        put(Number::F32, 0.25);
        put(Number::U16, 2.0);
        put(Number::F64, 1.5);
        put(Number::F64, -1.5);
        for corners in [&[3, 2, 1, 0][..], &[0, 1, 4]] {
            put(Number::I8, -7.0);
            put(Number::U8, corners.len() as f64);
            corners
                .iter()
                .for_each(|&corner| put(Number::I32, corner.into()));
        }
    }

    fn file(encoding: Encoding) -> Vec<u8> {
        let name = match encoding {
            Encoding::Text => "ascii",
            Encoding::LowestFirst => "binary_little_endian",
            Encoding::HighestFirst => "binary_big_endian",
        };
        let mut bytes = format!("ply\nformat {name} 1.0\n{HEADER}").into_bytes();
        body(|number, value| match encoding {
            Encoding::Text => bytes.extend(format!("{value} ").as_bytes()),
            _ => {
                let mut lowest_first = match number {
                    Number::I8 => (value as i8).to_le_bytes().to_vec(),
                    Number::U8 => (value as u8).to_le_bytes().to_vec(),
                    Number::I16 => (value as i16).to_le_bytes().to_vec(),
                    Number::U16 => (value as u16).to_le_bytes().to_vec(),
                    Number::I32 => (value as i32).to_le_bytes().to_vec(),
                    Number::U32 => (value as u32).to_le_bytes().to_vec(),
                    Number::F32 => (value as f32).to_le_bytes().to_vec(),
                    Number::F64 => value.to_le_bytes().to_vec(),
                };
                if encoding == Encoding::HighestFirst {
                    lowest_first.reverse();
                }
                bytes.extend(lowest_first);
            }
        });
        bytes
    }

    const ENCODINGS: [Encoding; 3] = [
        Encoding::Text,
        Encoding::LowestFirst,
        Encoding::HighestFirst,
    ];

    #[test]
    fn every_encoding_gives_the_same_model() {
        for encoding in ENCODINGS {
            let (document, warnings) = open(&file(encoding), "ply");
            // Red alone is no colour.
            assert_eq!(short_names(&warnings), [], "{encoding:?}");
            let id = document.object_ids().next().unwrap();
            let mesh = document.mesh_of(id).unwrap();
            assert_eq!(mesh.point_count(), 5);
            let faces: Vec<_> = mesh.faces().collect();
            assert_eq!(faces, [&[3, 2, 1, 0][..], &[0, 1, 4]], "{encoding:?}");
            // It stands on its own base, and nothing has moved.
            assert_eq!(mesh.points()[4], [0.0, 0.0, 3.0]);
            let place = document.object(id).unwrap().transform;
            assert_eq!(place, Transform::at([1.0, 0.5, 0.0]));
        }
    }

    #[test]
    fn faces_keep_their_colours() {
        let of = |kind: &str, colours: [&str; 2]| {
            let [first, second] = colours;
            let text = format!(
                "ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\n\
                 property float z\nelement face 2\nproperty {kind} red\n\
                 property list uchar int vertex_indices\nproperty {kind} green\n\
                 property {kind} blue\nend_header\n0 0 0 1 0 0 1 1 0 0 1 0\n\
                 {} 3 0 1 2 {}\n{} 3 0 2 3 {}\n",
                &first[..first.find(' ').unwrap()],
                &first[first.find(' ').unwrap()..],
                &second[..second.find(' ').unwrap()],
                &second[second.find(' ').unwrap()..],
            );
            let (document, warnings) = open(text.as_bytes(), "ply");
            assert_eq!(warnings, []);
            let id = document.object_ids().next().unwrap();
            let palette = document.palette_of(id).unwrap();
            let mesh = document.mesh_of(id).unwrap();
            [0, 1].map(|face| {
                let material = document.material(palette.material(mesh.slot(face))?);
                Some(material.unwrap().look.color.0)
            })
        };
        let expected = [Some([255, 0, 128]), Some([0, 64, 0])];
        assert_eq!(of("uchar", ["255 0 128", "0 64 0"]), expected);
        assert_eq!(of("float", ["1 0 0.502", "0 0.251 0"]), expected);
        assert_eq!(of("ushort", ["65535 0 32896", "0 16448 0"]), expected);
        // What we write for a face without any.
        assert_eq!(of("uchar", ["200 205 214", "0 64 0"])[0], None);
        assert_eq!(of("float", ["nan 7 -1", "0 0 0"])[0], Some([0, 255, 0]));
    }

    #[test]
    fn points_keep_their_colours() {
        // Two triangles whose colours meet: the points are there twice, as scanners write them.
        let of = |points: [&str; 6]| {
            let places = ["0 0 0", "1 0 0", "1 1 0", "0 0 0", "1 1 0", "0 1 0"];
            let points = places.iter().zip(points);
            let points: String = points
                .map(|(at, color)| format!("{at} {color}\n"))
                .collect();
            let text = format!(
                "ply\nformat ascii 1.0\nelement vertex 6\nproperty float x\nproperty float y\n\
                 property float z\nproperty uchar red\nproperty uchar green\n\
                 property uchar blue\nelement face 2\n\
                 property list uchar int vertex_indices\nend_header\n{points}3 0 1 2\n3 3 4 5\n"
            );
            let (document, warnings) = open(text.as_bytes(), "ply");
            assert_eq!(warnings, []);
            let id = document.object_ids().next().unwrap();
            let mesh = document.mesh_of(id).unwrap();
            assert_eq!(mesh.point_count(), 4);
            (mesh.slot_count(), mesh.coats().to_vec())
        };
        let (red, blue) = ("200 0 0", "0 0 200");
        assert_eq!(of([red, red, red, blue, blue, blue]), (2, vec![]));
        let coats = vec![[0; 4], [0; 4], [0; 4], [0, 0, 200, 255]];
        assert_eq!(of([red, red, red, red, red, blue]), (1, coats));
    }

    #[test]
    fn half_a_file_or_a_damaged_one_is_an_error() {
        let read = |bytes: &[u8]| import(bytes, &import_options("ply")).map(drop);
        for encoding in ENCODINGS {
            let whole = file(encoding);
            // Behind the last number there is only a space.
            for end in 0..whole.len() - 2 {
                assert!(read(&whole[..end]).is_err(), "{encoding:?} {end}");
            }
        }
        let problem = |text: &str| match read(text.as_bytes()) {
            Err(CoreError::Import(problem)) => problem,
            other => panic!("{text}: {other:?}"),
        };
        let bad_line = |line| ImportError::BadLine { line };
        assert_eq!(problem("solid"), ImportError::WrongFormat);
        assert_eq!(problem("ply\nend_header\n"), ImportError::WrongFormat);
        let started = |rest: &str| format!("ply\nformat ascii 1.0\n{rest}");
        for line in [
            "format middle_endian 1.0",
            "property float x",
            "element vertex many",
            "element vertex -1",
            "element vertex 1\nproperty half x",
            "element vertex 1\nproperty list float",
            "element vertex 1\nproperty x",
            "nonsense",
        ] {
            let number = 2 + line.lines().count();
            let text = started(&format!("{line}\n"));
            assert_eq!(problem(&text), bad_line(number), "{line}");
        }

        let points = "element vertex 3\nproperty float x\nproperty float y\nproperty float z\n";
        let faces = "element face 1\nproperty list uchar int vertex_indices\nend_header\n";
        let of = |body: &str| started(&format!("{points}{faces}{body}"));
        assert!(read(of("0 0 0 1 0 0 0 1 0 3 0 1 2").as_bytes()).is_ok());
        let damaged = |part, index| ImportError::Damaged { part, index };
        for place in ["nan", "inf", "1e60", "here", "ü"] {
            let body = format!("0 0 0 1 {place} 0 0 1 0 3 0 1 2");
            assert_eq!(problem(&of(&body)), damaged(FilePart::Point, 1), "{place}");
        }
        for corner in ["3", "-1", "0.5", "4294967296", "nan", "x"] {
            let body = format!("0 0 0 1 0 0 0 1 0 3 0 1 {corner}");
            assert_eq!(problem(&of(&body)), damaged(FilePart::Face, 0), "{corner}");
        }
    }

    #[test]
    fn nothing_in_a_file_decides_how_long_it_takes() {
        let started = |rest: &str| format!("ply\nformat ascii 1.0\n{rest}end_header\n");
        let read = |text: &str| import(text.as_bytes(), &import_options("ply")).map(drop);
        // Points only, as from a scanner, and a face without points.
        let points = "element vertex 1\nproperty float x\nproperty float y\nproperty float z\n";
        let faces = "property list uint int vertex_indices\n";
        let empty = Err(CoreError::Import(ImportError::Empty));
        assert_eq!(read(&(started(points) + "0 0 0")), empty);
        assert_eq!(read(&started("element face 9999999999\n")), empty);
        assert_eq!(read(&started("")), empty);
        let many = started(&format!("{points}element face 1\n{faces}")) + "0 0 0 4000000000 0";
        assert!(matches!(
            read(&many),
            Err(CoreError::Import(ImportError::TooDetailed { .. }))
        ));
        let long = format!("ply\n{}", "comment\n".repeat(20_000));
        assert!(matches!(
            read(&long),
            Err(CoreError::Import(ImportError::Incomplete { .. }))
        ));
    }

    #[test]
    fn several_objects_become_one_list_of_faces() {
        let mut document = Document::default();
        document.add_mesh_object("flag", flag(), Transform::at([4.0, 0.0, 0.0]));
        let cube = Shape::Cube { size: 1.0 }.mesh().unwrap();
        document.add_mesh_object("shape.cube", cube, Transform::default());
        let bytes = document.export(&export_options("ply")).unwrap();
        let (back, warnings) = open(&bytes, "ply");
        assert_eq!(warnings, []);
        assert_eq!(back.object_ids().count(), 1);
        let mesh = back.mesh_of(back.object_ids().next().unwrap()).unwrap();
        // The flag has a face with five corners.
        let triangle_count = (3 + 1) + 12;
        assert_eq!(
            (mesh.point_count(), mesh.face_count()),
            (6 + 8, triangle_count)
        );
        assert_eq!(
            back.export_measures(None).unwrap().width,
            document.export_measures(None).unwrap().width
        );
    }
}
