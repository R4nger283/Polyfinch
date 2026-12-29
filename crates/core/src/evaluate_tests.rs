use std::cell::Cell;

use super::*;
use crate::arrange::Axis;
use crate::command::Command;
use crate::counts::Counter;
use crate::edit::{AxisSide, ElementKind, Elements, SelectHow};
use crate::modifiers::Modifier;
use crate::picking::Ray;
use crate::session::{Change, HistoryLimits, Session};
use crate::shapes::Shape;

thread_local! {
    /// How often effects were calculated in this test.
    pub(super) static CALCULATED: Cell<usize> = const { Cell::new(0) };
}

/// How many results `action` had to calculate.
fn calculated(action: impl FnOnce()) -> usize {
    let before = CALCULATED.get();
    action();
    CALCULATED.get() - before
}

fn run(session: &mut Session, command: Command) -> Change {
    session.execute(command).unwrap()
}

fn mirror(offset: f32) -> Modifier {
    Modifier::Mirror {
        axis: Axis::X,
        keep: AxisSide::Positive,
        offset,
    }
}

fn add(objects: &[ObjectId], modifier: Modifier) -> Command {
    Command::AddModifier {
        objects: objects.to_vec(),
        modifier,
    }
}

/// A cube of 1 m and copies of it, linked with it, 5 m apart.
fn cubes(count: usize) -> (Session, Vec<ObjectId>) {
    let mut session = Session::default();
    let cube = Command::AddObject {
        shape: Shape::Cube { size: 1.0 },
        position: [0.0; 3],
        on: None,
    };
    run(&mut session, cube);
    let first = session.document().object_ids().next().unwrap();
    for number in 1..count {
        let copy = Command::DuplicateObjects {
            objects: vec![first],
            offset: [0.0, 5.0 * number as f32, 0.0],
            linked: true,
        };
        run(&mut session, copy);
    }
    let ids = session.document().object_ids().collect();
    (session, ids)
}

fn shown(session: &Session, id: ObjectId) -> MeshId {
    session.document().evaluated(id).unwrap().id
}

#[test]
fn without_effects_the_source_is_shown() {
    let (session, ids) = cubes(2);
    let info = &session.document().object_infos().unwrap()[0];
    assert_eq!(info.mesh_id, info.source_id);
    assert_eq!(shown(&session, ids[0]), shown(&session, ids[1]));
    assert_eq!(session.document().results, Results::default());
}

#[test]
fn every_effect_tells_what_it_gets() {
    let (mut session, ids) = cubes(1);
    // Around x = 1.5 the cube gets a twin, and around x = 4.5 both of them do.
    for offset in [1.5, 4.5] {
        run(&mut session, add(&ids, mirror(offset)));
    }
    let widths = |session: &Session| {
        let info = &session.document().object_infos().unwrap()[0];
        let steps = info.modifiers.iter();
        let widths = steps.map(|it| (it.input_min[0], it.input_max[0]));
        widths.collect::<Vec<_>>()
    };
    assert_eq!(widths(&session), [(-0.5, 0.5), (-0.5, 3.5)]);
    let triangles = |session: &Session| {
        let info = &session.document().object_infos().unwrap()[0];
        let steps = info.modifiers.iter();
        steps.map(|it| it.input_triangles).collect::<Vec<_>>()
    };
    assert_eq!(triangles(&session), [12, 24]);

    // Its own values say nothing about what it gets, nor does whether it is switched on.
    let set = |index, offset| Command::SetModifier {
        objects: ids.clone(),
        index,
        modifier: mirror(offset),
    };
    run(&mut session, set(1, 6.0));
    assert_eq!(widths(&session), [(-0.5, 0.5), (-0.5, 3.5)]);
    run(&mut session, set(0, 2.5));
    assert_eq!(widths(&session), [(-0.5, 0.5), (-0.5, 5.5)]);
    let switch = |index, enabled| Command::SetModifierEnabled {
        objects: ids.clone(),
        index,
        enabled,
    };
    run(&mut session, switch(1, false));
    assert_eq!(widths(&session), [(-0.5, 0.5), (-0.5, 5.5)]);
    assert_eq!(triangles(&session), [12, 24]);
    run(&mut session, switch(0, false));
    assert_eq!(widths(&session), [(-0.5, 0.5), (-0.5, 0.5)]);
    run(&mut session, switch(1, true));
    assert_eq!(widths(&session), [(-0.5, 0.5), (-0.5, 0.5)]);
}

