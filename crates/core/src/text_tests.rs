use glam::DVec3;

use super::*;
use crate::command::Command;
use crate::edit::{Combining, ElementKind, Elements, SelectHow, Topology};
use crate::file::version_for;
use crate::modifiers::Modifier;
use crate::session::Session;
use crate::transform::Transform;

fn text(words: &str) -> Text {
    Text {
        words: words.to_owned(),
        size: 0.5,
        depth: 0.2,
        align: TextAlign::Center,
    }
}

fn written(words: &str) -> MeshData {
    text(words).mesh().unwrap()
}

/// Every edge joins two faces that agree on where outside is.
pub(crate) fn is_closed(mesh: &MeshData) -> bool {
    let topology = Topology::of(mesh);
    (0..topology.edge_count() as u32).all(|edge| topology.joined_sides(edge).is_some())
}

/// Of a face, twice as long as it is large.
fn normal(mesh: &MeshData, face: &[u32]) -> DVec3 {
    let place = |point: u32| DVec3::from(mesh.points()[point as usize].map(f64::from));
    let next = face.iter().cycle().skip(1);
    let sides = face.iter().zip(next);
    sides.map(|(&a, &b)| place(a).cross(place(b))).sum()
}

/// How much of the ends is seen from above and from below.
pub(crate) fn ends(mesh: &MeshData) -> [f64; 2] {
    let ups = mesh.faces().map(|face| normal(mesh, face).z / 2.0);
    let ups: Vec<_> = ups.collect();
    [1.0, -1.0].map(|side| ups.iter().map(|up| (up * side).max(0.0)).sum())
}

fn all_letters() -> Vec<char> {
    let face = Face::parse(LETTERS, 0).unwrap();
    let mut all = vec![];
    for table in face.tables().cmap.unwrap().subtables {
        table.codepoints(|code| all.extend(char::from_u32(code)));
    }
    all.sort_unstable();
    all.dedup();
    all
}

#[test]
fn it_stands_on_the_ground_and_is_as_large_as_asked() {
    let mesh = written("H");
    let bounds = mesh.bounds().unwrap();
    assert!((bounds.size()[1] - 0.5).abs() < 1e-6);
    assert_eq!([bounds.min[2], bounds.max[2]], [0.0, 0.2]);
    assert!((bounds.min[0] + bounds.max[0]).abs() < 1e-6);
    assert!((bounds.min[1] + bounds.max[1]).abs() < 1e-6);
    // Two ends without any triangle, and the twelve walls.
    assert_eq!(mesh.face_count(), 14);
    assert!(is_closed(&mesh));
}

#[test]
fn every_letter_of_the_font_becomes_a_sound_body() {
    let letters = all_letters();
    assert!(letters.len() > 500, "{}", letters.len());
    for letter in "abcçdefgğhıijklmnoöprsştuüvyzABCÇDEFGĞHIİJKLMNOÖPRSŞTUÜVYZâîû0123456789".chars()
    {
        assert!(letters.contains(&letter), "{letter}");
    }
    for letter in letters {
        let Ok(mesh) = text(&letter.to_string()).mesh() else {
            // Spaces, and marks that nobody sees.
            assert!(!letter.is_alphanumeric(), "{letter:?}");
            continue;
        };
        mesh.validate().unwrap();
        assert!(is_closed(&mesh), "{letter:?} is open");
        // What the walls surround is what the ends fill: no triangle too many, none missing.
        let walls = mesh.faces().filter(|face| normal(&mesh, face).z == 0.0);
        let place = |point: u32| DVec3::from(mesh.points()[point as usize].map(f64::from));
        let around: f64 = walls
            .filter(|face| face.len() == 4)
            .map(|face| {
                place(face[0])
                    .truncate()
                    .perp_dot(place(face[1]).truncate())
            })
            .sum();
        for seen in ends(&mesh) {
            assert!(
                (seen - around / 2.0).abs() < 1e-5,
                "{letter:?}: {seen} {around}"
            );
        }
    }
}

#[test]
fn letters_keep_the_distance_that_the_font_gives_them() {
    let width = |words| written(words).bounds().unwrap().size()[0];
    // The second one stands under the arm of the first.
    assert!(width("AV") < width("A") + width("V") - 0.015);
    assert!(width("H H") > width("HH") + 0.05);
    assert_eq!(
        written("H\tH"),
        written("H H").with_text(Some(Arc::new(text("H\tH"))))
    );
}

