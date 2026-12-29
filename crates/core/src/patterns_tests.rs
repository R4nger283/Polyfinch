use super::*;
use crate::command::Command;
use crate::edit::{ElementKind, Elements, SelectHow};
use crate::material::{LookChange, MaterialInfo};
use crate::session::Session;
use crate::shapes::Shape;
use crate::texture::{TextureAdjustment, TextureChange};
use crate::transform::Transform;

fn run(session: &mut Session, command: Command) {
    let name = command.name();
    let result = session.execute(command);
    assert!(result.is_ok(), "{name}: {result:?}");
}

/// A cube of each of these sizes, next to each other.
fn cubes(sizes: &[f32]) -> (Session, Vec<ObjectId>) {
    let mut document = Document::default();
    let mut ids = vec![];
    for (number, &size) in (0_u8..).zip(sizes) {
        let cube = Shape::Cube { size }.mesh().unwrap();
        let transform = Transform {
            position: [f32::from(number) * 100.0, 0.0, 0.0],
            ..Transform::default()
        };
        ids.push(document.add_mesh_object("a", cube, transform));
    }
    (Session::new(document), ids)
}

fn paint(objects: &[ObjectId], pattern: Pattern) -> Command {
    Command::PaintObjects {
        objects: objects.to_vec(),
        paint: Paint::Pattern(pattern),
    }
}

fn change(objects: &[ObjectId], change: LookChange) -> Command {
    Command::PaintObjects {
        objects: objects.to_vec(),
        paint: Paint::Change(change),
    }
}

/// The only material of an object.
fn of(session: &Session, id: ObjectId) -> MaterialInfo {
    let mut materials = session.document().object(id).unwrap().palette.materials();
    let wanted = materials.next().unwrap();
    let mut infos = session.document().material_infos().into_iter();
    infos.find(|it| it.id == wanted).unwrap()
}

#[test]
fn their_pictures_can_be_read_and_are_small() {
    let mut size = 0;
    let mut colors = BTreeSet::new();
    for pattern in Pattern::ALL {
        let design = pattern.design();
        let more = [design.finish, design.glow].into_iter().flatten();
        for bytes in [design.color, design.bumps].into_iter().chain(more) {
            let image = Image::new(ImageBytes::from(bytes)).unwrap();
            assert_eq!(image.pixels(), [512, 512], "{pattern:?}");
            size += bytes.len();
        }
        assert!(
            colors.insert(design.color),
            "{pattern:?} looks like another"
        );
    }
    assert!(
        size < 1_000_000,
        "{size} bytes are too many for the program"
    );
}

#[test]
fn everything_can_be_covered_and_covered_again() {
    for pattern in Pattern::ALL {
        let (mut session, ids) = cubes(&[2.0]);
        let before = session.document().clone();
        let command = paint(&ids, pattern);
        let json = serde_json::to_string(&command).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), command);

        run(&mut session, command.clone());
        let material = of(&session, ids[0]);
        assert_eq!(material.pattern, Some(pattern));
        assert_eq!(material.look, material.look.checked().unwrap());
        let texture = material.look.texture.unwrap();
        assert_eq!(texture.size, [pattern.design().width; 2]);
        assert_eq!(texture.maps.glow.is_some(), pattern == Pattern::Neon);
        assert_eq!(material.look.glow > 0.0, pattern == Pattern::Neon);
        let painted = session.document().clone();
        run(&mut session, command);
        assert_eq!(*session.document(), painted, "once more");

        session.undo().unwrap();
        session.undo().unwrap();
        assert_eq!(*session.document(), before);
    }
}

#[test]
fn it_is_what_somebody_would_type() {
    let command = r#"{ "name": "object.setMaterial",
        "params": { "objects": [1], "paint": { "pattern": "brick" } } }"#;
    let command: Command = serde_json::from_str(command).unwrap();
    let Command::PaintObjects { paint, .. } = command else {
        panic!("another command");
    };
    assert_eq!(paint, Paint::Pattern(Pattern::Brick));
}

