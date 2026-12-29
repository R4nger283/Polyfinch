use super::super::ImportWarning;
use super::super::tests::{import_options, open, short_names};
use super::super::{ImportError, import};
use crate::document::Document;
use crate::error::CoreError;
use crate::mesh::MeshData;
use crate::text::tests::{ends, is_closed};

/// A picture of 960 by 480 pixels: 10 by 5 inches.
fn drawing(content: &str) -> String {
    sized("width='10in' height='5in' viewBox='0 0 960 480'", content)
}

fn sized(size: &str, content: &str) -> String {
    let names = "xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink'";
    format!("<svg {names} {size}>{content}</svg>")
}

const INCH: f64 = 0.0254;

/// Every object with where its middle is and how large it is, in inches, and its mesh.
struct Found {
    middle: [f64; 2],
    size: [f64; 3],
    /// Of the upper side, in square inches.
    area: f64,
    mesh: MeshData,
}

fn found(document: &Document) -> Vec<Found> {
    let infos = document.object_infos().unwrap();
    let look = |info: &crate::document::ObjectInfo| {
        let object = document.object(info.id).unwrap();
        let mesh = MeshData::clone(document.mesh(object.mesh).unwrap());
        assert!(is_closed(&mesh), "{info:?}");
        let [up, down] = ends(&mesh);
        assert!((up - down).abs() <= 1e-6 * up, "{up} {down}");
        let bounds = mesh.bounds().unwrap();
        assert_eq!(bounds.min[2], 0.0);
        let [x, y, z] = object.transform.position.map(|it| f64::from(it) / INCH);
        assert_eq!(z, 0.0);
        Found {
            middle: [x, y],
            size: bounds.size().map(|side| f64::from(side) / INCH),
            area: up / INCH / INCH,
            mesh,
        }
    };
    infos.iter().map(look).collect()
}

/// Nothing is left out.
fn taken(content: &str) -> Vec<Found> {
    let (document, warnings) = open(drawing(content).as_bytes(), "svg");
    assert_eq!(short_names(&warnings), []);
    found(&document)
}