#[test]
fn the_same_effects_are_calculated_once() {
    let (mut session, ids) = cubes(3);
    let twin = add(&ids, mirror(2.0));
    assert_eq!(calculated(|| drop(run(&mut session, twin))), 1);
    assert_eq!(shown(&session, ids[0]), shown(&session, ids[2]));

    // Nothing of this touches a shape.
    let count = calculated(|| {
        let (objects, offset) = (vec![ids[0]], [1.0, 0.0, 0.0]);
        run(&mut session, Command::MoveObjects { objects, offset });
        run(&mut session, Command::SetSelection { objects: vec![] });
        for _ in 0..4 {
            session.undo().unwrap();
        }
        for _ in 0..4 {
            session.redo().unwrap();
        }
        let (objects, offset) = (vec![ids[1]], [0.0, 9.0, 0.0]);
        let linked = true;
        let copy = Command::DuplicateObjects {
            objects,
            offset,
            linked,
        };
        run(&mut session, copy);
        let hidden = Command::SetVisible {
            objects: vec![ids[2]],
            visible: false,
        };
        run(&mut session, hidden);
    });
    assert_eq!(count, 0);

    // Not linked, so it gets another number, but its shape is still the same.
    let own = Command::DuplicateObjects {
        objects: vec![ids[0]],
        offset: [0.0, -5.0, 0.0],
        linked: false,
    };
    assert_eq!(calculated(|| drop(run(&mut session, own))), 0);
    let copy = *session.document().selection().first().unwrap();
    assert_ne!(shown(&session, copy), shown(&session, ids[0]));
    assert!(Arc::ptr_eq(
        session.document().mesh_of(copy).unwrap(),
        session.document().mesh_of(ids[0]).unwrap()
    ));
}

#[test]
fn dragging_one_value_calculates_only_that_object() {
    let (mut session, ids) = cubes(2);
    run(&mut session, add(&ids[..1], mirror(2.0)));
    run(&mut session, add(&ids[1..], mirror(3.0)));
    let count = calculated(|| {
        for step in 1..=5 {
            let modifier = mirror(3.0 + step as f32 / 10.0);
            let (objects, index) = (vec![ids[1]], 0);
            let set = Command::SetModifier {
                objects,
                index,
                modifier,
            };
            session.preview(set).unwrap();
        }
        session.commit();
    });
    assert_eq!(count, 5);
}

#[test]
fn only_equal_effects_share_a_result() {
    let (mut session, ids) = cubes(3);
    run(&mut session, add(&ids[..2], mirror(2.0)));
    let infos = session.document().object_infos().unwrap();
    let [a, b, c] = &infos[..] else { panic!() };
    assert_eq!(a.mesh_id, b.mesh_id);
    assert_eq!(c.mesh_id, c.source_id);
    assert!([a, b, c].iter().all(|it| it.source_id == c.source_id));
    // No number is used for two things.
    assert_ne!(a.mesh_id, a.source_id);
    run(&mut session, add(&ids[1..2], mirror(5.0)));
    assert_ne!(shown(&session, ids[0]), shown(&session, ids[1]));
}

#[test]
fn the_window_hears_of_every_new_result() {
    let (mut session, ids) = cubes(3);
    let change = run(&mut session, add(&ids[..2], mirror(2.0)));
    let result = shown(&session, ids[0]);
    assert_eq!(change.changed_objects, ids[..2]);
    assert_eq!(change.changed_meshes, [result]);

    // The oldest one goes, so the result gets another number.
    let objects = vec![ids[0]];
    let change = run(&mut session, Command::DeleteObjects { objects });
    let next = shown(&session, ids[1]);
    assert_ne!(result, next);
    assert_eq!(change.changed_objects, ids[..2]);
    assert_eq!(change.changed_meshes, [result, next]);

    // What is edited changes for both, what is shown is one of its results.
    let start = Command::StartEditing {
        object: ids[2],
        kind: ElementKind::Faces,
    };
    run(&mut session, start);
    let pull = pull_the_top(&mut session);
    let source = session.document().object(ids[2]).unwrap().mesh;
    assert_eq!(pull.changed_objects, ids[1..]);
    assert_eq!(pull.changed_meshes, [source, next]);
    let change = session.undo().unwrap().unwrap();
    assert_eq!(change.changed_meshes, [source, next]);
}

fn pull_the_top(session: &mut Session) -> Change {
    let elements = Elements::Faces(vec![1]);
    let how = SelectHow::Replace;
    run(session, Command::SelectElements { elements, how });
    let offset = [0.0, 0.0, 1.0];
    run(session, Command::MoveElements { offset, soft: None })
}

