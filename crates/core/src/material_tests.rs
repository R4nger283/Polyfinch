use std::collections::BTreeMap;

use super::*;
use crate::command::Command;
use crate::document::Object;
use crate::edit::{Combining, ElementKind, Elements, SelectHow};
use crate::file::version_for;
use crate::modifiers::Modifier;
use crate::session::Session;
use crate::shapes::Shape;
use crate::text::{Text, TextAlign};
use crate::transform::Transform;

const RED: Color = Color([255, 0, 0]);
const BLUE: Color = Color([0, 0, 255]);
const GREEN: Color = Color([0, 255, 0]);

fn look(color: Color) -> MaterialLook {
    MaterialLook {
        color,
        ..MaterialLook::default()
    }
}

fn run(session: &mut Session, command: Command) {
    let name = command.name();
    let result = session.execute(command);
    assert!(result.is_ok(), "{name}: {result:?}");
}

fn fails(session: &mut Session, command: Command) -> CoreError {
    let before = session.document().clone();
    let error = session.execute(command).unwrap_err();
    assert_eq!(*session.document(), before);
    error
}

fn cube(session: &mut Session, position: [f32; 3]) -> ObjectId {
    run(session, Command::add(Shape::Cube { size: 1.0 }, position));
    *session.document().selection().first().unwrap()
}

fn paint(session: &mut Session, id: ObjectId, paint: Paint) {
    let objects = vec![id];
    run(session, Command::PaintObjects { objects, paint });
}

fn paint_red(session: &mut Session, id: ObjectId) {
    paint(session, id, Paint::Look(look(RED)));
}

fn add_material(session: &mut Session, text: &str, color: Color) -> MaterialId {
    let (text, look) = (text.to_owned(), look(color));
    run(session, Command::AddMaterial { text, look });
    let (id, _) = session.document().materials().last().unwrap();
    id
}

/// Selects these faces of an object in editing mode.
fn select(session: &mut Session, object: ObjectId, faces: &[u32]) {
    if session.document().edit().is_none() {
        let kind = ElementKind::Faces;
        run(session, Command::StartEditing { object, kind });
    }
    let (elements, how) = (Elements::Faces(faces.to_vec()), SelectHow::Replace);
    run(session, Command::SelectElements { elements, how });
}

fn paint_selected(paint: Paint) -> Command {
    Command::PaintFaces { paint, faces: None }
}

fn paint_faces(session: &mut Session, color: Color) {
    let paint = Paint::Look(look(color));
    run(session, paint_selected(paint));
}

/// The colour of every face as it is shown.
fn colors(document: &Document, id: ObjectId) -> Vec<Option<Color>> {
    let mesh = document.mesh_of(id).unwrap();
    let palette = document.palette_of(id).unwrap();
    assert!(palette.fits(mesh));
    let material = |face| palette.material(mesh.slot(face));
    let color = |id| document.material(id).unwrap().look.color;
    (0..mesh.face_count())
        .map(|face| material(face).map(color))
        .collect()
}

/// How many faces have each colour.
fn counts(document: &Document, id: ObjectId) -> BTreeMap<Option<Color>, usize> {
    let mut counts = BTreeMap::new();
    for color in colors(document, id) {
        *counts.entry(color).or_default() += 1;
    }
    counts
}

fn names(document: &Document) -> Vec<(Option<String>, u32)> {
    let infos = document.material_infos().into_iter();
    infos
        .map(|info| (info.name.custom, info.name.number))
        .collect()
}