/// The colour of every object.
fn colours(content: &str) -> (Vec<Option<String>>, Vec<(&'static str, u32)>) {
    let (document, warnings) = open(drawing(content).as_bytes(), "svg");
    let colour = |id| {
        let material = document.palette_of(id).unwrap().material(0)?;
        Some(document.material(material).unwrap().look.color.to_string())
    };
    let colours = document.object_ids().map(colour).collect();
    (colours, short_names(&warnings))
}

#[test]
fn objects_have_the_colours_of_the_drawing() {
    let square = |x: u32, fill: &str| format!("<rect x='{x}' width='9' height='9' {fill}/>");
    let some = |colour: &str| Some(colour.to_owned());
    let red = square(0, "fill='#d0342c'");
    assert_eq!(colours(&red), (vec![some("#d0342c")], vec![]));
    // Nobody chose this black, unless there is something else beside it.
    assert_eq!(colours(&square(0, "")), (vec![None], vec![]));
    let two = square(0, "") + &square(20, "fill='white'");
    assert_eq!(
        colours(&two),
        (vec![some("#000000"), some("#ffffff")], vec![])
    );
    let fade = "<linearGradient id='a'><stop offset='0' stop-color='#ff0000'/>\
                <stop offset='1' stop-color='#0000ff'/></linearGradient>";
    let fade = format!(
        "{fade}{}{}",
        square(0, "fill='url(#a)'"),
        square(20, "fill='#ffffff'")
    );
    let expected = vec![some("#800080"), some("#ffffff")];
    assert_eq!(colours(&fade), (expected, vec![("colours", 1)]));
}

#[test]
fn what_shines_through_makes_a_third_colour() {
    let seen = |content: &str| {
        let (colours, warnings) = colours(content);
        assert_eq!(warnings, []);
        let areas = taken(content).into_iter().map(|it| it.area.round());
        let colours = colours.into_iter().map(Option::unwrap);
        colours.zip(areas).collect::<Vec<_>>()
    };
    let all = |seen: &[(&str, f64)]| -> Vec<(String, f64)> {
        let seen = seen.iter();
        seen.map(|&(colour, area)| (colour.to_owned(), area))
            .collect()
    };
    let rect = |x: u32, fill: &str| format!("<rect x='{x}' width='192' height='96' {fill}/>");
    let red = "fill='red' fill-opacity='0.4'";
    // As on white paper.
    assert_eq!(seen(&rect(0, red)), all(&[("#ff9999", 2.0)]));
    let on_blue = rect(96, "fill='blue'") + &rect(0, red);
    assert_eq!(
        seen(&on_blue),
        all(&[("#0000ff", 1.0), ("#ff9999", 1.0), ("#660099", 1.0)])
    );
    // Twice the same is darker where both are.
    let twice = rect(0, red) + &rect(96, red);
    assert_eq!(seen(&twice), all(&[("#ff9999", 2.0), ("#ff5c5c", 1.0)]));
    // In a group they hide each other first.
    let group = rect(0, "fill='red'") + &rect(96, "fill='blue'");
    let group = format!("<g opacity='0.4'>{group}</g>");
    assert_eq!(seen(&group), all(&[("#ff9999", 1.0), ("#9999ff", 2.0)]));
    let line = "<path d='M0 48H192' stroke='black' stroke-opacity='0.4' stroke-width='96'/>";
    assert_eq!(seen(line), all(&[("#999999", 2.0)]));
    // Nobody sees this one, and nobody knows what is behind a pattern.
    let gone = "<linearGradient id='a'><stop offset='0' stop-color='red' stop-opacity='0'/>\
                <stop offset='1' stop-color='red' stop-opacity='0'/></linearGradient>";
    let gone = format!(
        "{gone}{}{}",
        rect(0, "fill='lime'"),
        rect(0, "fill='url(#a)'")
    );
    assert_eq!(seen(&gone), all(&[("#00ff00", 2.0)]));
}

fn refused(file: &str) -> ImportError {
    match import(file.as_bytes(), &import_options("svg")) {
        Err(CoreError::Import(error)) => error,
        Err(error) => panic!("{error}"),
        Ok(_) => panic!("not refused"),
    }
}

#[track_caller]
fn assert_near(a: f64, b: f64) {
    assert!(
        (a - b).abs() <= 1e-3 * b.abs().max(1.0),
        "{a} instead of {b}"
    );
}

#[test]
fn a_shape_lies_on_the_ground_as_large_as_the_file_says() {
    let all = taken(r#"<rect x="96" y="96" width="192" height="96"/>"#);
    let [one] = &all[..] else {
        panic!("{}", all.len())
    };
    for (side, right) in one.size.into_iter().zip([2.0, 1.0, 0.2]) {
        assert_near(side, right);
    }
    // Without anything around it, it lies in the middle.
    assert_near(one.middle[0], 0.0);
    assert_eq!(one.mesh.face_count(), 6);

    let ruler = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="50mm"
        viewBox="0 0 10 5"><rect width="10" height="5"/></svg>"#;
    let (document, _) = open(ruler.as_bytes(), "svg");
    let size = document.object_infos().unwrap()[0].size;
    assert_near(f64::from(size[0]) * 1000.0, 100.0);
    assert_near(f64::from(size[1]) * 1000.0, 50.0);
}

/// Pixels say nothing about the size in the world.
#[test]
fn a_drawing_for_a_screen_becomes_as_large_as_a_shape() {
    let side = |size: &str| {
        let file = sized(size, "<rect width='12' height='12'/>");
        let (document, _) = open(file.as_bytes(), "svg");
        f64::from(document.object_infos().unwrap()[0].size[0])
    };
    for size in [
        "width='24' height='12'",
        "width='24px' height='24px'",
        "viewBox='0 0 24 24'",
        "width='100%' height='100%' viewBox='0 0 24 12'",
    ] {
        assert_near(side(size), 0.5);
    }
    let real = side("width=' 48MM ' height='48mm' viewBox='0 0 24 24'");
    assert_near(real * 1000.0, 24.0);
}

#[test]
fn colours_stand_on_steps_and_belong_together() {
    let squares = |count: u32| -> String {
        let square = |it| {
            format!(
                "<rect x='{}' width='9' height='9' fill='#{it:06}'/>",
                it * 9
            )
        };
        (0..count).map(square).collect()
    };
    let (document, _) = open(drawing(&squares(3)).as_bytes(), "svg");
    let groups = document.group_infos();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].name.custom.as_deref(), Some("file"));
    assert_eq!(groups[0].name.number, 1);
    let infos = document.object_infos().unwrap();
    assert!(infos.iter().all(|info| info.group == Some(groups[0].id)));

    let height = |all: &[Found], number: usize| all[number].size[2] / all[0].size[2];
    let few = taken(&squares(3));
    assert_near(height(&few, 1), 1.25);
    assert_near(height(&few, 2), 1.5);
    // Many of them do not become a tower.
    let many = taken(&squares(50));
    assert_near(height(&many, 49), 1.98);

    let (single, _) = open(drawing(&squares(1)).as_bytes(), "svg");
    assert_eq!(single.group_infos(), []);
}