#[test]
fn it_is_smaller_where_not_even_one_would_be_there() {
    let sizes = [40.0, 1.0, 0.9, 0.6, 0.1, 0.001];
    let (mut session, ids) = cubes(&sizes);
    run(&mut session, paint(&ids, Pattern::Brick));
    let widths = ids
        .iter()
        .map(|&id| of(&session, id).look.texture.unwrap().size[0]);
    let widths: Vec<_> = widths.collect();
    assert_eq!(widths[..4], [1.0, 1.0, 0.5, 0.5]);
    for (size, width) in sizes.into_iter().zip(&widths).skip(1) {
        let times = size / width;
        assert!((0.999..2.0).contains(&times), "{size}: {times} times");
    }
    // Things that are about as large share it.
    assert_eq!(of(&session, ids[2]).id, of(&session, ids[3]).id);
    assert_eq!(session.document().images_in_use().len(), 3);
}

/// How long one repetition is on the object, going by one edge of its first face.
fn real_width(session: &Session, id: ObjectId) -> f32 {
    let object = session.document().object(id).unwrap();
    let mesh = session.document().mesh(object.mesh).unwrap();
    let [a, b] = [0, 1].map(|corner| {
        let point = mesh.points()[mesh.face(0).unwrap()[corner] as usize];
        glam::Vec3::from(point) * glam::Vec3::from(object.transform.scale)
    });
    let [from, to] = [0, 1].map(|corner| glam::Vec2::from(mesh.uvs_of(0)[corner]));
    let size = of(session, id).look.texture.unwrap().size[0];
    size * a.distance(b) / from.distance(to)
}

#[test]
fn a_brick_is_as_long_where_the_places_are_not_in_metres() {
    let (mut session, ids) = cubes(&[1.0, 6.0]);
    run(&mut session, paint(&ids[..1], Pattern::Brick));
    assert_eq!(real_width(&session, ids[0]), 1.0);
    let larger = serde_json::json!({
        "name": "object.resize",
        "params": { "objects": &ids[..1], "factor": [8, 8, 8], "pivot": [0, 0, 0] },
    });
    run(&mut session, serde_json::from_value(larger).unwrap());
    assert_eq!(real_width(&session, ids[0]), 8.0, "it is stretched with it");
    run(&mut session, paint(&ids[..1], Pattern::Brick));
    assert_eq!(real_width(&session, ids[0]), 1.0);

    // As in a file from another program: everything beside each other from 0 to 1.
    run(
        &mut session,
        Command::UnwrapObjects {
            objects: vec![ids[1]],
            layout: Layout::Square,
        },
    );
    run(&mut session, paint(&ids[1..], Pattern::Brick));
    let width = real_width(&session, ids[1]);
    assert!((width - 1.0).abs() < 0.04, "{width}");
}

#[test]
fn about_the_same_is_the_same() {
    for units in [1.0, 0.95, 1.08, 0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(stepped(units), 1.0, "{units}");
    }
    assert_eq!(stepped(0.125), 0.125);
    assert_eq!(stepped(0.2501), stepped(0.2499));
    for units in [1e-6, 0.013, 0.3, 1.7, 39.37, 999.0, 1e6] {
        let share = f64::from(stepped(units)) / units;
        assert!((0.96..1.04).contains(&share), "{units}: {share}");
    }
    // What is far too small or too large gets something that is still possible.
    for units in [1e-300, 1e300] {
        assert!(stepped(units) > 0.0 && stepped(units).is_finite());
    }
}

/// Rougher places in the bumps show on every edge that shines, and the direction is in the colours.
#[test]
fn the_bumps_keep_all_of_their_colours() {
    for pattern in Pattern::ALL {
        let bytes = pattern.design().bumps;
        let mut at = 2;
        // The header that says how large it is, and how finely each of the three is kept.
        while bytes[at + 1] != 0xc0 {
            at += 2 + usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
        }
        assert_eq!(bytes[at + 9], 3, "{pattern:?}");
        for part in 0..3 {
            assert_eq!(bytes[at + 11 + part * 3], 0x11, "{pattern:?}");
        }
    }
}

