//! STL: bare triangles, for 3D printers. The format has no units, axes, names or colours;
//! programs for printing expect millimetres and Z up.
//!
//! Binary: an 80-byte header, the number of triangles, then 50 bytes for each. There is also a
//! text form, which is only read.

use std::borrow::Cow;

use glam::DVec3;

use super::draft::{Draft, MAX_OBJECTS, MeshBuilder};
use super::problem::{FilePart, ImportError};
use super::space::{Space, Unit, UpAxis, placing, to_f32, to_f64};
use super::{Format, FormatOption, Piece, for_each_face};
use crate::error::CoreError;
use crate::triangulate::triangulate;

pub(super) const FORMAT: Format = Format {
    id: "stl",
    extensions: &["stl"],
    unit: Unit::Millimetre,
    up: UpAxis::Z,
    options: &[FormatOption::Unit, FormatOption::Up],
    read: Some(read),
    write: Some(write),
};

const HEADER_SIZE: usize = 80;
const TRIANGLE_SIZE: usize = 50;
/// Must not begin with "solid", which marks the text form.
const HEADER: &[u8] = b"Binary STL made with Polyfinch";

fn write(pieces: &[Piece], space: &Space) -> Result<Vec<u8>, CoreError> {
    let count: usize = pieces.iter().map(|piece| piece.mesh.triangle_count()).sum();
    let stored_count = u32::try_from(count).map_err(|_| CoreError::ExportTooLarge)?;
    let size = TRIANGLE_SIZE.checked_mul(count);
    let mut bytes = Vec::with_capacity(size.unwrap_or(0).saturating_add(HEADER_SIZE + 4));
    bytes.extend_from_slice(HEADER);
    bytes.resize(HEADER_SIZE, 0);
    bytes.extend_from_slice(&stored_count.to_le_bytes());

    for piece in pieces {
        let place = placing(&piece.transform);
        let points = piece.mesh.points().iter();
        let points: Vec<_> = points
            .map(|&point| to_f32(space.point_to_file(place(point))))
            .collect();
        for_each_face(piece.mesh, |face, positions, face_normal| {
            // Cut the way the viewer cuts it, in the space of the object.
            triangulate(positions, face_normal.map(f64::from), |triangle| {
                let place = |corner: u32| points.get(*face.get(corner as usize)? as usize).copied();
                let corners = triangle.map(|corner| place(corner).unwrap_or_default());
                for vector in [normal(corners), corners[0], corners[1], corners[2]] {
                    for value in vector {
                        bytes.extend_from_slice(&value.to_le_bytes());
                    }
                }
                bytes.extend_from_slice(&[0; 2]);
            });
        });
    }
    Ok(bytes)
}

/// Of the triangle itself, as the format asks for. 0 for a triangle without area.
fn normal(corners: [[f32; 3]; 3]) -> [f32; 3] {
    let [a, b, c]: [DVec3; 3] = corners.map(to_f64);
    to_f32((b - a).cross(c - a).normalize_or_zero())
}

fn read(bytes: &[u8], draft: &mut Draft) -> Result<(), ImportError> {
    if is_text(bytes) {
        read_text(bytes, draft)
    } else {
        read_binary(bytes, draft)
    }
}

/// Both forms may begin with "solid", but only text gets by without zero bytes: in the binary
/// form the number of triangles would have to be above 16 million.
fn is_text(bytes: &[u8]) -> bool {
    let start = bytes.get(..512).unwrap_or(bytes);
    let word = start.trim_ascii_start().get(..5);
    word.is_some_and(|word| word.eq_ignore_ascii_case(b"solid")) && !start.contains(&0)
}