#[test]
fn a_text_keeps_its_height_while_somebody_writes() {
    let base = |words| {
        let mesh = written(words);
        let ground = mesh.points().iter().map(|point| point[1]);
        // Where an H stands, without what hangs below the line.
        ground.fold(f32::INFINITY, f32::min)
    };
    assert_eq!(base("H"), base("Hi"));
    assert!(base("Hg") < base("H") - 0.05);
    let head = |words| written(words).bounds().unwrap().max[1];
    assert_eq!(head("Hg"), head("H"));
}

#[test]
fn lines_are_flush_where_they_are_told_to_be() {
    let edges = |align| {
        let mesh = Text {
            align,
            ..text("HHHH\nH")
        }
        .mesh()
        .unwrap();
        let line = |upper: bool| {
            let points = mesh.points().iter();
            let across = points.filter(|it| (it[1] > 0.0) == upper).map(|it| it[0]);
            let across: Vec<_> = across.collect();
            [
                across.iter().copied().fold(f32::INFINITY, f32::min),
                across.iter().copied().fold(f32::NEG_INFINITY, f32::max),
            ]
        };
        [line(true), line(false)]
    };
    let near = |a: f32, b: f32| (a - b).abs() < 1e-5;
    let [[left, right], [start, end]] = edges(TextAlign::Left);
    assert!(near(left, start) && end < right && near(left, -right));
    let [[left, right], [start, end]] = edges(TextAlign::Center);
    assert!(near(start, -end) && near(left, -right));
    let [[left, right], [start, end]] = edges(TextAlign::Right);
    assert!(near(right, end) && start > left);
    // An empty line in between is room, not a mistake.
    let high = |words| written(words).bounds().unwrap().size()[1];
    assert!(near(high("H\n\nH"), 0.5 + 2.0 * 0.5 * LINE as f32));
    assert!(near(high("H\r\nH"), 0.5 + 0.5 * LINE as f32));
}

#[test]
fn what_cannot_be_written_is_refused() {
    let refused = |text: Text| text.mesh().unwrap_err();
    assert_eq!(refused(text("")), CoreError::TextEmpty);
    assert_eq!(refused(text(" \n ")), CoreError::TextEmpty);
    assert_eq!(
        refused(text("a🙂")),
        CoreError::LetterUnknown { letter: '🙂' }
    );
    let long = "a".repeat(MAX_LETTERS + 1);
    assert_eq!(
        refused(text(&long)),
        CoreError::TextTooLong { max: MAX_LETTERS }
    );
    for size in [0.0, -1.0, f32::NAN, 1e7] {
        let wrong = Text { size, ..text("a") };
        assert!(matches!(refused(wrong), CoreError::Shape(_)));
        let wrong = Text {
            depth: size,
            ..text("a")
        };
        assert!(matches!(refused(wrong), CoreError::Shape(_)));
    }
    // Every letter would fit, but not all of them side by side.
    let wide = Text {
        size: 1e6,
        ..text(&"M".repeat(20))
    };
    assert!(wide.mesh().is_err());
}

fn run(session: &mut Session, command: Command) {
    session.execute(command).unwrap();
}

fn add(session: &mut Session, words: &str) -> ObjectId {
    let command = Command::AddText {
        text: text(words),
        position: [0.0; 3],
    };
    run(session, command);
    *session.document().selection().first().unwrap()
}

fn set(object: ObjectId, words: Option<&str>, size: Option<f32>) -> Command {
    Command::SetText {
        object,
        words: words.map(str::to_owned),
        size,
        depth: None,
        align: None,
    }
}

fn words(session: &Session, object: ObjectId) -> Option<String> {
    let infos = session.document().object_infos().unwrap();
    let info = infos.into_iter().find(|info| info.id == object).unwrap();
    info.text.map(|text| text.words)
}

#[test]
fn words_can_be_changed_later() {
    let mut session = Session::new(Document::default());
    let id = add(&mut session, "Ada");
    let before = session.document().clone();
    run(&mut session, set(id, Some("Ayşe"), None));
    assert_eq!(words(&session, id).as_deref(), Some("Ayşe"));
    let mesh = session.document().mesh_of(id).unwrap();
    assert_eq!(**mesh, written("Ayşe"));
    session.undo().unwrap();
    assert_eq!(*session.document(), before);
    // The same again is no step.
    assert_eq!(
        session.execute(set(id, Some("Ada"), None)),
        Err(CoreError::NothingChanges)
    );
    // One that cannot be written leaves the old one.
    session.execute(set(id, Some("🙂"), None)).unwrap_err();
    assert_eq!(*session.document(), before);
}

