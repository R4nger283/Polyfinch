//! 3MF: what programs for 3D printers exchange, a ZIP archive with a text in XML. Unlike STL it
//! says the unit and can keep the names and parts of a model. Lengths are millimetres here, Z
//! points up, and the origin is the front left corner of the plate.
//!
//! Source: 3MF Core Specification 1.3, <https://3mf.io/spec/core>.
//!
//! Whatever the model consists of, only one thing is put on the plate. Programs may move things
//! around that stand there on their own, and some lay each of them on the plate by itself: the top
//! of a table would end up between its legs. So the objects become one body or, if the user wants
//! to print them in different colours, the parts of one thing.
//!
//! Of materials the format knows a name and a colour. Every triangle says which one it has. Paint
//! changes from point to point, which programs for printing do not show, and no printer has that
//! many colours: every painted triangle gets one, and those that are nearly the same become one.

use std::collections::{BTreeMap, HashMap};
use std::fmt::{self, Write};

use glam::DVec3;

use super::finish::{Finish, PLAIN_COLOR};
use super::space::{Space, Unit, UpAxis, placing, to_f32};
use super::{ExportOptions, Format, FormatOption, Model, Piece, for_each_triangle};
use crate::edit::Topology;
use crate::error::CoreError;
use crate::file::zip::ZipWriter;
use crate::material::{Color, MaterialLook};
use crate::mesh::MeshData;

pub(super) const FORMAT: Format = Format {
    id: "3mf",
    extensions: &["3mf"],
    unit: Unit::Millimetre,
    up: UpAxis::Z,
    // The file says the unit, and the standard fixes the axes.
    options: &[FormatOption::Separate],
    read: None,
    write: Some(write),
    beside: None,
    pictures: false,
};

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>
"#;

const RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="model" Target="/3D/3dmodel.model" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>
"#;

const START: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
<metadata name="Application">Polyfinch "#,
    env!("CARGO_PKG_VERSION"),
    r"</metadata>
<resources>
"
);

fn write(model: &Model, space: &Space, options: &ExportOptions) -> Result<Vec<u8>, CoreError> {
    let offset = onto_plate(&model.pieces, options.plate()?);
    let mut text = String::from(START);
    // Writing into a `String` cannot fail.
    write_model(&mut text, model, space, offset, options.separate)
        .map_err(|_| CoreError::ExportTooLarge)?;
    let parts = [
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", RELATIONSHIPS),
        ("3D/3dmodel.model", &text),
    ];
    let mut archive = ZipWriter::default();
    for (name, text) in parts {
        let added = archive.add(name, text.as_bytes(), true);
        added.map_err(|_| CoreError::ExportTooLarge)?;
    }
    archive.finish().map_err(|_| CoreError::ExportTooLarge)
}

fn write_model(
    text: &mut String,
    model: &Model,
    space: &Space,
    offset: DVec3,
    separate: bool,
) -> fmt::Result {
    let pieces = &model.pieces[..];
    let has_colors = !model.is_plain() || model.is_painted();
    let shades = Shades::of(model);
    let body = |piece: &Piece| {
        let place = placing(&piece.transform);
        let place = |point| to_f32(space.point_to_file(place(point) + offset));
        Body::of(piece, place, has_colors.then_some(&shades))
    };
    // Everything in a file has a number of its own; the objects have those from 1 on.
    let materials = pieces.len() + 2;
    if has_colors {
        write_materials(text, materials, &shades.finishes)?;
    }
    // What is put on the plate; a thing that has to be there before something refers to it.
    let whole = match pieces {
        [only] => {
            write_mesh(text, 1, Some(&only.name), &[body(only)], materials)?;
            1
        }
        // Without a name programs show that of the file.
        _ if !separate => {
            let bodies: Vec<_> = pieces.iter().map(body).collect();
            write_mesh(text, 1, None, &bodies, materials)?;
            1
        }
        _ => {
            for (id, piece) in (1..).zip(pieces) {
                write_mesh(text, id, Some(&piece.name), &[body(piece)], materials)?;
            }
            let whole = pieces.len() + 1;
            writeln!(text, "<object id=\"{whole}\" type=\"model\">\n<components>")?;
            for id in 1..whole {
                writeln!(text, "<component objectid=\"{id}\"/>")?;
            }
            writeln!(text, "</components>\n</object>")?;
            whole
        }
    };
    writeln!(text, "</resources>\n<build>\n<item objectid=\"{whole}\"/>")?;
    writeln!(text, "</build>\n</model>")
}