#[test]
fn nothing_is_left_of_what_was_there() {
    let (mut session, ids) = cubes(&[2.0]);
    let gold = LookChange {
        color: Some(Color([200, 10, 10])),
        metallic: Some(1.0),
        roughness: Some(0.1),
        glow: Some(3.0),
        transparency: Some(0.5),
        ..LookChange::default()
    };
    run(&mut session, change(&ids, gold));
    run(&mut session, paint(&ids, Pattern::Fabric));
    let look = of(&session, ids[0]).look;
    let texture = look.texture;
    let expected = MaterialLook {
        color: WHITE,
        metallic: 0.0,
        roughness: 0.96,
        texture,
        ..MaterialLook::default()
    };
    assert_eq!(look, expected);
    // The first one that has no user any more is gone, with all of its pictures.
    run(&mut session, paint(&ids, Pattern::Tiles));
    assert_eq!(session.document().images_in_use().len(), 3);
    assert_eq!(session.document().material_infos().len(), 1);
}

#[test]
fn it_is_still_the_same_one_in_another_colour_and_size() {
    let (mut session, ids) = cubes(&[2.0]);
    run(&mut session, paint(&ids, Pattern::Tiles));
    let larger = TextureAdjustment {
        width: Some(1.7),
        ..TextureAdjustment::default()
    };
    let blue = LookChange {
        color: Some(Color([20, 40, 200])),
        texture: Some(TextureChange::Adjust(larger)),
        ..LookChange::default()
    };
    run(&mut session, change(&ids, blue));
    let material = of(&session, ids[0]);
    assert_eq!(material.pattern, Some(Pattern::Tiles));
    let tone = session.document().tone_of(&material.look);
    assert_eq!(tone, Color([17, 35, 174]));
    let without = LookChange {
        texture: Some(TextureChange::Remove),
        ..LookChange::default()
    };
    run(&mut session, change(&ids, without));
    assert_eq!(of(&session, ids[0]).pattern, None);
}

#[test]
fn only_the_selected_faces_get_it() {
    let (mut session, ids) = cubes(&[2.0]);
    run(
        &mut session,
        Command::StartEditing {
            object: ids[0],
            kind: ElementKind::Faces,
        },
    );
    let select = |faces: Vec<u32>| Command::SelectElements {
        elements: Elements::Faces(faces),
        how: SelectHow::Replace,
    };
    run(&mut session, select(vec![0, 1]));
    let on = |faces: Option<Vec<u32>>, pattern| Command::PaintFaces {
        paint: Paint::Pattern(pattern),
        faces,
    };
    run(&mut session, on(None, Pattern::Planks));
    run(&mut session, on(Some(vec![3]), Pattern::Concrete));
    let object = session.document().object(ids[0]).unwrap();
    let mesh = session.document().mesh(object.mesh).unwrap();
    let infos = session.document().material_infos();
    let of_face = |face| {
        let id = object.palette.material(mesh.slot(face))?;
        infos.iter().find(|it| it.id == id)?.pattern
    };
    let patterns: Vec<_> = (0..6).map(of_face).collect();
    let [wood, concrete] = [Pattern::Planks, Pattern::Concrete].map(Some);
    assert_eq!(patterns, [wood, wood, None, concrete, None, None]);
    assert!(!mesh.uvs().is_empty());
}

#[test]
fn a_thing_without_a_surface_does_no_harm() {
    assert_eq!(extent_of(std::iter::empty()), 0.0);
    assert!(fitted(1.0, 0.0) > 0.0);
    assert_eq!(fitted(2.0, f32::INFINITY), 2.0);
    assert!(fitted(2.0, f32::NAN) > 0.0);
}