#[test]
fn everything_but_editing_sees_the_result() {
    let (mut session, ids) = cubes(1);
    let id = ids[0];
    // A twin 4 m further to the right.
    run(&mut session, add(&ids, mirror(2.0)));
    let document = session.document();

    let info = &document.object_infos().unwrap()[0];
    assert_eq!((info.point_count, info.face_count), (16, 12));
    assert_eq!(info.size, [5.0, 1.0, 1.0]);
    assert_eq!((info.bounds_min[0], info.bounds_max[0]), (-0.5, 4.5));
    let bounds = document.exact_bounds(id).unwrap().unwrap();
    assert_eq!(bounds.max, [4.5, 0.5, 1.0]);
    let ray = Ray {
        origin: [4.0, 0.0, 9.0],
        direction: [0.0, 0.0, -1.0],
    };
    let hit = document.ray_query(ray).unwrap().unwrap();
    assert_eq!((hit.object, hit.point), (id, [4.0, 0.0, 1.0]));
    let corners = document.face_corners(id, hit.face).unwrap();
    assert!(corners.iter().all(|corner| corner[0] >= 3.5));
    let counts = Counter::default().count(document).unwrap();
    assert_eq!((counts.scene.points, counts.scene.faces), (16, 12));
    let buffers = document.render_buffers(info.mesh_id).unwrap();
    assert_eq!(buffers.indices.len(), 3 * 24);
    assert_ne!(buffers, document.render_buffers(info.source_id).unwrap());
    let measures = document.export_measures(None).unwrap();
    assert_eq!((measures.width, measures.triangle_count), (5.0, 24));

    // Editing works on the cube below, and the twin follows.
    let kind = ElementKind::Faces;
    run(&mut session, Command::StartEditing { object: id, kind });
    let edit = session.document().edit_info().unwrap().unwrap();
    assert_eq!((edit.points, edit.faces), (8, 6));
    pull_the_top(&mut session);
    let document = session.document();
    let source = document.object(id).unwrap().mesh;
    assert_eq!(document.mesh(source).unwrap().point_count(), 8);
    let high = document.mesh_of(id).unwrap().points().iter();
    assert_eq!(high.filter(|point| point[2] == 2.0).count(), 8);
}

#[test]
fn effects_go_along_to_files_and_copies() {
    let (mut session, ids) = cubes(2);
    run(&mut session, add(&ids, mirror(2.0)));
    let file = session.document().to_file(None).unwrap();
    let opened = Document::from_file(&file).unwrap();
    assert_eq!(&opened, session.document());

    let clip = session.copy(&ids[1..]).unwrap();
    let json = serde_json::to_string(&clip).unwrap();
    assert_eq!(
        serde_json::from_str::<crate::clip::Clip>(&json).unwrap(),
        clip
    );
    let offset = [0.0, 0.0, 3.0];
    run(&mut session, Command::PasteObjects { clip, offset });
    let new = *session.document().selection().first().unwrap();
    let infos = session.document().object_infos().unwrap();
    let info = infos.iter().find(|info| info.id == new).unwrap();
    assert_eq!((info.size, info.modifiers.len()), ([5.0, 1.0, 1.0], 1));
}

#[test]
fn the_history_keeps_only_some_results_and_loses_no_step() {
    let steps = |session: &mut Session, ids: &[ObjectId]| {
        run(session, add(ids, mirror(2.0)));
        for step in 1..=20 {
            let modifier = mirror(2.0 + step as f32);
            let (objects, index) = (ids.to_vec(), 0);
            let set = Command::SetModifier {
                objects,
                index,
                modifier,
            };
            run(session, set);
        }
        session.steps().done.len()
    };
    let scene = || {
        let mut document = Document::default();
        let ball = Shape::Icosphere {
            radius: 1.0,
            subdivisions: 4,
        };
        let ball = ball.mesh().unwrap();
        let id = document.add_mesh_object("shape.icosphere", ball, Default::default());
        (document, [id])
    };
    let (document, ids) = scene();
    assert_eq!(steps(&mut Session::new(document), &ids), 21);
    let (document, ids) = scene();
    let bytes = 5 * document.mesh_of(ids[0]).unwrap().bytes_beyond(None);
    let limits = HistoryLimits {
        results: bytes,
        ..HistoryLimits::default()
    };
    let mut session = Session::with_limits(document, limits);
    assert_eq!(steps(&mut session, &ids), 21);
    let end = session.document().clone();
    // The last few are still there, the others come back when somebody goes there.
    let counts: Vec<_> = (0..21)
        .map(|_| calculated(|| drop(session.undo().unwrap().unwrap())))
        .collect();
    let kept = counts.iter().take_while(|&&count| count == 0).count();
    assert!((1..5).contains(&kept), "{counts:?}");
    assert_eq!(counts[kept..20], vec![1; 20 - kept]);
    // At once it is only the one where this ends.
    let again = calculated(|| drop(session.walk(21).unwrap().unwrap()));
    assert!(again <= 1, "{again}");
    assert_eq!(session.document(), &end);
}
