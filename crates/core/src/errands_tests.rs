use super::*;
use crate::arrange::Axis;
use crate::command::Command;
use crate::document::Document;
use crate::edit::AxisSide;
use crate::modifiers::Modifier;
use crate::picking::Ray;
use crate::session::{Change, ChangeKind, HistoryLimits, Session};
use crate::shapes::{Shape, cube};

fn mirror(offset: f32) -> Modifier {
    Modifier::Mirror {
        axis: Axis::X,
        keep: AxisSide::Positive,
        offset,
    }
}

/// A cube of 2 m, and a session that waits for no effect at all.
fn patient() -> (Session, ObjectId) {
    let mut document = Document::default();
    let id = document.add_mesh_object("shape.cube", cube(2.0).unwrap(), Default::default());
    let mut session = Session::new(document);
    session.let_effects_wait(0);
    (session, id)
}

fn run(session: &mut Session, command: Command) -> Change {
    session.execute(command).unwrap()
}

fn add(id: ObjectId, offset: f32) -> Command {
    Command::AddModifier {
        objects: vec![id],
        modifier: mirror(offset),
    }
}

fn set(id: ObjectId, offset: f32) -> Command {
    Command::SetModifier {
        objects: vec![id],
        index: 0,
        modifier: mirror(offset),
    }
}

/// From -1 to the far side of the twin: 2 * offset + 1.
fn right_end(session: &Session, id: ObjectId) -> f32 {
    let mesh = session.document().mesh_of(id).unwrap();
    mesh.bounds().unwrap().max[0]
}

fn question(session: &mut Session) -> Vec<u8> {
    let question = session.next_errand().unwrap();
    question.expect("something waits").to_vec()
}

fn answer(calculator: &mut Calculator, question: &[u8]) -> Vec<u8> {
    let answer = calculator.answer(question).unwrap();
    answer.expect("the geometry is known").to_vec()
}

fn problems(session: &Session) -> Vec<Option<ModifierProblem>> {
    let infos = session.document().object_infos().unwrap();
    infos[0].modifiers.iter().map(|it| it.problem).collect()
}

#[test]
fn a_result_comes_later() {
    let (mut session, id) = patient();
    let mut calculator = Calculator::default();
    assert_eq!(session.next_errand(), Ok(None));
    run(&mut session, add(id, 3.0));
    assert_eq!(right_end(&session, id), 1.0);

    let question = question(&mut session);
    assert_eq!(session.next_errand(), Ok(None), "one at a time");
    let answer = answer(&mut calculator, &question);
    let change = session.finish_errand(&answer[..]).unwrap().unwrap();
    assert_eq!(right_end(&session, id), 7.0);
    assert_eq!(change.kind, ChangeKind::Results);
    let shown = session.document().evaluated(id).unwrap().id;
    assert_eq!(
        (change.changed_objects, change.changed_meshes),
        (vec![id], vec![shown])
    );
    assert_eq!(session.next_errand(), Ok(None));
    // It is no step.
    assert_eq!(session.steps().done, ["modifier.add"]);
    assert_eq!(session.finish_errand(&answer[..]), Ok(None), "twice");
}

#[test]
fn while_a_value_is_dragged_the_newest_result_is_shown() {
    let (mut session, id) = patient();
    let mut calculator = Calculator::default();
    run(&mut session, add(id, 3.0));
    let first = question(&mut session);
    let first = answer(&mut calculator, &first);
    session.finish_errand(&first[..]).unwrap();

    session.preview(set(id, 4.0)).unwrap();
    assert_eq!(right_end(&session, id), 7.0, "the last one stays");
    let second = question(&mut session);
    assert!(!session.is_errand_overtaken());
    session.preview(set(id, 5.0)).unwrap();
    session.preview(set(id, 6.0)).unwrap();
    assert!(session.is_errand_overtaken());
    // Overtaken, and still better than what is shown.
    let second = answer(&mut calculator, &second);
    assert!(session.finish_errand(&second[..]).unwrap().is_some());
    assert_eq!(right_end(&session, id), 9.0);
    // It stays when the next value comes, and nobody asks for 5.
    session.preview(set(id, 7.0)).unwrap();
    assert_eq!(right_end(&session, id), 9.0);
    let third = question(&mut session);
    session.commit();
    let third = answer(&mut calculator, &third);
    session.finish_errand(&third[..]).unwrap();
    assert_eq!(right_end(&session, id), 15.0);
    assert_eq!(session.next_errand(), Ok(None));
    assert_eq!(session.steps().done, ["modifier.add", "modifier.set"]);
}