#[test]
fn its_lengths_are_those_in_the_scene() {
    let mut session = Session::new(Document::default());
    let id = add(&mut session, "H");
    let transform = Transform {
        scale: [1.0, 2.0, 0.5],
        ..Transform::default()
    };
    run(
        &mut session,
        Command::SetTransform {
            object: id,
            transform,
        },
    );
    let shown = text_of(session.document(), id).unwrap();
    assert_eq!((shown.size, shown.depth), (1.0, 0.1));
    run(&mut session, set(id, None, Some(3.0)));
    let size = session.document().object_infos().unwrap()[0].size;
    assert!((size[1] - 3.0).abs() < 1e-5 && (size[2] - 0.1).abs() < 1e-6);
}

#[test]
fn linked_copies_are_written_together() {
    let mut session = Session::new(Document::default());
    let id = add(&mut session, "Ada");
    let copy = |linked| Command::DuplicateObjects {
        objects: vec![id],
        offset: [5.0, 0.0, 0.0],
        linked,
    };
    run(&mut session, copy(true));
    let linked = *session.document().selection().first().unwrap();
    run(&mut session, copy(false));
    let own = *session.document().selection().first().unwrap();
    run(&mut session, set(linked, Some("Ece"), None));
    assert_eq!(words(&session, id).as_deref(), Some("Ece"));
    assert_eq!(words(&session, own).as_deref(), Some("Ada"));
}

#[test]
fn a_shape_that_was_changed_by_hand_is_no_text_any_more() {
    let mut session = Session::new(Document::default());
    let id = add(&mut session, "Ada");
    let kind = ElementKind::Faces;
    run(&mut session, Command::StartEditing { object: id, kind });
    // Other words while it is open: what was selected is gone.
    let first = || Command::SelectElements {
        elements: Elements::Faces(vec![0]),
        how: SelectHow::Replace,
    };
    run(&mut session, first());
    run(&mut session, set(id, Some("A"), None));
    let edit = session.document().edit().unwrap();
    assert_eq!(edit.elements.len(), 0);
    assert_eq!(words(&session, id).as_deref(), Some("A"));
    run(&mut session, first());
    run(&mut session, Command::DeleteElements {});
    assert_eq!(words(&session, id), None);
    assert_eq!(
        session.execute(set(id, Some("B"), None)),
        Err(CoreError::NotText)
    );
    session.undo().unwrap();
    assert_eq!(words(&session, id).as_deref(), Some("A"));
}

#[test]
fn files_and_the_clipboard_keep_the_words() {
    let mut session = Session::new(Document::default());
    let id = add(&mut session, "Çay\nBahçesi");
    assert_eq!(version_for(session.document()), 2);
    let clip = session.copy(&[id]).unwrap();
    let json = serde_json::to_string(&clip).unwrap();
    let mut other = Session::new(Document::default());
    let clip = serde_json::from_str(&json).unwrap();
    run(
        &mut other,
        Command::PasteObjects {
            clip,
            offset: [0.0; 3],
        },
    );
    let pasted = *other.document().selection().first().unwrap();
    assert_eq!(words(&other, pasted).as_deref(), Some("Çay\nBahçesi"));
}

#[test]
fn letters_cut_and_join_other_shapes() {
    let mut session = Session::new(Document::default());
    let plate = Command::AddObject {
        shape: crate::shapes::Shape::Cube { size: 4.0 },
        position: [0.0, 0.0, -3.9],
        on: None,
    };
    run(&mut session, plate);
    let plate = *session.document().selection().first().unwrap();
    let id = add(&mut session, "Oğuz ÖĞŞ & 380");
    for (how, more) in [(Combining::Cut, false), (Combining::Join, true)] {
        let modifier = Modifier::Combine {
            with: Some(id),
            how,
        };
        run(
            &mut session,
            Command::AddModifier {
                objects: vec![plate],
                modifier,
            },
        );
        let info = session.document().object_infos().unwrap().remove(0);
        assert_eq!(info.modifiers[0].problem, None);
        let mesh = session.document().mesh_of(plate).unwrap();
        assert!(is_closed(mesh));
        assert_eq!(mesh.bounds().unwrap().max[2] > 4.0, more);
        session.undo().unwrap();
    }
}