#[test]
fn up_in_the_picture_is_up_from_above() {
    let all = taken(
        r#"<path d="M0 480 L480 480 L240 0 Z"/><rect fill="red" x="864" y="0" width="96" height="96"/>"#,
    );
    // The square is at the right and at the top.
    assert_near(all[1].middle[0], 4.5);
    assert_near(all[1].middle[1], 2.0);
    // The triangle is wide at the bottom.
    let mesh = &all[0].mesh;
    let low = mesh.bounds().unwrap().min[1];
    let lowest = mesh.points().iter().filter(|at| (at[1] - low).abs() < 1e-5);
    assert_eq!(lowest.count(), 4);
}

#[test]
fn holes_stay_holes_whichever_way_the_file_says_it() {
    let ring = "M0 0H480V480H0Z M120 120H360V360H120Z";
    let turned = "M0 0H480V480H0Z M120 120V360H360V120Z";
    for file in [
        format!(r#"<path fill-rule="evenodd" d="{ring}"/>"#),
        format!(r#"<path d="{turned}"/>"#),
    ] {
        let all = taken(&file);
        assert_eq!(all.len(), 1);
        assert_near(all[0].area, 25.0 - 6.25);
    }
    // Both run the same way: nothing is left out.
    assert_near(taken(&format!(r#"<path d="{ring}"/>"#))[0].area, 25.0);
    // Something in the hole of the hole.
    let island = format!(r#"<path fill-rule="evenodd" d="{ring} M200 200H280V280H200Z"/>"#);
    assert_near(taken(&island)[0].area, 18.75 + 0.6944);
}

#[test]
fn each_colour_is_what_is_seen_of_it() {
    let all = taken(
        r##"<rect width="960" height="480"/>
        <circle cx="240" cy="240" r="96" fill="#fff"/>
        <circle cx="720" cy="240" r="96" fill="white"/>
        <rect x="816" y="0" width="144" height="480"/>"##,
    );
    let [black, white] = &all[..] else {
        panic!("{}", all.len())
    };
    let circle = std::f64::consts::PI;
    assert_near(white.area, 2.0 * circle);
    assert_near(black.area, 50.0 - 2.0 * circle);
    // Of the same colour and one on the other: they are one body without a wall between them.
    assert_near(black.size[0], 10.0);
    let flat = black.mesh.faces().filter(|face| face.len() == 4).count();
    assert_eq!(flat, black.mesh.points().len() / 2);
}

#[test]
fn what_is_covered_completely_is_not_there() {
    let all = taken(
        r#"<rect x="10" y="10" width="50" height="50" fill="red"/><rect width="96" height="96"/>"#,
    );
    assert_eq!(all.len(), 1);
    assert_near(all[0].area, 1.0);
}

#[test]
fn lines_are_as_wide_as_they_look() {
    let icon = r#"<g fill="none" stroke="black" stroke-width="48">"#;
    let line = taken(&format!(r#"{icon}<path d="M96 96H480"/></g>"#));
    assert_near(line[0].size[0], 4.0);
    assert_near(line[0].size[1], 0.5);
    // Two that cross are one body.
    let cross = taken(&format!(
        r#"{icon}<path d="M96 240H480"/><path d="M288 48V432"/></g>"#
    ));
    assert_eq!(cross.len(), 1);
    assert_near(cross[0].area, 2.0 + 2.0 - 0.25);
    let dashes = r#"stroke-dasharray="96 96" d="M0 240H480""#;
    assert_near(taken(&format!("{icon}<path {dashes}/></g>"))[0].area, 1.5);
    // An area with a line around it, half of which lies on it.
    let both = r#"<rect x="96" y="96" width="96" height="96" fill="red" stroke="blue" stroke-width="48"/>"#;
    let both = taken(both);
    assert_near(both[0].area, 0.25);
    assert_near(both[1].area, 2.25 - 0.25);
}

#[test]
fn references_styles_and_cut_outs_within_the_file_are_followed() {
    let all = taken(
        r##"<style>.big { fill: green } #gone { display: none }</style>
        <defs>
          <rect id="tile" width="96" height="96"/>
          <clipPath id="half"><rect width="480" height="480"/></clipPath>
        </defs>
        <g class="big" transform="translate(96 0) scale(2)">
          <use href="#tile"/><use xlink:href="#tile" x="96"/>
        </g>
        <rect id="gone" width="960" height="480"/>
        <rect width="960" height="480" fill="blue" opacity="0"/>
        <rect width="960" height="480" fill="blue" visibility="hidden"/>
        <g clip-path="url(#half)"><rect y="288" width="960" height="96" fill="red"/></g>"##,
    );
    let [green, red] = &all[..] else {
        panic!("{}", all.len())
    };
    assert_near(green.area, 8.0);
    assert_near(red.area, 5.0);
}

#[test]
fn a_document_type_with_short_names_is_understood() {
    let file = r#"<?xml version="1.0"?>
        <!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd" [
          <!ENTITY ns_svg "http://www.w3.org/2000/svg">
        ]>
        <svg xmlns="&ns_svg;" width="1in" height="1in"><rect width="96" height="96"/></svg>"#;
    let (document, _) = open(file.as_bytes(), "svg");
    assert_near(found(&document)[0].area, 1.0);
}

#[test]
fn says_what_was_left_out() {
    let file = drawing(
        r##"<defs><filter id="f"><feGaussianBlur stdDeviation="2"/></filter></defs>
        <rect width="96" height="96"/><text y="50">Merhaba</text><text>iki</text>
        <image href="C:/Windows/win.ini" width="9" height="9"/>
        <image href="https://example.org/a.png" width="9" height="9"/>
        <script>alert(1)</script>
        <circle r="50" cx="300" cy="200" filter="url(#f)"/>"##,
    );
    let (document, warnings): (_, Vec<ImportWarning>) = open(file.as_bytes(), "svg");
    assert_eq!(found(&document).len(), 1);
    let mut warnings = short_names(&warnings);
    warnings.sort_unstable();
    assert_eq!(
        warnings,
        [("drawingEffects", 1), ("pictures", 2), ("texts", 2)]
    );
}

#[test]
fn refuses_what_is_no_drawing() {
    assert_eq!(refused("solid ascii"), ImportError::WrongFormat);
    assert_eq!(refused("<html></html>"), ImportError::WrongFormat);
    for nothing in ["", "<path d='M0 0H9'/>", "<text y='9'>Merhaba</text>"] {
        assert_eq!(refused(&drawing(nothing)), ImportError::EmptyDrawing);
    }
    let half = drawing("<g>\n<rect width='9' height='9'/>");
    assert!(
        matches!(refused(&half), ImportError::BadLine { line: 2 }),
        "{:?}",
        refused(&half)
    );
    let cut = &half[..half.len() - 10];
    assert!(
        matches!(refused(cut), ImportError::Incomplete { .. }),
        "{:?}",
        refused(cut)
    );
}

/// Small files that would become enormous.
#[test]
fn hostile_files_are_refused_soon() {
    let start = std::time::Instant::now();
    // Each name stands for ten of the one before.
    let mut names = String::from("<!ENTITY a0 'x'>");
    for number in 1..12 {
        let ten = format!("&a{};", number - 1).repeat(10);
        names += &format!("<!ENTITY a{number} '{ten}'>");
    }
    let laughs =
        format!("<!DOCTYPE svg [{names}]><svg xmlns='http://www.w3.org/2000/svg'>&a11;</svg>");
    refused(&laughs);
    let mut uses = String::from("<g id='u0'><rect width='9' height='9'/></g>");
    for number in 1..12 {
        let ten = format!("<use href='#u{}'/>", number - 1).repeat(10);
        uses += &format!("<g id='u{number}'>{ten}</g>");
    }
    assert!(matches!(
        refused(&drawing(&uses)),
        ImportError::TooDetailed { .. }
    ));
    let deep = drawing(&("<g>".repeat(50_000) + &"</g>".repeat(50_000)));
    refused(&deep);
    // Every line crosses every other one.
    let mut star = String::from("M880 240");
    for number in 1..20_001 {
        let (x, y) = (f64::from(number) * 3.1414).sin_cos();
        star += &format!("L{} {}", 480.0 + 400.0 * y, 240.0 + 240.0 * x);
    }
    let tangle = format!("<path d='{star}'/>");
    assert!(matches!(
        refused(&drawing(&tangle)),
        ImportError::TooDetailed { .. }
    ));
    let dashes = "<path d='M0 0H1e9' stroke='red' stroke-dasharray='.001'/>";
    let _ = import(drawing(dashes).as_bytes(), &import_options("svg"));
    for wrong in ["1e38", "-1e38", "NaN", "1e999", "1e-38", "0"] {
        let line = format!("<path d='M0 0L{wrong} 5L9 {wrong}Z' stroke-width='{wrong}'/>");
        let _ = import(drawing(&line).as_bytes(), &import_options("svg"));
    }
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}

/// Paths of any kind on each other. On a coarse grid much touches and lies on the same line.
fn random_drawing(number: u64) -> String {
    let mut state = number.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut random = move |below: u32| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((state >> 33) as u32) % below
    };
    let coarse = [1, 20, 80][random(3) as usize];
    let at = |random: &mut dyn FnMut(u32) -> u32| random(960 / coarse) * coarse;
    let mut content = String::new();
    for _ in 0..=random(12) {
        let ink = ["black", "red", "#fff"][random(3) as usize];
        let rule = ["nonzero", "evenodd"][random(2) as usize];
        let mut path = format!("M{} {}", at(&mut random), at(&mut random));
        for _ in 0..random(9) {
            let count = [2, 4, 6][random(3) as usize];
            path.push([' ', 'L', 'Q', 'C'][count / 2]);
            for _ in 0..count {
                path += &format!("{} ", at(&mut random));
            }
        }
        let line = match random(3) {
            0 => format!("stroke='blue' stroke-width='{}'", at(&mut random)),
            _ => String::new(),
        };
        content += &format!("<path fill='{ink}' fill-rule='{rule}' {line} d='{path}'/>");
    }
    content
}

/// Each body is closed, and together they cover what the drawing covers. `POLYFINCH_FIRST` and
/// `POLYFINCH_RUNS` say which ones, for a longer search.
#[test]
fn random_drawings_become_sound_bodies() {
    let given = |name| std::env::var(name).ok().and_then(|it| it.parse().ok());
    let first = given("POLYFINCH_FIRST").unwrap_or(0);
    for number in first..first + given("POLYFINCH_RUNS").unwrap_or(200) {
        let content = random_drawing(number);
        let area = |content: &str| match import(drawing(content).as_bytes(), &import_options("svg"))
        {
            Ok(imported) => {
                let mut document = Document::default();
                imported.command.apply(&mut document).unwrap();
                found(&document).iter().map(|it| it.area).sum()
            }
            Err(CoreError::Import(ImportError::EmptyDrawing)) => 0.0,
            Err(error) => panic!("{number}: {error}"),
        };
        let apart: f64 = area(&content);
        let ink = |content: String, ink| content.replace(ink, "black");
        let together = area(&["red", "#fff", "blue"].into_iter().fold(content, ink));
        assert!(
            (apart - together).abs() <= 1e-3 * together,
            "{number}: {apart} {together}"
        );
    }
}

/// `POLYFINCH_SVG` is a folder: says how long its drawings take and what is wrong with them.
#[test]
#[ignore = "needs a folder with drawings"]
fn real_files() {
    let mut folders = vec![std::path::PathBuf::from(
        std::env::var("POLYFINCH_SVG").unwrap(),
    )];
    let mut times = vec![];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|it| it == "svg") {
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                let start = std::time::Instant::now();
                let read = import(&bytes, &import_options("svg"));
                let time = start.elapsed();
                let what = match read {
                    Ok(imported) => {
                        let mut document = Document::default();
                        imported.command.apply(&mut document).unwrap();
                        let all = found(&document);
                        let points: usize = all.iter().map(|it| it.mesh.point_count()).sum();
                        let warnings = short_names(&imported.warnings);
                        format!("{} objects, {points} points {warnings:?}", all.len())
                    }
                    Err(error) => format!("REFUSED {error}"),
                };
                times.push((time, format!("{what} {}", path.display())));
            }
        }
    }
    times.sort();
    let refused = times.iter().filter(|(_, what)| what.starts_with("REFUSED"));
    refused.for_each(|(_, what)| println!("{what}"));
    times
        .iter()
        .rev()
        .take(12)
        .for_each(|it| println!("{it:?}"));
    println!("{} drawings", times.len());
}