#[test]
fn a_look_is_easy_to_write() {
    let read = |json: &str| serde_json::from_str::<MaterialLook>(json);
    assert_eq!(read("{}").unwrap(), MaterialLook::default());
    let red = read(r##"{"color":"#FF0000","metallic":1}"##).unwrap();
    assert_eq!((red.color, red.metallic, red.roughness), (RED, 1.0, 0.5));
    let json = serde_json::to_string(&look(RED)).unwrap();
    assert_eq!(
        json,
        r##"{"color":"#ff0000","metallic":0.0,"roughness":0.5,"glow":0.0,"transparency":0.0}"##
    );
    for wrong in ["red", "#ff00", "ff0000", "#ff00000", "#+f0000", "#ğ000", ""] {
        let error = read(&format!(r#"{{"color":"{wrong}"}}"#)).unwrap_err();
        assert!(error.to_string().contains("#d0342c"), "{error}");
    }
    assert!(read(r#"{"shine":1}"#).is_err());
}

#[test]
fn impossible_looks_are_refused() {
    let plain = MaterialLook::default();
    let wrong = [
        MaterialLook {
            metallic: 1.01,
            ..plain
        },
        MaterialLook {
            roughness: -0.01,
            ..plain
        },
        MaterialLook {
            transparency: f32::NAN,
            ..plain
        },
        MaterialLook {
            glow: f32::INFINITY,
            ..plain
        },
        MaterialLook {
            glow: 100.5,
            ..plain
        },
    ];
    let mut session = Session::default();
    let id = cube(&mut session, [0.0; 3]);
    let material = add_material(&mut session, "Red", RED);
    for look in wrong {
        let (text, objects) = (String::new(), vec![id]);
        for command in [
            Command::AddMaterial { text, look },
            Command::SetMaterial { material, look },
            Command::PaintObjects {
                objects,
                paint: Paint::Look(look),
            },
        ] {
            let error = fails(&mut session, command);
            assert!(
                matches!(error, CoreError::ValueOutOfRange { .. }),
                "{error:?}"
            );
        }
    }
    let material = MaterialId(999);
    let missing = CoreError::MaterialNotFound(material);
    let objects = vec![id];
    let paint = Paint::Material(material);
    assert_eq!(
        fails(&mut session, Command::PaintObjects { objects, paint }),
        missing
    );
    assert_eq!(
        fails(&mut session, Command::RemoveMaterial { material }),
        missing
    );
}

#[test]
fn a_colour_belongs_to_those_who_have_it() {
    let mut session = Session::default();
    let [one, two] = [0.0, 2.0].map(|x| cube(&mut session, [x, 0.0, 0.0]));
    paint_red(&mut session, one);
    paint_red(&mut session, two);
    let infos = session.document().material_infos();
    assert_eq!((infos.len(), infos[0].objects), (1, 2));

    // Another colour for one of them leaves the other one as it is.
    paint(&mut session, one, Paint::Look(look(BLUE)));
    assert_eq!(colors(session.document(), one), [Some(BLUE); 6]);
    assert_eq!(colors(session.document(), two), [Some(RED); 6]);
    paint(&mut session, one, Paint::Plain);
    assert!(session.document().object(one).unwrap().palette.is_plain());
    assert_eq!(session.document().material_infos().len(), 1);

    let objects = vec![two];
    run(&mut session, Command::DeleteObjects { objects });
    assert_eq!(session.document().material_infos().len(), 0);
    session.undo().unwrap();
    assert_eq!(colors(session.document(), two), [Some(RED); 6]);
}

#[test]
fn a_material_with_a_name_stays_and_changes_everything_that_has_it() {
    let mut session = Session::default();
    let [one, two] = [0.0, 2.0].map(|x| cube(&mut session, [x, 0.0, 0.0]));
    let red = add_material(&mut session, "Red", RED);
    let other = add_material(&mut session, " Red ", GREEN);
    let expected = [(Some("Red".to_owned()), 1), (Some("Red".to_owned()), 2)];
    assert_eq!(names(session.document()), expected);
    for id in [one, two] {
        paint(&mut session, id, Paint::Material(red));
    }
    let look = look(BLUE);
    run(
        &mut session,
        Command::SetMaterial {
            material: red,
            look,
        },
    );
    for id in [one, two] {
        assert_eq!(colors(session.document(), id), [Some(BLUE); 6]);
        paint(&mut session, id, Paint::Plain);
    }
    assert_eq!(session.document().material_infos().len(), 2);

    let text = "Lamp".to_owned();
    run(
        &mut session,
        Command::RenameMaterial {
            material: other,
            text,
        },
    );
    assert_eq!(names(session.document())[1], (Some("Lamp".to_owned()), 1));
    paint(&mut session, one, Paint::Material(red));
    run(&mut session, Command::RemoveMaterial { material: red });
    assert_eq!(colors(session.document(), one), [None; 6]);
    assert_eq!(session.document().material_infos().len(), 1);
}

#[test]
fn an_object_and_a_material_can_have_the_same_name() {
    let mut session = Session::default();
    let object = cube(&mut session, [0.0; 3]);
    let text = "Lamp".to_owned();
    run(&mut session, Command::RenameObject { object, text });
    add_material(&mut session, "Lamp", RED);
    assert_eq!(names(session.document()), [(Some("Lamp".to_owned()), 1)]);
}

#[test]
fn single_faces_are_painted() {
    let mut session = Session::default();
    let id = cube(&mut session, [0.0; 3]);
    select(&mut session, id, &[1]);
    paint_faces(&mut session, RED);
    let expected = BTreeMap::from([(None, 5), (Some(RED), 1)]);
    assert_eq!(counts(session.document(), id), expected);
    let look_red = Paint::Look(look(RED));
    let again = fails(&mut session, paint_selected(look_red));
    assert_eq!(again, CoreError::NothingChanges);

    select(&mut session, id, &[2, 3]);
    paint_faces(&mut session, BLUE);
    select(&mut session, id, &[4]);
    paint_faces(&mut session, RED);
    let expected = BTreeMap::from([(None, 2), (Some(RED), 2), (Some(BLUE), 2)]);
    assert_eq!(counts(session.document(), id), expected);
    let slot_count = |session: &Session| session.document().mesh_of(id).unwrap().slot_count();
    assert_eq!(slot_count(&session), 3);

    // What no face has any more goes.
    select(&mut session, id, &[0, 1, 2, 3, 4]);
    run(&mut session, paint_selected(Paint::Plain));
    assert_eq!(slot_count(&session), 1);
    assert!(session.document().object(id).unwrap().palette.is_plain());
    assert_eq!(session.document().material_infos().len(), 0);

    // Without a selection all are meant.
    select(&mut session, id, &[]);
    paint_faces(&mut session, GREEN);
    assert_eq!(colors(session.document(), id), [Some(GREEN); 6]);
    assert_eq!(slot_count(&session), 1);
}

/// Shiny, and nothing else.
const POLISH: Paint = Paint::Change(LookChange {
    color: None,
    metallic: None,
    roughness: Some(0.1),
    glow: None,
    glow_color: None,
    transparency: None,
    texture: None,
});

fn is_shiny(document: &Document) -> bool {
    document.materials().all(|(_, it)| it.look.roughness == 0.1)
}

#[test]
fn a_face_is_painted_that_is_not_selected() {
    let mut session = Session::default();
    let id = cube(&mut session, [0.0; 3]);
    select(&mut session, id, &[1, 2]);
    let pointed_at = |face| Command::PaintFaces {
        paint: Paint::Look(look(RED)),
        faces: Some(vec![face]),
    };
    run(&mut session, pointed_at(4));
    assert_eq!(colors(session.document(), id)[4], Some(RED));
    let expected = BTreeMap::from([(None, 5), (Some(RED), 1)]);
    assert_eq!(counts(session.document(), id), expected);
    assert_eq!(fails(&mut session, pointed_at(6)), CoreError::NoSuchElement);
}

#[test]
fn what_is_not_mentioned_stays() {
    let mut session = Session::default();
    let one = cube(&mut session, [0.0; 3]);
    let two = cube(&mut session, [2.0, 0.0, 0.0]);
    paint_red(&mut session, one);
    select(&mut session, one, &[1]);
    paint_faces(&mut session, BLUE);
    run(&mut session, Command::StopEditing {});
    let painted = colors(session.document(), one);

    let both = Command::PaintObjects {
        objects: vec![one, two],
        paint: POLISH,
    };
    run(&mut session, both);
    assert_eq!(colors(session.document(), one), painted);
    let grey = MaterialLook::default().color;
    assert_eq!(colors(session.document(), two), [Some(grey); 6]);
    assert!(is_shiny(session.document()));
    // The dull ones went with the last face that had them.
    assert_eq!(session.document().material_infos().len(), 3);

    // The other way round.
    let color = Some(GREEN);
    let change = LookChange {
        color,
        ..LookChange::default()
    };
    paint(&mut session, one, Paint::Change(change));
    assert_eq!(colors(session.document(), one), [Some(GREEN); 6]);
    assert!(is_shiny(session.document()));
}

#[test]
fn a_change_that_changes_nothing_keeps_the_material() {
    let mut session = Session::default();
    let id = cube(&mut session, [0.0; 3]);
    let lamp = add_material(&mut session, "Lamp", RED);
    paint(&mut session, id, Paint::Material(lamp));
    let color = Some(RED);
    let change = LookChange {
        color,
        ..LookChange::default()
    };
    select(&mut session, id, &[1]);
    let paint = Paint::Change(change);
    let error = fails(&mut session, paint_selected(paint));
    assert_eq!(error, CoreError::NothingChanges);
    let paint = Paint::Change(LookChange {
        roughness: Some(1.5),
        ..LookChange::default()
    });
    let error = fails(&mut session, paint_selected(paint));
    assert!(matches!(error, CoreError::ValueOutOfRange { .. }));
}

#[test]
fn light_keeps_its_colour_until_it_goes_out() {
    let white = Color([255; 3]);
    let lamp = MaterialLook {
        glow: 2.0,
        glow_color: Some(white),
        ..look(RED)
    };
    let changed = |change: LookChange| {
        let look = change.of(lamp);
        (look.glow, look.glow_color)
    };
    let nothing = LookChange::default();
    assert_eq!(changed(nothing), (2.0, Some(white)));
    let shining = |glow| LookChange {
        glow: Some(glow),
        ..nothing
    };
    assert_eq!(changed(shining(1.0)), (1.0, Some(white)));
    assert_eq!(changed(shining(0.0)), (0.0, None));
    let glow_color = Some(BLUE);
    let blue = LookChange {
        glow_color,
        ..nothing
    };
    assert_eq!(changed(blue), (2.0, Some(BLUE)));
}

#[test]
fn faces_of_linked_copies_become_shiny_in_their_own_colours() {
    let mut session = Session::default();
    let one = cube(&mut session, [0.0; 3]);
    let copy = Command::DuplicateObjects {
        objects: vec![one],
        offset: [2.0, 0.0, 0.0],
        linked: true,
    };
    run(&mut session, copy);
    let two = *session.document().selection().first().unwrap();
    paint_red(&mut session, one);
    paint(&mut session, two, Paint::Look(look(BLUE)));
    select(&mut session, one, &[1, 2]);
    run(&mut session, paint_selected(POLISH));
    assert_eq!(colors(session.document(), one), [Some(RED); 6]);
    assert_eq!(colors(session.document(), two), [Some(BLUE); 6]);
    assert_eq!(session.document().material_infos().len(), 4);
    // With the rest they are of one kind again.
    select(&mut session, one, &[]);
    run(&mut session, paint_selected(POLISH));
    assert!(is_shiny(session.document()));
    let slots = |id| session.document().mesh_of(id).unwrap().slot_count();
    assert_eq!((slots(one), slots(two)), (1, 1));
}

#[test]
fn linked_copies_share_the_places_and_not_the_colours() {
    let mut session = Session::default();
    let one = cube(&mut session, [0.0; 3]);
    let (objects, offset) = (vec![one], [2.0, 0.0, 0.0]);
    let linked = true;
    let copy = Command::DuplicateObjects {
        objects,
        offset,
        linked,
    };
    run(&mut session, copy);
    let two = *session.document().selection().first().unwrap();
    paint_red(&mut session, one);
    paint(&mut session, two, Paint::Look(look(BLUE)));
    let mesh = |session: &Session, id| session.document().object(id).unwrap().mesh;
    assert_eq!(mesh(&session, one), mesh(&session, two));
    assert_eq!(colors(session.document(), two), [Some(BLUE); 6]);

    // A new colour on some faces comes to the same faces of the other one.
    select(&mut session, one, &[1]);
    paint_faces(&mut session, GREEN);
    let expected = |rest| BTreeMap::from([(Some(rest), 5), (Some(GREEN), 1)]);
    assert_eq!(counts(session.document(), one), expected(RED));
    assert_eq!(counts(session.document(), two), expected(BLUE));

    // One that stands beside it already is that of each of them.
    paint_faces(&mut session, RED);
    assert_eq!(colors(session.document(), one), [Some(RED); 6]);
    assert_eq!(colors(session.document(), two), [Some(BLUE); 6]);
    let slots = |id| session.document().mesh_of(id).unwrap().slot_count();
    assert_eq!((slots(one), slots(two)), (1, 1));

    run(&mut session, Command::StopEditing {});
    paint(&mut session, one, Paint::Plain);
    assert_eq!(colors(session.document(), two), [Some(BLUE); 6]);
}

#[test]
fn objects_that_become_one_keep_their_colours() {
    let mut session = Session::default();
    let [one, two, three] = [0.0, 2.0, 4.0].map(|x| cube(&mut session, [x, 0.0, 0.0]));
    paint_red(&mut session, two);
    let (objects, into) = (vec![one, two, three], one);
    run(&mut session, Command::JoinObjects { objects, into });
    let expected = BTreeMap::from([(None, 12), (Some(RED), 6)]);
    assert_eq!(counts(session.document(), one), expected);
    assert_eq!(session.document().mesh_of(one).unwrap().slot_count(), 2);
}

/// Two cubes that stand in each other, the first one red and the second one blue on top and
/// green around.
fn overlapping() -> (Session, [ObjectId; 2]) {
    let mut session = Session::default();
    let ids = [[0.0; 3], [0.5, 0.25, 0.5]].map(|place| cube(&mut session, place));
    let [one, two] = ids;
    paint_red(&mut session, one);
    paint(&mut session, two, Paint::Look(look(GREEN)));
    select(&mut session, two, &[1]);
    paint_faces(&mut session, BLUE);
    run(&mut session, Command::StopEditing {});
    (session, ids)
}

#[test]
fn a_body_out_of_several_shows_the_colours_of_all() {
    for how in [Combining::Join, Combining::Overlap, Combining::Cut] {
        let (mut session, [one, two]) = overlapping();
        let modifier = Modifier::Combine {
            with: Some(two),
            how,
        };
        let (objects, index) = (vec![one], 0);
        run(&mut session, Command::AddModifier { objects, modifier });
        let shown = counts(session.document(), one);
        let has = |color| shown.contains_key(&Some(color));
        // A wall that was cut looks like what it was cut into, and the top of the second one is
        // nowhere inside the first.
        let expected = match how {
            Combining::Join => (true, true, true),
            Combining::Overlap => (true, true, false),
            Combining::Cut => (true, false, false),
        };
        assert_eq!((has(RED), has(GREEN), has(BLUE)), expected, "{how:?}");
        assert!(!shown.contains_key(&None), "{how:?}");
        // What is edited has only its own.
        let own = &session.document().object(one).unwrap().palette;
        assert_eq!(own.materials().count(), 1);

        // For good it looks the same.
        let mut fixed = session.clone();
        let objects = vec![one];
        run(
            &mut fixed,
            Command::MakeModifierPermanent { objects, index },
        );
        assert_eq!(counts(fixed.document(), one), shown, "{how:?}");
        let mut at_once = overlapping().0;
        let (objects, into) = (vec![one, two], one);
        run(&mut at_once, Command::CombineObjects { objects, into, how });
        assert_eq!(counts(at_once.document(), one), shown, "{how:?}");
    }
}

#[test]
fn another_colour_of_a_partner_is_seen_at_once() {
    let (mut session, [one, two]) = overlapping();
    let modifier = Modifier::Combine {
        with: Some(two),
        how: Combining::Join,
    };
    let objects = vec![one];
    run(&mut session, Command::AddModifier { objects, modifier });
    let mesh = Arc::clone(session.document().mesh_of(one).unwrap());
    let blue = session.document().material_infos().last().unwrap().id;
    let before = session.document().clone();
    let look = MaterialLook {
        color: Color([1, 2, 3]),
        ..look(RED)
    };
    run(
        &mut session,
        Command::SetMaterial {
            material: blue,
            look,
        },
    );
    assert!(counts(session.document(), one).contains_key(&Some(look.color)));
    // Nothing has to be calculated for that.
    assert!(Arc::ptr_eq(&mesh, session.document().mesh_of(one).unwrap()));

    // The same colour everywhere needs other places.
    paint(&mut session, two, Paint::Plain);
    let difference = session.document().difference(&before);
    assert_eq!(difference.objects, [one, two]);
    assert!(counts(session.document(), one).contains_key(&None));
}

#[test]
fn a_hole_leaves_the_colour_of_what_it_cuts() {
    let (mut session, [one, two]) = overlapping();
    let objects = vec![two];
    run(
        &mut session,
        Command::SetHole {
            objects,
            hole: true,
        },
    );
    let (objects, text) = (vec![one, two], String::new());
    run(&mut session, Command::CreateGroup { objects, text });
    let mesh = session.document().mesh_of(one).unwrap();
    assert!(mesh.face_count() > 6);
    let is_red = |color: &Option<Color>| *color == Some(RED);
    assert!(colors(session.document(), one).iter().all(is_red));
}

#[test]
fn colours_come_along_into_another_document() {
    let (session, [one, two]) = overlapping();
    let part = session.document().part(&[two].into());
    assert_eq!(part.material_infos().len(), 2);
    let mut other = Session::default();
    let there = cube(&mut other, [5.0, 0.0, 0.0]);
    paint(&mut other, there, Paint::Look(look(BLUE)));
    let named = add_material(&mut other, "Red", GREEN);
    let (clip, offset) = (part.into(), [0.0; 3]);
    run(&mut other, Command::PasteObjects { clip, offset });
    let pasted = *other.document().selection().first().unwrap();
    assert_eq!(
        counts(other.document(), pasted),
        counts(session.document(), two)
    );
    // The blue one was there, and the named one is another one than the new green one.
    assert_eq!(other.document().material_infos().len(), 3);
    assert_eq!(other.document().material(named).unwrap().look.color, GREEN);

    let whole = session.document().part(&[one, two].into());
    let mut twice = session.clone();
    let clip = whole.into();
    run(&mut twice, Command::PasteObjects { clip, offset });
    let infos = |session: &Session| session.document().material_infos().len();
    assert_eq!(infos(&twice), infos(&session));
}

#[test]
fn files_have_colours_only_since_version_3() {
    let (mut session, [_, two]) = overlapping();
    add_material(&mut session, "Spare", RED);
    let document = session.document();
    assert_eq!(version_for(document), 3);
    let file = document.to_file(None).unwrap();
    assert_eq!(Document::from_file(&file).unwrap(), *document);

    let mut plain = Session::default();
    cube(&mut plain, [0.0; 3]);
    assert_eq!(version_for(plain.document()), 1);

    // What leads nowhere is refused.
    let mut broken = document.clone();
    let object: &mut Object = broken.object_mut(two).unwrap();
    object.palette = vec![Some(MaterialId(999))].into();
    let blocks = |document: &Document| crate::document::Blocks {
        objects: document
            .objects()
            .map(|(id, it)| (id, Arc::clone(it)))
            .collect(),
        meshes: document
            .meshes()
            .map(|(id, it)| (id, Arc::clone(it)))
            .collect(),
        materials: document
            .materials()
            .map(|(id, it)| (id, Arc::clone(it)))
            .collect(),
        ..Default::default()
    };
    let assemble = |document: &Document| {
        Document::assemble(blocks(document), vec![], None, document.last_id()).map(drop)
    };
    use crate::file::FileError;
    assert_eq!(assemble(document), Ok(()));
    assert_eq!(assemble(&broken), Err(FileError::WrongId { id: 999 }));
    // One of the two that its faces have is missing.
    let first = document.object(two).unwrap().palette.materials().next();
    broken.object_mut(two).unwrap().palette = vec![first].into();
    let short = FileError::ImpossibleObject { id: two.0 };
    assert_eq!(assemble(&broken), Err(short));
}

#[test]
fn words_that_are_painted_can_still_be_changed() {
    let mut session = Session::default();
    let text = Text {
        words: "Ali".to_owned(),
        size: 1.0,
        depth: 0.2,
        align: TextAlign::Center,
    };
    let position = [0.0; 3];
    run(&mut session, Command::AddText { text, position });
    let object = *session.document().selection().first().unwrap();
    select(&mut session, object, &[]);
    paint_faces(&mut session, RED);
    let words = Some("Veli".to_owned());
    let (size, depth, align) = (None, None, None);
    let set = Command::SetText {
        object,
        words,
        size,
        depth,
        align,
    };
    run(&mut session, set);
    let is_red = |color: &Option<Color>| *color == Some(RED);
    assert!(colors(session.document(), object).iter().all(is_red));
}

#[test]
fn a_mixture_of_plain_objects_stays_as_it_always_was() {
    let mesh = crate::shapes::cube(1.0).unwrap();
    let plain = Palette::default();
    let mut mixing = Mixing::of(&plain, &mesh);
    assert_eq!(mixing.add(&plain, &mesh), Ok(vec![]));
    assert!(mixing.into_palette().is_plain());

    let two = Palette::from(vec![Some(MaterialId(1)), None]);
    let striped = mesh.clone().with_slots(vec![0, 1, 0, 1, 0, 1]).unwrap();
    let mut mixing = Mixing::of(&plain, &mesh);
    assert_eq!(mixing.add(&two, &striped), Ok(vec![1, 0]));
    assert_eq!(mixing.add(&two, &striped), Ok(vec![1, 0]));
    assert_eq!(
        mixing.into_palette(),
        vec![None, Some(MaterialId(1))].into()
    );
}

#[test]
fn what_is_painted_by_hand_is_told_as_it_looks() {
    // Half of the light of red and of blue.
    let halves = |coat| {
        let mesh = crate::shapes::plane_grid(2.0, 1).unwrap();
        let coats = vec![BARE, coat, coat, BARE];
        let mut document = Document::default();
        let place = Transform::at([5.0, 0.0, 0.0]);
        let id = document.add_mesh_object("a", mesh.with_coats(coats).unwrap(), place);
        (Session::new(document), id)
    };
    let below = |session: &Session, x: f64| {
        let ray = Ray {
            origin: [x, 0.0, 9.0],
            direction: [0.0, 0.0, -1.0],
        };
        session.document().paint_query(ray).unwrap()
    };
    let (mut session, id) = halves([255, 0, 0, 255]);
    let on_plain = below(&session, 5.0).unwrap();
    assert_eq!((on_plain.object, on_plain.material), (id, None));
    let seen = Color(over(PLAIN_COLOR.0, [255, 0, 0, 128]));
    assert_eq!(on_plain.painted, Some(seen));

    paint(&mut session, id, Paint::Look(look(BLUE)));
    let on_blue = below(&session, 5.0).unwrap();
    assert!(on_blue.material.is_some());
    assert_eq!(on_blue.painted, Some(Color([188, 0, 187])));
    assert_eq!(below(&session, 9.0), None);

    let (session, _) = halves(BARE);
    assert_eq!(below(&session, 5.0).unwrap().painted, None);
}