#[test]
fn an_old_answer_never_replaces_a_newer_one() {
    let (mut session, id) = patient();
    let mut calculator = Calculator::default();
    run(&mut session, add(id, 3.0));
    let old = question(&mut session);
    let old = answer(&mut calculator, &old);
    // Given up, because the value is another one now.
    run(&mut session, set(id, 4.0));
    session.abandon_errand();
    let new = question(&mut session);
    let new = answer(&mut calculator, &new);

    assert_eq!(session.finish_errand(&old[..]), Ok(None));
    assert_eq!(right_end(&session, id), 1.0);
    session.finish_errand(&new[..]).unwrap().unwrap();
    assert_eq!(session.finish_errand(&old[..]), Ok(None));
    assert_eq!(right_end(&session, id), 9.0);

    // Overtaken by something that is there at once: the effect is switched off, and then the
    // values from before come back.
    run(&mut session, set(id, 5.0));
    let late = question(&mut session);
    let late = answer(&mut calculator, &late);
    session.undo().unwrap();
    assert_eq!(right_end(&session, id), 9.0);
    assert_eq!(session.finish_errand(&late[..]), Ok(None));
    assert_eq!(right_end(&session, id), 9.0);
    // But whoever goes back to it finds it.
    session.redo().unwrap();
    assert_eq!(right_end(&session, id), 11.0);
    assert_eq!(session.next_errand(), Ok(None));
}

#[test]
fn an_answer_that_comes_after_another_file_was_opened_is_thrown_away() {
    let (mut session, id) = patient();
    run(&mut session, add(id, 3.0));
    let first = question(&mut session);
    let late = answer(&mut Calculator::default(), &first);
    let file = session.save_copy(None).unwrap();
    session.reset(Document::with_starting_cube().unwrap());
    assert!(session.is_errand_overtaken());
    assert_eq!(session.finish_errand(&late[..]), Ok(None));

    // The same object under the same number, but it is not the same geometry any more.
    session.open(&file).unwrap();
    assert_eq!(right_end(&session, id), 1.0);
    let next = question(&mut session);
    assert_eq!(session.finish_errand(&late[..]), Ok(None));
    let next = answer(&mut Calculator::default(), &next);
    session.finish_errand(&next[..]).unwrap().unwrap();
    assert_eq!(right_end(&session, id), 7.0);
}

#[test]
fn geometry_is_sent_once() {
    let (mut session, id) = patient();
    let mut calculator = Calculator::default();
    let mut sizes = vec![];
    for step in 0..3 {
        let offset = 3.0 + step as f32;
        let command = match step {
            0 => add(id, offset),
            _ => set(id, offset),
        };
        run(&mut session, command);
        let question = question(&mut session);
        sizes.push(question.len());
        let answer = answer(&mut calculator, &question);
        session.finish_errand(&answer[..]).unwrap().unwrap();
    }
    assert!(sizes[1] + 200 < sizes[0], "{sizes:?}");
    assert!(sizes[2].abs_diff(sizes[1]) < 4, "{sizes:?}");

    // Another copy of the core knows nothing of it, and gets it when it says so.
    run(&mut session, set(id, 9.0));
    let mut other = Calculator::default();
    let short = question(&mut session);
    assert_eq!(other.answer(&short[..]), Ok(None));
    session.abandon_errand();
    let whole = question(&mut session);
    let answer = answer(&mut other, &whole);
    session.finish_errand(&answer[..]).unwrap().unwrap();
    assert_eq!(right_end(&session, id), 19.0);
}

#[test]
fn what_cannot_be_calculated_is_not_tried_again() {
    let (mut session, id) = patient();
    run(&mut session, add(id, 3.0));
    question(&mut session);
    assert!(session.fail_errand().is_some());
    assert_eq!(session.next_errand(), Ok(None));
    assert_eq!(problems(&session), [Some(ModifierProblem::Failed)]);
    // With other values it is.
    run(&mut session, set(id, 4.0));
    question(&mut session);
    assert_eq!(
        session.fail_errand().map(|it| it.kind),
        Some(ChangeKind::Results)
    );
    assert_eq!(session.fail_errand(), None);
}

/// With three effects that make four corners of one: 8 thousand, 32, 130 and 520.
fn ball() -> (Session, ObjectId) {
    let mut document = Document::default();
    let ball = Shape::Sphere {
        radius: 1.0,
        segments: 64,
        rings: 32,
    };
    let id = document.add_mesh_object("shape.sphere", ball.mesh().unwrap(), Default::default());
    let mut session = Session::new(document);
    session.let_effects_wait(0);
    for _ in 0..3 {
        run(&mut session, smooth(id));
    }
    (session, id)
}