/// How far the model has to move so that it stands in the middle of the plate. Programs take over
/// the place from the file, and around the origin half of it would be beside the plate.
fn onto_plate(pieces: &[Piece], [width, depth, _]: [f32; 3]) -> DVec3 {
    let mut low = DVec3::INFINITY;
    let mut high = DVec3::NEG_INFINITY;
    for piece in pieces {
        let place = placing(&piece.transform);
        for &point in piece.mesh.points() {
            let point = place(point);
            (low, high) = (low.min(point), high.max(point));
        }
    }
    let middle = (low + high) / 2.0;
    let [width, depth] = [width, depth].map(f64::from);
    DVec3::new(width / 2.0 - middle.x, depth / 2.0 - middle.y, -low.z)
}

fn write_materials(text: &mut String, id: usize, finishes: &[Finish]) -> fmt::Result {
    writeln!(text, "<basematerials id=\"{id}\">")?;
    for finish in finishes {
        let name = escaped(&finish.name);
        let color = finish.color().to_string().to_uppercase();
        write!(text, "<base name=\"{name}\" displaycolor=\"{color}")?;
        if finish.transparency() > 0.0 {
            write!(
                text,
                "{:02X}",
                (255.0 * (1.0 - finish.transparency())).round() as u8
            )?;
        }
        writeln!(text, "\"/>")?;
    }
    writeln!(text, "</basematerials>")
}

