use super::*;
use crate::command::Command;
use crate::edit::ElementKind;
use crate::examples::{PIXEL, scene};
use crate::image::ImageBytes;
use crate::material::{Color, MaterialLook};
use crate::session::Session;
use crate::shapes::Shape;
use crate::texture::{MapKind, TextureAdjustment, TextureChange};
use crate::transform::Transform;

const RUST: Color = Color([0x9c, 0x4a, 0x24]);

fn run(session: &mut Session, command: Command) {
    let name = command.name();
    let result = session.execute(command);
    assert!(result.is_ok(), "{name}: {result:?}");
}

/// Cubes with these edges.
fn cubes(edges: &[f32]) -> (Session, Vec<ObjectId>) {
    let mut document = Document::default();
    let mut ids = vec![];
    for (number, &edge) in (0_u8..).zip(edges) {
        let transform = Transform {
            position: [f32::from(number) * 10.0, 0.0, 0.0],
            scale: [edge; 3],
            ..Transform::default()
        };
        let cube = Shape::Cube { size: 1.0 }.mesh().unwrap();
        ids.push(document.add_mesh_object("a", cube, transform));
    }
    (Session::new(document), ids)
}

fn look_of(session: &Session, id: ObjectId) -> MaterialLook {
    let document = session.document();
    let material = document.object(id).unwrap().palette.materials().next();
    document.material(material.unwrap()).unwrap().look
}

/// How wide the picture on it is, in metres.
fn width_on(session: &Session, id: ObjectId) -> f32 {
    let document = session.document();
    let material = document.object(id).unwrap().palette.materials().next();
    let units = document.units_of(material.unwrap()).unwrap();
    look_of(session, id).texture.unwrap().size[0] / units
}

/// The file of rust with a picture and bumps, 40 cm wide, taken from a cube of a metre.
fn rust_file() -> Vec<u8> {
    let (mut session, ids) = cubes(&[1.0]);
    let look = MaterialLook {
        color: RUST,
        roughness: 0.9,
        ..MaterialLook::default()
    };
    let paint = |paint| Command::PaintObjects {
        objects: ids.clone(),
        paint,
    };
    run(&mut session, paint(Paint::Look(look)));
    for map in [None, Some(MapKind::Bumps)] {
        let command = Command::TextureObjects {
            objects: ids.clone(),
            data: ImageBytes::from(PIXEL),
            map,
        };
        run(&mut session, command);
    }
    let width = TextureAdjustment {
        width: Some(0.4),
        ..TextureAdjustment::default()
    };
    let change = crate::material::LookChange {
        color: Some(RUST),
        texture: Some(TextureChange::Adjust(width)),
        ..Default::default()
    };
    run(&mut session, paint(Paint::Change(change)));
    let id = session.document().materials().next().unwrap().0;
    session.saved_material(id, None).unwrap()
}

fn put_on(session: &Session, file: &[u8], objects: &[ObjectId]) -> Command {
    Command::PaintObjectsSaved {
        objects: objects.to_vec(),
        clip: session.material_in(file).unwrap(),
        name: "Pas".into(),
    }
}

#[test]
fn a_file_holds_only_the_material_and_its_pictures() {
    let document = Document::from_file(&rust_file()).unwrap();
    assert_eq!(document.objects().count(), 0);
    assert_eq!(document.materials().count(), 1);
    // The same picture twice is there once.
    assert_eq!(document.images().count(), 1);
}

#[test]
fn it_comes_into_another_project_in_one_step() {
    let file = rust_file();
    let (mut session, ids) = cubes(&[1.0, 3.0]);
    let empty = session.document().clone();
    let command = put_on(&session, &file, &ids);
    run(&mut session, command.clone());
    let document = session.document();
    assert_eq!(document.materials().count(), 1, "both have the same one");
    let (_, material) = document.materials().next().unwrap();
    assert_eq!(material.name.custom.as_deref(), Some("Pas"));
    for &id in &ids {
        let look = look_of(&session, id);
        assert_eq!((look.color, look.roughness), (RUST, 0.9));
        assert!(look.texture.unwrap().maps.bumps.is_some());
        assert!((width_on(&session, id) - 0.4).abs() < 1e-3);
    }
    let after = session.document().clone();
    session.undo().unwrap();
    assert_eq!(*session.document(), empty);
    session.redo().unwrap();
    // Once more there is nothing left to do.
    run(&mut session, command);
    assert_eq!(*session.document(), after);
}