fn read_binary(bytes: &[u8], draft: &mut Draft) -> Result<(), ImportError> {
    let incomplete = ImportError::Incomplete { bytes: bytes.len() };
    let Some((count, triangles)) = bytes
        .get(HEADER_SIZE..)
        .and_then(|rest| rest.split_first_chunk::<4>())
    else {
        return Err(incomplete);
    };
    let count = u32::from_le_bytes(*count) as usize;
    if triangles.len() / TRIANGLE_SIZE < count {
        return Err(incomplete);
    }
    draft.take_triangles(count)?;

    let mut builder = MeshBuilder::default();
    let (triangles, _) = triangles.as_chunks::<TRIANGLE_SIZE>();
    for (index, triangle) in triangles.iter().take(count).enumerate() {
        draft.tell(index, index, count);
        // The normal comes first. It follows from the corners, and many files have nonsense there.
        let (numbers, _) = triangle.as_chunks::<4>();
        let mut values = numbers
            .iter()
            .skip(3)
            .map(|&bytes| f32::from_le_bytes(bytes));
        let mut corner = || -> Option<[f32; 3]> {
            let position = [values.next()?, values.next()?, values.next()?];
            position
                .iter()
                .all(|value| value.is_finite())
                .then_some(position)
        };
        let (Some(a), Some(b), Some(c)) = (corner(), corner(), corner()) else {
            let part = FilePart::Face;
            return Err(ImportError::Damaged { part, index });
        };
        let face = [a, b, c].map(|position| builder.merged_point(position));
        builder.face(&face);
    }
    draft.add_standing("", builder)
}

fn read_text(bytes: &[u8], draft: &mut Draft) -> Result<(), ImportError> {
    let mut solids: Vec<(Cow<str>, MeshBuilder)> = Vec::new();
    let mut is_open = false;
    let mut outline: Vec<u32> = Vec::new();
    let mut point_count = 0;
    let mut place = 0;
    for (index, line) in bytes.split(|&byte| byte == b'\n').enumerate() {
        draft.tell(index, place, bytes.len());
        place += line.len() + 1;
        let bad_line = || ImportError::bad_line(bytes, index + 1);
        let mut words = line
            .split(u8::is_ascii_whitespace)
            .filter(|word| !word.is_empty());
        let Some(keyword) = words.next() else {
            continue;
        };
        let keyword = keyword.to_ascii_lowercase();
        if keyword == b"solid" && !is_open {
            if solids.len() >= MAX_OBJECTS {
                return Err(ImportError::TooManyObjects { max: MAX_OBJECTS });
            }
            let name = line.trim_ascii_start().get(5..).unwrap_or_default();
            solids.push((String::from_utf8_lossy(name), MeshBuilder::default()));
            is_open = true;
            continue;
        }
        let Some((_, builder)) = solids.last_mut().filter(|_| is_open) else {
            return Err(bad_line());
        };
        match keyword.as_slice() {
            b"vertex" => {
                let position = [words.next(), words.next(), words.next()].map(parse_number);
                let [Some(x), Some(y), Some(z)] = position else {
                    return Err(bad_line());
                };
                point_count += 1;
                Draft::check_point_count(point_count)?;
                outline.push(builder.merged_point([x, y, z]));
            }
            b"outer" => outline.clear(),
            b"endloop" => {
                draft.take_triangles(outline.len().saturating_sub(2))?;
                builder.face(&outline);
                outline.clear();
            }
            b"facet" | b"endfacet" => {}
            b"endsolid" => is_open = false,
            _ => return Err(bad_line()),
        }
    }
    if is_open {
        return Err(ImportError::Incomplete { bytes: bytes.len() });
    }
    // The only one is better called after its file: programs write "ASCII" or their own name.
    let is_alone = solids.len() == 1;
    for (name, builder) in solids {
        draft.add_standing(if is_alone { "" } else { &name }, builder)?;
    }
    Ok(())
}

/// `None` also for "nan" and for numbers that are too large.
pub(super) fn parse_number(word: Option<&[u8]>) -> Option<f32> {
    let value: f32 = std::str::from_utf8(word?).ok()?.parse().ok()?;
    value.is_finite().then_some(value)
}