fn smooth(id: ObjectId) -> Command {
    Command::AddModifier {
        objects: vec![id],
        modifier: Modifier::SmoothSurface { level: 1 },
    }
}

fn corners(session: &Session, id: ObjectId) -> usize {
    session.document().mesh_of(id).unwrap().corner_count()
}

#[test]
fn what_is_too_large_for_the_memory_leaves_the_rest_as_it_is() {
    let (mut session, id) = ball();
    let rough = corners(&session, id);
    question(&mut session);
    assert_eq!(session.fail_errand(), None, "it is asked again");
    let mut calculator = Calculator::default();
    let mut settle = |session: &mut Session| {
        let question = question(session);
        let answer = answer(&mut calculator, &question);
        session.finish_errand(&answer[..]).unwrap().unwrap();
        assert_eq!(session.next_errand(), Ok(None));
    };
    settle(&mut session);
    let too_large = Some(ModifierProblem::Failed);
    assert_eq!(problems(&session), [None, None, too_large]);
    assert_eq!(corners(&session, id), 16 * rough);

    // Nobody has to find out twice.
    let switch = |index, enabled| Command::SetModifierEnabled {
        objects: vec![id],
        index,
        enabled,
    };
    run(&mut session, switch(0, false));
    settle(&mut session);
    assert_eq!(problems(&session), [None, None, None]);
    run(&mut session, smooth(id));
    settle(&mut session);
    assert_eq!(problems(&session), [None, None, None, too_large]);
    // But whoever switches it off and on again wants to know whether there is more memory now.
    for enabled in [false, true] {
        run(&mut session, switch(3, enabled));
        settle(&mut session);
    }
    assert_eq!(problems(&session), [None; 4]);
    assert_eq!(corners(&session, id), 64 * rough);
    // And in another file something else may have been in the way.
    session.show_less().unwrap();
    settle(&mut session);
    assert_eq!(problems(&session), [None, None, None, too_large]);
    let file = session.save_copy(None).unwrap();
    session.open(&file).unwrap();
    settle(&mut session);
    assert_eq!(problems(&session), [None; 4]);
}

#[test]
fn an_answer_comes_with_what_it_takes_to_show_it() {
    let (mut session, id) = ball();
    let mut calculator = Calculator::default();
    let question = question(&mut session);
    let answer = answer(&mut calculator, &question);
    session.finish_errand(&answer[..]).unwrap();
    let mesh = session.document().mesh_of(id).unwrap();
    let buffers = 24 * mesh.point_count() + 12 * mesh.triangle_count();
    let in_the_core = answer.len() / 2 * 5;
    let expected = (in_the_core + 2 * buffers) as u64;
    assert_eq!(calculator.bytes_to_show(), expected);
    // An answer to nothing.
    assert!(calculator.answer(&[1, 2][..]).is_err());
    assert_eq!(calculator.bytes_to_show(), 0);
}

#[test]
fn what_cannot_be_shown_makes_way_for_less() {
    let (mut session, id) = ball();
    let rough = corners(&session, id);
    let mut calculator = Calculator::default();
    let mut settle = |session: &mut Session| {
        while let Some(question) = session.next_errand().unwrap() {
            let answer = answer(&mut calculator, &question.to_vec());
            session.finish_errand(&answer[..]).unwrap();
        }
    };
    assert_eq!(session.show_less(), None, "nothing has been made yet");
    settle(&mut session);
    assert_eq!(corners(&session, id), 64 * rough);

    // Also while somebody drags something.
    let shift = Command::MoveObjects {
        objects: vec![id],
        offset: [1.0, 0.0, 0.0],
    };
    session.preview(shift).unwrap();
    let change = session.show_less().unwrap();
    assert!(session.is_errand_overtaken());
    assert_eq!(change.changed_objects, [id]);
    assert_eq!(change.changed_meshes.len(), 1);
    assert_eq!(corners(&session, id), rough);
    session.cancel();
    assert_eq!(corners(&session, id), rough);
    settle(&mut session);
    let too_large = Some(ModifierProblem::Failed);
    assert_eq!(problems(&session), [None, None, too_large]);
    assert_eq!(corners(&session, id), 16 * rough);
    // It is no step, and no step brings the large one back.
    session.undo().unwrap();
    settle(&mut session);
    assert_eq!(problems(&session), [None, None]);
    session.redo().unwrap();
    settle(&mut session);
    assert_eq!(problems(&session), [None, None, too_large]);
    // What is left is not large.
    assert_eq!(session.show_less(), None);
    assert_eq!(corners(&session, id), 16 * rough);
}