#[test]
fn a_picture_keeps_its_real_size_but_fits_on_small_things() {
    let file = rust_file();
    let (mut session, ids) = cubes(&[8.0, 0.1]);
    let command = put_on(&session, &file, &ids);
    run(&mut session, command);
    assert!((width_on(&session, ids[0]) - 0.4).abs() < 1e-3);
    let small = width_on(&session, ids[1]);
    assert!(small <= 0.41 && small > 0.02, "{small}");
    // Kept again from there it is as large as it is there.
    let materials = session.document().materials().map(|(id, _)| id);
    for id in materials.collect::<Vec<_>>() {
        let file = session.saved_material(id, None).unwrap();
        let clip = session.material_in(&file).unwrap();
        let (_, kept) = clip.document().materials().next().unwrap();
        let width = kept.look.texture.unwrap().size[0];
        assert!([0.4, small].iter().any(|it| (it - width).abs() < 1e-3));
    }
}

#[test]
fn it_goes_with_the_last_object_unless_somebody_names_it_here() {
    let file = rust_file();
    let (mut session, ids) = cubes(&[1.0]);
    let plain = Command::PaintObjects {
        objects: ids.clone(),
        paint: Paint::Plain,
    };
    let command = put_on(&session, &file, &ids);
    run(&mut session, command.clone());
    run(&mut session, plain.clone());
    assert_eq!(session.document().materials().count(), 0);
    assert_eq!(session.document().images().count(), 0);

    run(&mut session, command);
    let material = session.document().materials().next().unwrap().0;
    let text = "Kapı".into();
    run(&mut session, Command::RenameMaterial { material, text });
    run(&mut session, plain);
    assert_eq!(session.document().materials().count(), 1);
}

#[test]
fn only_the_meant_faces_get_it() {
    let file = rust_file();
    let (mut session, ids) = cubes(&[1.0]);
    let start = Command::StartEditing {
        object: ids[0],
        kind: ElementKind::Faces,
    };
    run(&mut session, start);
    let command = Command::PaintFacesSaved {
        clip: session.material_in(&file).unwrap(),
        name: "Pas".into(),
        faces: Some(vec![2]),
    };
    run(&mut session, command);
    let document = session.document();
    let object = document.object(ids[0]).unwrap();
    let mesh = document.mesh(object.mesh).unwrap();
    let painted = |face| object.palette.material(mesh.slot(face)).is_some();
    let painted: Vec<_> = (0..mesh.face_count()).filter(|&it| painted(it)).collect();
    assert_eq!(painted, [2]);
}

#[test]
fn a_whole_project_gives_the_material_that_something_has() {
    let (mut session, ids) = cubes(&[1.0]);
    let look = |color| MaterialLook {
        color,
        ..MaterialLook::default()
    };
    let unused = Command::AddMaterial {
        text: "Blue".into(),
        look: look(Color([0, 0, 0xff])),
    };
    run(&mut session, unused);
    let paint = Command::PaintObjects {
        objects: ids,
        paint: Paint::Look(look(RUST)),
    };
    run(&mut session, paint);
    let file = session.save_copy(None).unwrap();
    let clip = session.material_in(&file).unwrap();
    let (_, material) = clip.document().materials().next().unwrap();
    assert_eq!(material.look.color, RUST);
}

#[test]
fn a_file_without_any_material_is_refused() {
    let (document, ..) = scene().unwrap();
    let mut session = Session::new(document);
    let file = session.save_copy(None).unwrap();
    let error = session.material_in(&file).unwrap_err();
    assert_eq!(error, ImportError::Empty.into());
    assert!(session.material_in(b"nothing").is_err());
}