/// A square of two triangles that stands upright and faces the front.
#[cfg(test)]
pub(super) const SAMPLE_TEXT: &str = "solid Kare
  facet normal 0 -1 0
    outer loop
      vertex 0 0 0
      vertex 20 0 0
      vertex 20 0 1.5e1
    endloop
  endfacet
  facet normal 0 -1 0
    outer loop
      vertex 0 0 0
      vertex 20 0 15
      vertex 0 0 15
    endloop
  endfacet
endsolid Kare
";

#[cfg(test)]
mod tests {
    use super::super::problem::ImportWarning;
    use super::super::tests::{export_options, flag, import_options, open};
    use super::super::{Imported, import};
    use super::*;
    use crate::document::Document;
    use crate::shapes::Shape;
    use crate::transform::Transform;

    fn refusal(bytes: &[u8]) -> CoreError {
        import(bytes, &import_options("stl")).unwrap_err()
    }

    fn exported(shape: Shape) -> Vec<u8> {
        let mut document = Document::default();
        document.add_mesh_object("a", shape.mesh().unwrap(), Transform::default());
        document.export(&export_options("stl")).unwrap()
    }

    #[test]
    fn the_file_is_what_printers_expect() {
        let mut document = Document::default();
        document.add_mesh_object("a", flag(), Transform::at([1.0, 0.0, 0.0]));
        let bytes = document.export(&export_options("stl")).unwrap();
        assert_eq!(bytes.len(), 84 + 4 * 50);
        assert!(!bytes.starts_with(b"solid"));
        assert_eq!(bytes[80..84], 4_u32.to_le_bytes());
        let numbers: Vec<f32> = bytes[84..84 + 48]
            .chunks(4)
            .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
            .collect();
        // Millimetres, Z up, and the cloth of the flag looks to the front.
        assert_eq!(numbers[..3], [0.0, -1.0, 0.0]);
        for corner in numbers[3..].chunks(3) {
            assert!((1000.0..=2500.0).contains(&corner[0]) && corner[1] == 0.0);
            assert!((0.0..=3000.0).contains(&corner[2]));
        }
    }

    #[test]
    fn a_cube_has_8_points_again() {
        let (back, warnings) = open(&exported(Shape::Cube { size: 0.02 }), "stl");
        let info = &back.object_infos().unwrap()[0];
        assert_eq!((info.point_count, info.face_count), (8, 12));
        assert_eq!((info.size, warnings.len()), ([0.02; 3], 0));
        assert_eq!(info.transform, Transform::default());
    }

    #[test]
    fn text_is_read_too() {
        // Some programs write in capitals or with other line ends.
        for text in [
            SAMPLE_TEXT.to_owned(),
            SAMPLE_TEXT.to_uppercase(),
            SAMPLE_TEXT.replace('\n', "\r\n"),
        ] {
            let (back, warnings) = open(text.as_bytes(), "stl");
            let info = &back.object_infos().unwrap()[0];
            assert_eq!((info.point_count, info.face_count), (4, 2));
            assert_eq!(info.size, [0.02, 0.0, 0.015]);
            assert_eq!(info.transform.position, [0.01, 0.0, 0.0]);
            assert_eq!(
                (info.name.custom.as_deref(), warnings.len()),
                (Some("file"), 0)
            );
        }
        let two = SAMPLE_TEXT.to_owned() + &SAMPLE_TEXT.replace("Kare", "Kare 2");
        let infos = open(two.as_bytes(), "stl").0.object_infos().unwrap();
        let names: Vec<_> = infos
            .iter()
            .map(|info| info.name.custom.as_deref())
            .collect();
        assert_eq!(names, [Some("Kare"), Some("Kare 2")]);
    }

    #[test]
    fn a_binary_file_may_begin_with_solid_and_end_with_more() {
        let mut bytes = exported(Shape::Cube { size: 1.0 });
        bytes[..11].copy_from_slice(b"solid model");
        bytes[11..80].fill(b' ');
        bytes.extend_from_slice(b"made by somebody");
        assert_eq!(
            open(&bytes, "stl").0.object_infos().unwrap()[0].face_count,
            12
        );
    }