/// `materials` is the number of their list, if the bodies have any.
fn write_mesh(
    text: &mut String,
    id: usize,
    name: Option<&str>,
    bodies: &[Body],
    materials: usize,
) -> fmt::Result {
    write!(text, "<object id=\"{id}\" type=\"model\"")?;
    // Where a triangle has one, the whole object needs one for those that do not say it.
    let usual = bodies.iter().find_map(|body| body.finishes.first());
    if let Some(usual) = usual {
        write!(text, " pid=\"{materials}\" pindex=\"{usual}\"")?;
    }
    if let Some(name) = name {
        write!(text, " name=\"{}\"", escaped(name))?;
    }
    writeln!(text, ">\n<mesh>\n<vertices>")?;
    for [x, y, z] in bodies.iter().flat_map(|body| &body.points) {
        // The shortest text that gives the same f32 again.
        writeln!(text, "<vertex x=\"{x}\" y=\"{y}\" z=\"{z}\"/>")?;
    }
    writeln!(text, "</vertices>\n<triangles>")?;
    let mut first = 0;
    for body in bodies {
        for (number, triangle) in body.triangles.iter().enumerate() {
            let [a, b, c] = triangle.map(|point| first + point as usize);
            write!(text, "<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"")?;
            let finish = body.finishes.get(number).filter(|&own| Some(own) != usual);
            if let Some(finish) = finish {
                write!(text, " pid=\"{materials}\" p1=\"{finish}\"")?;
            }
            writeln!(text, "/>")?;
        }
        first += body.points.len();
    }
    writeln!(text, "</triangles>\n</mesh>\n</object>")
}

/// What the triangles look like: the finishes of the model, and after them those with paint on.
struct Shades {
    finishes: Vec<Finish>,
    /// By the finish that is below the paint.
    numbers: BTreeMap<(usize, Color), usize>,
}

impl Shades {
    fn of(model: &Model) -> Self {
        let mut shades = Self {
            finishes: model.finishes.clone(),
            numbers: BTreeMap::new(),
        };
        for piece in model.pieces.iter().filter(|piece| piece.is_painted()) {
            for_each_triangle(piece.mesh, |face, triangle| {
                let below = piece.finish(face);
                let own = model.finishes.get(below);
                let Some(color) = shade(piece.mesh, triangle, own) else {
                    return;
                };
                let next = shades.finishes.len();
                if *shades.numbers.entry((below, color)).or_insert(next) == next {
                    let look = own.and_then(|own| own.look).unwrap_or_default();
                    shades.finishes.push(Finish {
                        name: color.to_string(),
                        look: Some(MaterialLook { color, ..look }),
                    });
                }
            });
        }
        shades
    }

    fn number(&self, piece: &Piece, face: usize, triangle: [u32; 3]) -> usize {
        let below = piece.finish(face);
        let color = shade(piece.mesh, triangle, self.finishes.get(below));
        let number = color.and_then(|color| self.numbers.get(&(below, color)));
        number.copied().unwrap_or(below)
    }
}

/// The colour in the middle of a triangle, in coarse steps; `None` if that is no other one than
/// without the paint.
fn shade(mesh: &MeshData, triangle: [u32; 3], below: Option<&Finish>) -> Option<Color> {
    /// From one step to the next. The last one is 255.
    const STEP: u8 = 17;

    let below = below.map_or(PLAIN_COLOR, Finish::color);
    let coarse = |color: [u8; 3]| Color(color.map(|part| (part / STEP + (part % STEP) / 9) * STEP));
    let color = coarse(mesh.color_between(triangle, below).0);
    (color != coarse(below.0)).then_some(color)
}

/// The points and triangles of one object, as they stand on the plate.
struct Body {
    points: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
    /// What each triangle looks like; empty if nothing in the file has a material.
    finishes: Vec<usize>,
}

impl Body {
    /// Programs tell by the numbers of the points which triangles hang together. Where an object
    /// has gaps between points in the same place they are closed. Otherwise the points stay as
    /// they are, or two bodies that only touch would grow together.
    fn of(piece: &Piece, place: impl Fn([f32; 3]) -> [f32; 3], shades: Option<&Shades>) -> Self {
        let mesh = piece.mesh;
        let is_closed = Topology::of(mesh).open_edge_count() == 0;
        let same = (!is_closed).then(|| first_in_place(mesh.points()));
        let mut points = vec![];
        let mut numbers = vec![None; mesh.point_count()];
        let mut number = |point: u32| {
            let point = same.as_ref().map_or(point, |same| same[point as usize]) as usize;
            // Points without a face are left out.
            *numbers[point].get_or_insert_with(|| {
                points.push(place(mesh.points()[point]));
                points.len() as u32 - 1
            })
        };
        let mut triangles = Vec::with_capacity(mesh.triangle_count());
        let mut finishes = vec![];
        for_each_triangle(mesh, |face, points| {
            let triangle = points.map(&mut number);
            let [a, b, c] = triangle;
            if a != b && b != c && c != a {
                triangles.push(triangle);
                finishes.extend(shades.map(|shades| shades.number(piece, face, points)));
            }
        });
        Self {
            points,
            triangles,
            finishes,
        }
    }
}

/// For every point the first one in the same place.
fn first_in_place(points: &[[f32; 3]]) -> Vec<u32> {
    let mut known = HashMap::with_capacity(points.len());
    let mut first = |(number, point): (u32, &[f32; 3])| {
        // Zero has two signs.
        let place = point.map(|value| (value + 0.0).to_bits());
        *known.entry(place).or_insert(number)
    };
    (0..).zip(points).map(&mut first).collect()
}

/// XML has no way to say most control characters.
fn escaped(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            '"' => safe.push_str("&quot;"),
            '\u{fffe}' | '\u{ffff}' => safe.push(' '),
            letter if letter.is_control() => safe.push(' '),
            letter => safe.push(letter),
        }
    }
    safe
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use usvg::roxmltree::{self, Node};

    use super::*;
    use crate::command::Command;
    use crate::document::{Document, ObjectId};
    use crate::file::zip::ZipReader;
    use crate::io::tests::{export_options, painted_cubes};
    use crate::mesh::MeshData;
    use crate::shapes::Shape;
    use crate::transform::Transform;

    /// Name, points in millimetres and triangles.
    type Surface = (Option<String>, Vec<DVec3>, Vec<[usize; 3]>);

    /// What a program for printers finds in the file.
    struct Plate {
        meshes: Vec<Surface>,
        /// How many things stand on the plate on their own, and how many parts those have.
        items: usize,
        parts: usize,
    }

    fn read(file: &[u8]) -> Plate {
        let archive = ZipReader::new(file).unwrap();
        let text = |name: &str| {
            let bytes = archive.read(name, usize::MAX).unwrap().into_owned();
            String::from_utf8(bytes).unwrap()
        };
        for name in ["[Content_Types].xml", "_rels/.rels"] {
            roxmltree::Document::parse(&text(name)).unwrap();
        }
        let model = text("3D/3dmodel.model");
        let model = roxmltree::Document::parse(&model).unwrap();
        let root = model.root_element();
        assert_eq!(root.attribute("unit"), Some("millimeter"));
        let all = |name: &'static str| {
            let nodes = root.descendants();
            nodes.filter(move |node| node.has_tag_name((NAMESPACE, name)))
        };
        let number = |node: Node, name| node.attribute(name).unwrap().parse::<f64>().unwrap();
        let mut known = vec![];
        let mut meshes = vec![];
        for object in all("object") {
            let within = |name: &'static str| {
                let nodes = object.descendants();
                nodes.filter(move |node| node.has_tag_name((NAMESPACE, name)))
            };
            // Only what was described before can be referred to.
            for component in within("component") {
                assert!(known.contains(&component.attribute("objectid").unwrap()));
            }
            known.push(object.attribute("id").unwrap());
            if within("mesh").next().is_none() {
                continue;
            }
            let point = |node| DVec3::from_array(["x", "y", "z"].map(|axis| number(node, axis)));
            let points: Vec<_> = within("vertex").map(point).collect();
            let corners = |node| ["v1", "v2", "v3"].map(|corner| number(node, corner) as usize);
            let triangles: Vec<_> = within("triangle").map(corners).collect();
            assert!(triangles.as_flattened().iter().all(|&at| at < points.len()));
            meshes.push((object.attribute("name").map(Into::into), points, triangles));
        }
        assert!(all("item").all(|item| known.contains(&item.attribute("objectid").unwrap())));
        Plate {
            meshes,
            items: all("item").count(),
            parts: all("component").count(),
        }
    }

    const NAMESPACE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";

    impl Plate {
        /// Every side of a triangle has exactly one other triangle beyond it, the other way round.
        fn assert_closed(&self) {
            for (name, _, triangles) in &self.meshes {
                let mut sides: HashMap<_, usize> = HashMap::new();
                for [a, b, c] in triangles {
                    for side in [(a, b), (b, c), (c, a)] {
                        *sides.entry(side).or_default() += 1;
                    }
                }
                for (&(a, b), &count) in &sides {
                    assert_eq!((count, sides.get(&(b, a))), (1, Some(&1)), "{name:?}");
                }
            }
        }

        fn volume(&self) -> f64 {
            let of = |(_, points, triangles): &(_, Vec<DVec3>, Vec<[usize; 3]>)| -> f64 {
                let parts = triangles.iter().map(|triangle| {
                    let [a, b, c] = triangle.map(|corner| points[corner]);
                    a.dot(b.cross(c)) / 6.0
                });
                parts.sum()
            };
            self.meshes.iter().map(of).sum()
        }

        fn ends(&self) -> [DVec3; 2] {
            let points = || self.meshes.iter().flat_map(|(_, points, _)| points);
            let low = points().fold(DVec3::INFINITY, |low, &point| low.min(point));
            let high = points().fold(DVec3::NEG_INFINITY, |high, &point| high.max(point));
            [low, high]
        }
    }

    fn cube(document: &mut Document, size: f32, position: [f32; 3]) -> ObjectId {
        let mesh = Shape::Cube { size }.mesh().unwrap();
        document.add_mesh_object("shape.cube", mesh, Transform::at(position))
    }

    /// A small table far from the origin: a leg that goes into the top, and one beside it.
    fn table() -> Document {
        let mut document = Document::default();
        cube(&mut document, 0.04, [1.0, 2.0, 0.51]);
        cube(&mut document, 0.02, [1.0, 2.0, 0.5]);
        cube(&mut document, 0.02, [1.05, 2.0, 0.5]);
        document
    }

    #[test]
    fn one_body_stands_in_the_middle_of_the_plate() {
        let document = table();
        let mut options = export_options("3mf");
        let plate = read(&document.export(&options).unwrap());
        assert_eq!((plate.items, plate.parts, plate.meshes.len()), (1, 0, 1));
        // The file has the better name for all of it together.
        assert_eq!(plate.meshes[0].0, None);
        plate.assert_closed();
        assert!((plate.volume() - (64_000.0 + 2.0 * 8_000.0)).abs() < 1e-2);
        let assert_ends = |plate: &Plate, low: [f64; 3], high: [f64; 3]| {
            for (end, wanted) in plate.ends().into_iter().zip([low, high]) {
                assert!(end.distance(wanted.into()) < 1e-4, "{end} {wanted:?}");
            }
        };
        assert_ends(&plate, [70.0, 90.0, 0.0], [150.0, 130.0, 50.0]);

        options.plate = Some([0.1, 0.3, 0.2]);
        let plate = read(&document.export(&options).unwrap());
        assert_ends(&plate, [10.0, 130.0, 0.0], [90.0, 170.0, 50.0]);
    }

    #[test]
    fn parts_stay_apart_and_together_when_the_user_wants_that() {
        let mut document = table();
        let ids: Vec<_> = document.object_ids().collect();
        let mut options = export_options("3mf");
        options.separate = true;
        options.names.insert(ids[0], "A <\"&\"> \u{7}b".into());
        let plate = read(&document.export(&options).unwrap());
        assert_eq!((plate.items, plate.parts, plate.meshes.len()), (1, 3, 3));
        let names = plate.meshes.iter().map(|(name, ..)| name.as_deref());
        let names: Vec<_> = names.map(Option::unwrap).collect();
        assert_eq!(
            names[..2],
            ["A <\"&\">  b", &format!("Object {}", ids[1].0)]
        );
        plate.assert_closed();
        let whole = read(&document.export(&export_options("3mf")).unwrap());
        assert_eq!(plate.ends(), whole.ends());

        // One alone needs no parts.
        let objects = ids[1..].to_vec();
        Command::DeleteObjects { objects }
            .apply(&mut document)
            .unwrap();
        let plate = read(&document.export(&options).unwrap());
        assert_eq!((plate.items, plate.parts, plate.meshes.len()), (1, 0, 1));
        assert_eq!(plate.meshes[0].0.as_deref(), Some("A <\"&\">  b"));
    }

    #[test]
    fn every_triangle_has_its_colour() {
        let document = painted_cubes();
        for separate in [false, true] {
            let mut options = export_options("3mf");
            options.separate = separate;
            let file = document.export(&options).unwrap();
            let archive = ZipReader::new(&file).unwrap();
            let bytes = archive.read("3D/3dmodel.model", usize::MAX).unwrap();
            let text = std::str::from_utf8(&bytes).unwrap();
            let model = roxmltree::Document::parse(text).unwrap();
            let all = |name: &'static str| {
                let nodes = model.descendants();
                nodes.filter(move |node| node.has_tag_name((NAMESPACE, name)))
            };
            let list = all("basematerials").next().unwrap();
            let list_id = list.attribute("id").unwrap();
            assert!(all("object").all(|object| object.attribute("id") != Some(list_id)));
            let base = |node: Node| {
                ["name", "displaycolor"].map(|it| node.attribute(it).unwrap().to_owned())
            };
            let bases: Vec<_> = all("base").map(base).collect();
            let expected = [
                ["Kırmızı", "#C81414"],
                ["Polyfinch plain", "#C8CDD6"],
                ["#1428c8", "#1428C880"],
            ];
            assert_eq!(bases, expected);

            let mut counts = [0; 3];
            for object in all("object") {
                let usual = object.attribute("pindex");
                if object
                    .descendants()
                    .any(|node| node.has_tag_name((NAMESPACE, "component")))
                {
                    assert_eq!((usual, object.attribute("pid")), (None, None));
                    continue;
                }
                assert_eq!(object.attribute("pid"), Some(list_id));
                let triangles = object.descendants();
                for triangle in triangles.filter(|node| node.has_tag_name((NAMESPACE, "triangle")))
                {
                    let own = triangle.attribute("p1");
                    assert_eq!(triangle.attribute("pid"), own.map(|_| list_id));
                    counts[own.or(usual).unwrap().parse::<usize>().unwrap()] += 1;
                }
            }
            assert_eq!(counts, [10 + 2, 2, 10]);
        }
    }

    #[test]
    fn painted_triangles_have_a_colour_of_their_own() {
        let cube = Shape::Cube { size: 1.0 }.mesh().unwrap();
        // One corner of the cube, which three faces have.
        let mut coats = vec![[0; 4]; 8];
        coats[0] = [0, 0, 255, 255];
        let mut document = Document::default();
        let cube = cube.with_coats(coats).unwrap();
        document.add_mesh_object("shape.cube", cube, Transform::default());
        let file = document.export(&export_options("3mf")).unwrap();
        let bytes = ZipReader::new(&file).unwrap();
        let bytes = bytes.read("3D/3dmodel.model", usize::MAX).unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert_eq!(text.matches("<base ").count(), 2);
        // A triangle does not say it if it has the same one as the first.
        let count = |number: u32| text.matches(&format!(" p1=\"{number}\"")).count();
        let painted = match text.contains("pindex=\"1\"") {
            true => 12 - count(0),
            false => count(1),
        };
        assert!((3..=6).contains(&painted), "{text}");
    }

    /// The numbers of the points say what hangs together.
    #[test]
    fn gaps_between_points_in_one_place_close_and_neighbours_do_not_grow_together() {
        let cube = Shape::Cube { size: 1.0 }.mesh().unwrap();
        let places = |offset: f32| {
            let moved = move |[x, y, z]: [f32; 3]| [x + offset, y + offset, z];
            cube.points().iter().map(move |&point| moved(point))
        };
        let add = |points: Vec<_>, corners: Vec<u32>| {
            let starts = (0..=corners.len() as u32 / 4).map(|face| face * 4);
            let mesh = MeshData::new(points, starts.collect(), corners).unwrap();
            let mut document = Document::default();
            document.add_mesh_object("shape.cube", mesh, Transform::default());
            read(&document.export(&export_options("3mf")).unwrap())
        };
        // Two cubes that share one upright edge.
        let corners = cube.corners().iter();
        let both = corners
            .clone()
            .copied()
            .chain(corners.map(|point| point + 8));
        let touching = add(places(0.0).chain(places(1.0)).collect(), both.collect());
        touching.assert_closed();
        assert_eq!(touching.meshes[0].1.len(), 16);

        // Every face of a cube with points of its own.
        let place = |&point: &u32| cube.points()[point as usize];
        let apart: Vec<_> = cube.corners().iter().map(place).collect();
        let numbers = (0..apart.len() as u32).collect();
        let sewn = add(apart, numbers);
        sewn.assert_closed();
        assert_eq!(sewn.meshes[0].1.len(), 8);
    }

    #[test]
    fn a_plate_has_a_size() {
        let document = table();
        for side in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            let mut options = export_options("3mf");
            options.plate = Some([0.2, side, 0.2]);
            assert!(document.export(&options).is_err(), "{side}");
        }
    }
}