#[test]
fn what_never_works_is_given_up_in_the_end() {
    let (mut session, id) = ball();
    let rough = corners(&session, id);
    let mut asked = 0;
    while session.next_errand().unwrap().is_some() {
        asked += 1;
        session.fail_errand();
    }
    assert_eq!(asked, 2);
    assert_eq!(problems(&session), [Some(ModifierProblem::Failed); 3]);
    assert_eq!(corners(&session, id), rough);
}

/// As if there were an answer that no computer has memory for.
struct Endless;

impl Source for Endless {
    fn left(&self) -> usize {
        usize::MAX / 4
    }

    fn read(&mut self, _: &mut [u8]) {
        panic!("nobody has asked whether there is a place for it");
    }
}

#[test]
fn a_result_without_a_place_is_not_taken() {
    let (mut session, id) = ball();
    question(&mut session);
    let shown = corners(&session, id);
    let refused = session.finish_errand(Endless).unwrap_err();
    assert_eq!(refused, FileError::TooLarge.into());
    assert_eq!(corners(&session, id), shown);
    assert_eq!(session.fail_errand(), None);
    let question = question(&mut session);
    let answer = answer(&mut Calculator::default(), &question);
    assert!(session.finish_errand(&answer[..]).unwrap().is_some());
}

#[test]
fn a_damaged_answer_is_refused() {
    let (mut session, id) = patient();
    run(&mut session, add(id, 3.0));
    let question = question(&mut session);
    let answer = answer(&mut Calculator::default(), &question);
    assert!(session.finish_errand(&question[..]).is_err());
    assert!(session.finish_errand(&answer[..answer.len() / 2]).is_err());
    assert!(session.finish_errand(&answer[..]).unwrap().is_some());
}

#[test]
fn what_reads_results_waits_for_them() {
    let (mut session, id) = patient();
    // The twin reaches from 5 to 7, and the whole to 7.
    run(&mut session, add(id, 3.0));
    let size = Command::SetSize {
        object: id,
        size: [4.0, 2.0, 2.0],
    };
    session.preview(size.clone()).unwrap();
    assert_eq!(right_end(&session, id), 7.0);
    let stretch = |session: &Session| session.document().object(id).unwrap().transform.scale[0];
    assert_eq!(stretch(&session), 0.5);
    session.preview(size).unwrap();
    session.commit();
    assert_eq!(session.next_errand(), Ok(None), "all of them have it");
    session.undo().unwrap();
    assert_eq!(right_end(&session, id), 7.0);
    assert_eq!(session.next_errand(), Ok(None));
}

#[test]
fn what_is_seen_can_be_picked_while_the_result_is_missing() {
    let (mut session, id) = patient();
    run(&mut session, add(id, 3.0));
    let ray = |x| Ray {
        origin: [x, 0.0, 9.0],
        direction: [0.0, 0.0, -1.0],
    };
    let hits = |session: &Session| {
        [0.0, 6.0].map(|x| session.document().ray_query(ray(x)).unwrap().is_some())
    };
    assert_eq!(hits(&session), [true, false]);
    let question = question(&mut session);
    let answer = answer(&mut Calculator::default(), &question);
    session.finish_errand(&answer[..]).unwrap();
    assert_eq!(hits(&session), [true, true]);
}

#[test]
fn light_effects_are_there_at_once() {
    let (mut session, id) = patient();
    session.let_effects_wait(1_000_000);
    run(&mut session, add(id, 3.0));
    assert_eq!(right_end(&session, id), 7.0);
    assert_eq!(session.next_errand(), Ok(None));
}

#[test]
fn the_history_forgets_results_and_asks_for_them_again() {
    let (session, id) = patient();
    let limits = HistoryLimits {
        results: 0,
        ..HistoryLimits::default()
    };
    let mut session = Session::with_limits(session.document().clone(), limits);
    session.let_effects_wait(0);
    let mut calculator = Calculator::default();
    let mut settle = |session: &mut Session| {
        while let Some(question) = session.next_errand().unwrap() {
            let answer = answer(&mut calculator, &question.to_vec());
            session.finish_errand(&answer[..]).unwrap();
        }
    };
    run(&mut session, add(id, 3.0));
    settle(&mut session);
    run(&mut session, set(id, 4.0));
    settle(&mut session);
    session.undo().unwrap();
    assert_eq!(right_end(&session, id), 9.0, "what was shown stays");
    settle(&mut session);
    assert_eq!(right_end(&session, id), 7.0);
}