    #[test]
    fn useless_triangles_are_left_out_and_counted() {
        let mut bytes = exported(Shape::Cube { size: 1.0 });
        // The second corner of the first triangle moves onto the first one.
        bytes.copy_within(96..108, 108);
        // Nonsense in a normal does not matter.
        bytes[84..88].copy_from_slice(&f32::NAN.to_le_bytes());
        let (back, warnings) = open(&bytes, "stl");
        assert_eq!(back.object_infos().unwrap()[0].face_count, 11);
        let expected = ImportWarning {
            message_key: "warning.import.brokenFaces".into(),
            count: 1,
        };
        assert_eq!(warnings, [expected]);
    }

    #[test]
    fn damaged_files_say_what_is_wrong() {
        let good = exported(Shape::Cube { size: 1.0 });
        let incomplete = |bytes| CoreError::from(ImportError::Incomplete { bytes });
        assert_eq!(refusal(&[]), incomplete(0));
        assert_eq!(refusal(&good[..83]), incomplete(83));
        assert_eq!(refusal(&good[..good.len() - 1]), incomplete(good.len() - 1));

        // A huge number must not take memory before anybody notices that nothing follows.
        let mut bytes = good.clone();
        bytes[80..84].fill(255);
        assert_eq!(refusal(&bytes), incomplete(bytes.len()));
        bytes[80..84].fill(0);
        assert_eq!(refusal(&bytes), ImportError::Empty.into());

        for value in [f32::NAN, f32::INFINITY] {
            let mut bytes = good.clone();
            let third = 84 + 2 * 50 + 12;
            bytes[third..third + 4].copy_from_slice(&value.to_le_bytes());
            let part = FilePart::Face;
            assert_eq!(
                refusal(&bytes),
                ImportError::Damaged { part, index: 2 }.into()
            );
        }
    }

    #[test]
    fn damaged_text_says_where() {
        for (from, to, line) in [
            ("20 0 0", "20 0", 5),
            ("20 0 0", "20,0 0 0", 5),
            ("20 0 0", "20 nan 0", 5),
            ("20 0 0", "20 1e99 0", 5),
            ("  facet normal", "  facett normal", 2),
        ] {
            let error = refusal(SAMPLE_TEXT.replacen(from, to, 1).as_bytes());
            assert_eq!(error, ImportError::BadLine { line }.into(), "{to}");
        }
        // Cut in the middle of a word, and after a line that is fine.
        for missing in [20, 14] {
            let cut = &SAMPLE_TEXT.as_bytes()[..SAMPLE_TEXT.len() - missing];
            let bytes = cut.len();
            assert_eq!(refusal(cut), ImportError::Incomplete { bytes }.into());
        }
        assert_eq!(refusal(b"solid a\nendsolid"), ImportError::Empty.into());
        // What comes after the end belongs to nothing.
        let after = SAMPLE_TEXT.to_owned() + "vertex 1 2 3\n";
        assert_eq!(
            refusal(after.as_bytes()),
            ImportError::BadLine { line: 17 }.into()
        );
    }

    #[test]
    fn too_many_triangles_are_refused_before_they_are_read() {
        let count = 5_000_001_usize;
        let mut bytes = vec![0; 84 + 50 * count];
        bytes[80..84].copy_from_slice(&(count as u32).to_le_bytes());
        let max = count - 1;
        assert_eq!(refusal(&bytes), ImportError::TooDetailed { max }.into());
    }

    #[test]
    fn importing_twice_gives_the_same_command() {
        let bytes = exported(Shape::Icosphere {
            radius: 1.0,
            subdivisions: 3,
        });
        let read = || -> Imported { import(&bytes, &import_options("stl")).unwrap() };
        assert_eq!(read(), read());
    }
}
