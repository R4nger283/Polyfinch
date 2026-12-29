use super::*;
use crate::arrange::Axis;
use crate::command::Command;
use crate::edit::{Combining, ElementKind, Elements, SelectHow};
use crate::errands::Calculator;
use crate::file::version_for;
use crate::io::ExportOptions;
use crate::modifiers::Beside;
use crate::picking::Ray;
use crate::session::{Change, HistoryLimits, Session};
use crate::shapes::Shape;
use crate::transform::Transform;

fn run(session: &mut Session, command: Command) -> Change {
    session.execute(command).unwrap()
}

/// A cube of this size whose base stands around `position`.
fn cube(session: &mut Session, size: f32, position: [f32; 3]) -> ObjectId {
    let shape = Shape::Cube { size };
    run(session, Command::add(shape, position));
    *session.document().selection().first().unwrap()
}

/// As high as `cube` of 1 m and longer, so that it goes right through.
fn rod(session: &mut Session, x: f32) -> ObjectId {
    let id = cube(session, 1.0, [x, 0.0, -0.5]);
    let scale = [0.2, 0.2, 2.0];
    let transform = Transform {
        position: [x, 0.0, -0.5],
        scale,
        ..Transform::default()
    };
    let object = id;
    run(session, Command::SetTransform { object, transform });
    id
}

fn set_hole(session: &mut Session, objects: &[ObjectId], hole: bool) -> Change {
    let objects = objects.to_vec();
    run(session, Command::SetHole { objects, hole })
}

fn group(session: &mut Session, objects: &[ObjectId]) {
    let (objects, text) = (objects.to_vec(), String::new());
    run(session, Command::CreateGroup { objects, text });
}

fn ungroup(session: &mut Session, objects: &[ObjectId]) {
    let objects = objects.to_vec();
    run(session, Command::DissolveGroups { objects });
}

fn combine(with: Option<ObjectId>, how: Combining) -> Modifier {
    Modifier::Combine { with, how }
}

fn add(objects: &[ObjectId], modifier: Modifier) -> Command {
    let objects = objects.to_vec();
    Command::AddModifier { objects, modifier }
}

fn shift(objects: &[ObjectId], offset: [f32; 3]) -> Command {
    let objects = objects.to_vec();
    Command::MoveObjects { objects, offset }
}

/// Of what is shown, in the world.
fn volume(document: &Document, id: ObjectId) -> f64 {
    let transform = document.object(id).unwrap().transform;
    let mesh = document.mesh_of(id).unwrap();
    let place = |point: &u32| {
        glam::DVec3::from(
            transform
                .apply(mesh.points()[*point as usize])
                .map(f64::from),
        )
    };
    let fan = |face: &[u32]| {
        let corners: Vec<_> = face.iter().map(place).collect();
        let pairs = corners[1..].windows(2);
        pairs
            .map(|pair| corners[0].dot(pair[0].cross(pair[1])))
            .sum::<f64>()
    };
    mesh.faces().map(fan).sum::<f64>() / 6.0
}

#[track_caller]
fn assert_volume(session: &Session, id: ObjectId, expected: f64) {
    let found = volume(session.document(), id);
    assert!(
        (found - expected).abs() < 1e-5,
        "{found} instead of {expected}"
    );
}

fn role(session: &Session, id: ObjectId) -> Role {
    session.document().roles()[&id]
}

fn problem(session: &Session, id: ObjectId) -> Option<ModifierProblem> {
    session.document().modifier_reports(id).unwrap()[0].problem
}

/// A cube of 1 m with a rod of 0.04 m² through it, which is a hole. They are in one group.
fn pierced() -> (Session, ObjectId, ObjectId) {
    let mut session = Session::default();
    let block = cube(&mut session, 1.0, [0.0; 3]);
    let hole = rod(&mut session, 0.0);
    set_hole(&mut session, &[hole], true);
    group(&mut session, &[block, hole]);
    (session, block, hole)
}

const THROUGH: f64 = 0.04;

#[test]
fn a_hole_cuts_what_is_in_its_group() {
    let mut session = Session::default();
    let block = cube(&mut session, 1.0, [0.0; 3]);
    let hole = rod(&mut session, 0.0);
    set_hole(&mut session, &[hole], true);
    assert_eq!(role(&session, hole), Role::Hole);
    assert_volume(&session, block, 1.0);

    group(&mut session, &[block, hole]);
    assert_eq!(role(&session, hole), Role::Tool);
    assert_eq!(role(&session, block), Role::Solid);
    assert_volume(&session, block, 1.0 - THROUGH);
    // The hole itself keeps its shape.
    assert_volume(&session, hole, 2.0 * THROUGH);

    set_hole(&mut session, &[hole], false);
    assert_volume(&session, block, 1.0);
    session.undo().unwrap();
    assert_volume(&session, block, 1.0 - THROUGH);
    ungroup(&mut session, &[block, hole]);
    assert_volume(&session, block, 1.0);
    assert_eq!(role(&session, hole), Role::Hole);
    session.undo().unwrap();
    assert_volume(&session, block, 1.0 - THROUGH);
}

#[test]
fn the_window_hears_of_everything_that_a_hole_changes() {
    let (mut session, block, hole) = pierced();
    let shown = |session: &Session| session.document().evaluated(block).unwrap().id;
    let change = run(&mut session, shift(&[hole], [0.2, 0.0, 0.0]));
    assert_eq!(change.changed_objects, [block, hole]);
    assert_eq!(change.changed_meshes, [shown(&session)]);
    assert_volume(&session, block, 1.0 - THROUGH);
    // Half of it stands out at the side.
    run(&mut session, shift(&[hole], [0.3, 0.0, 0.0]));
    assert_volume(&session, block, 1.0 - THROUGH / 2.0);
    // Without the block it is only a hole again, although nothing about itself has changed.
    let delete = Command::DeleteObjects {
        objects: vec![block],
    };
    let change = run(&mut session, delete);
    assert_eq!(change.changed_objects, [block, hole]);
    assert_eq!(role(&session, hole), Role::Hole);
}

#[test]
fn a_hole_beside_an_object_says_so() {
    let (mut session, block, hole) = pierced();
    let uncut = |session: &Session| {
        let infos = session.document().object_infos().unwrap();
        infos.iter().find(|info| info.id == block).unwrap().uncut
    };
    assert_eq!(uncut(&session), None);
    let is_seen = |session: &Session, id: ObjectId| {
        let infos = session.document().object_infos().unwrap();
        infos.iter().find(|info| info.id == id).unwrap().seen
    };
    let select = |session: &mut Session, objects: Vec<ObjectId>| {
        run(session, Command::SetSelection { objects });
    };
    select(&mut session, vec![block]);
    assert!(!is_seen(&session, hole));
    run(&mut session, shift(&[hole], [5.0, 0.0, 0.0]));
    assert_eq!(uncut(&session), Some(ModifierProblem::NotTouching));
    assert_volume(&session, block, 1.0);
    // Nobody could bring it back otherwise.
    assert!(is_seen(&session, hole));
    assert_eq!(role(&session, hole), Role::Tool);

    // The same for the partner of an effect.
    ungroup(&mut session, &[block, hole]);
    set_hole(&mut session, &[hole], false);
    run(
        &mut session,
        add(&[block], combine(Some(hole), Combining::Cut)),
    );
    select(&mut session, vec![block]);
    assert!(is_seen(&session, hole));
    run(&mut session, shift(&[hole], [-5.0, 0.0, 0.0]));
    assert_volume(&session, block, 1.0 - THROUGH);
    assert!(!is_seen(&session, hole));
}

#[test]
fn a_hole_reaches_the_next_group_with_something_solid() {
    let mut session = Session::default();
    let block = cube(&mut session, 1.0, [0.0; 3]);
    let other = cube(&mut session, 1.0, [3.0, 0.0, 0.0]);
    let outside = cube(&mut session, 1.0, [0.0, 0.0, 0.5]);
    let holes = [-0.3, 0.3].map(|x| rod(&mut session, x));
    set_hole(&mut session, &holes, true);
    group(&mut session, &holes);
    group(&mut session, &[block, other, holes[0], holes[1]]);
    assert_volume(&session, block, 1.0 - 2.0 * THROUGH);
    assert_volume(&session, other, 1.0);
    assert_volume(&session, outside, 1.0);
    // What it cuts is in an inner group, and the outer one is left alone.
    group(&mut session, &[block, other, holes[0], holes[1], outside]);
    assert_volume(&session, block, 1.0 - 2.0 * THROUGH);
    assert_volume(&session, outside, 1.0);
}

#[test]
fn a_hidden_hole_still_cuts() {
    let (mut session, block, hole) = pierced();
    let objects = vec![hole];
    let visible = false;
    run(&mut session, Command::SetVisible { objects, visible });
    assert_volume(&session, block, 1.0 - THROUGH);
}

#[test]
fn a_hole_with_effects_cuts_with_all_of_it() {
    let (mut session, block, hole) = pierced();
    let row = Modifier::Repeat {
        count: 2,
        beside: Beside::Right,
        gap: [0.5, 0.0, 0.0],
        join: true,
    };
    // The gap is in the measure of the rod, which is a fifth as wide.
    run(&mut session, add(&[hole], row));
    assert_volume(&session, block, 1.0 - 2.0 * THROUGH);
    // The hole goes through the whole of what effects make of the block.
    let row = Modifier::Repeat {
        count: 2,
        beside: Beside::Top,
        gap: [0.0; 3],
        join: true,
    };
    run(&mut session, add(&[block], row));
    assert_volume(&session, block, 2.0 - 3.0 * THROUGH);
}

#[test]
fn what_is_open_cannot_be_cut_and_says_so() {
    let mut session = Session::default();
    let shape = Shape::Plane {
        size: 1.0,
        segments: 1,
    };
    let position = [0.0, 0.0, 0.2];
    run(&mut session, Command::add(shape, position));
    let sheet = *session.document().selection().first().unwrap();
    let block = cube(&mut session, 1.0, [0.0; 3]);
    let hole = rod(&mut session, 0.0);
    set_hole(&mut session, &[hole], true);
    group(&mut session, &[sheet, block, hole]);
    let infos = session.document().object_infos().unwrap();
    let uncut = |id: ObjectId| infos.iter().find(|info| info.id == id).unwrap().uncut;
    assert_eq!(uncut(sheet), Some(ModifierProblem::NotClosed));
    assert_eq!(uncut(block), None);
    assert_volume(&session, block, 1.0 - THROUGH);
    // An open hole does not keep the others from cutting.
    set_hole(&mut session, &[sheet], true);
    let infos = session.document().object_infos().unwrap();
    let uncut = infos.iter().find(|info| info.id == block).unwrap().uncut;
    assert_eq!(uncut, Some(ModifierProblem::PartnerNotClosed));
    assert_volume(&session, block, 1.0 - THROUGH);
}

#[test]
fn an_object_can_be_cut_out_joined_or_shared() {
    let mut session = Session::default();
    let block = cube(&mut session, 1.0, [0.0; 3]);
    let other = cube(&mut session, 1.0, [0.5, 0.0, 0.0]);
    run(&mut session, add(&[block], combine(None, Combining::Cut)));
    assert_eq!(problem(&session, block), Some(ModifierProblem::NoPartner));
    let set = |how| Command::SetModifier {
        objects: vec![block],
        index: 0,
        modifier: combine(Some(other), how),
    };
    let expected = [
        (Combining::Cut, 0.5),
        (Combining::Join, 1.5),
        (Combining::Overlap, 0.5),
    ];
    for (how, expected) in expected {
        run(&mut session, set(how));
        assert_volume(&session, block, expected);
        assert_eq!(role(&session, other), Role::Tool);
        assert_eq!(problem(&session, block), None);
    }
    run(&mut session, shift(&[other], [0.25, 0.0, 0.0]));
    assert_volume(&session, block, 0.25);
    run(&mut session, shift(&[other], [5.0, 0.0, 0.0]));
    assert_eq!(problem(&session, block), Some(ModifierProblem::NotTouching));
    assert_volume(&session, block, 1.0);

    // Only while it is switched on.
    let switch_off = Command::SetModifierEnabled {
        objects: vec![block],
        index: 0,
        enabled: false,
    };
    run(&mut session, switch_off);
    assert_eq!(role(&session, other), Role::Solid);
    session.undo().unwrap();
    let delete = Command::DeleteObjects {
        objects: vec![other],
    };
    run(&mut session, delete);
    assert_eq!(problem(&session, block), Some(ModifierProblem::NoPartner));
}

#[test]
fn nothing_gives_itself_its_shape() {
    let mut session = Session::default();
    let [a, b, c] = [0.0, 0.3, 0.6].map(|x| cube(&mut session, 1.0, [x, 0.0, 0.0]));
    let mut refused = |command: Command| session.execute(command).unwrap_err();
    let cut = |with| combine(Some(with), Combining::Cut);
    assert_eq!(refused(add(&[a], cut(a))), CoreError::ShapesItself);
    assert_eq!(refused(add(&[a, b], cut(b))), CoreError::ShapesItself);
    let missing = ObjectId(99);
    assert_eq!(
        refused(add(&[a], cut(missing))),
        CoreError::ObjectNotFound(missing)
    );

    run(&mut session, add(&[a], cut(b)));
    run(&mut session, add(&[b], cut(c)));
    assert_eq!(
        session.execute(add(&[c], cut(a))),
        Err(CoreError::ShapesItself)
    );
    // While one of them is off it is no circle, and then it cannot be switched on again.
    let switch = |enabled| Command::SetModifierEnabled {
        objects: vec![a],
        index: 0,
        enabled,
    };
    run(&mut session, switch(false));
    run(&mut session, add(&[c], cut(a)));
    assert_eq!(session.execute(switch(true)), Err(CoreError::ShapesItself));
}

#[test]
fn a_circle_through_a_group_does_no_harm() {
    let (mut session, block, hole) = pierced();
    ungroup(&mut session, &[block, hole]);
    run(
        &mut session,
        add(&[hole], combine(Some(block), Combining::Overlap)),
    );
    assert_volume(&session, hole, THROUGH);
    let onlooker = cube(&mut session, 1.0, [0.3, 0.0, 0.0]);
    run(
        &mut session,
        add(&[onlooker], combine(Some(block), Combining::Cut)),
    );
    group(&mut session, &[block, hole]);
    assert_eq!(problem(&session, hole), Some(ModifierProblem::Circle));
    let uncut = session.document().hole_problem(block);
    assert_eq!(uncut, Some(ModifierProblem::Circle));
    assert_volume(&session, block, 1.0);
    // Whoever only looks at the circle goes on.
    assert_volume(&session, onlooker, 0.3);
    ungroup(&mut session, &[block, hole]);
    assert_volume(&session, hole, THROUGH);
}

#[test]
fn copies_refer_to_copies() {
    let mut session = Session::default();
    let block = cube(&mut session, 1.0, [0.0; 3]);
    let other = cube(&mut session, 1.0, [0.5, 0.0, 0.0]);
    run(
        &mut session,
        add(&[block], combine(Some(other), Combining::Cut)),
    );
    let copy = |objects: &[ObjectId]| Command::DuplicateObjects {
        objects: objects.to_vec(),
        offset: [0.0, 5.0, 0.0],
        linked: false,
    };
    run(&mut session, copy(&[block, other]));
    let new: Vec<_> = session.document().selection().iter().copied().collect();
    let partner = |session: &Session, id| {
        let object = session.document().object(id).unwrap();
        object.modifiers[0].modifier.partner()
    };
    assert_eq!(partner(&session, new[0]), Some(new[1]));
    assert_volume(&session, new[0], 0.5);
    // Alone it stays with the old one, which is too far away.
    run(&mut session, copy(&[block]));
    let alone = *session.document().selection().first().unwrap();
    assert_eq!(partner(&session, alone), Some(other));

    let clip = session.copy(&[block, other]).unwrap();
    let paste = Command::PasteObjects {
        clip,
        offset: [0.0, -5.0, 0.0],
    };
    run(&mut session, paste);
    let new: Vec<_> = session.document().selection().iter().copied().collect();
    assert_eq!(partner(&session, new[0]), Some(new[1]));
    assert_volume(&session, new[0], 0.5);
    let clip = session.copy(&[block]).unwrap();
    let offset = [0.0; 3];
    run(&mut session, Command::PasteObjects { clip, offset });
    let new = *session.document().selection().first().unwrap();
    assert_eq!(partner(&session, new), None);
}

#[test]
fn a_file_keeps_holes_and_partners() {
    let (mut session, block, hole) = pierced();
    let other = cube(&mut session, 1.0, [0.5, 0.0, 0.0]);
    run(
        &mut session,
        add(&[block], combine(Some(other), Combining::Cut)),
    );
    let file = session.save(None).unwrap();
    let mut opened = Session::default();
    opened.open(&file).unwrap();
    assert_eq!(opened.document(), session.document());
    assert_volume(&opened, block, volume(session.document(), block));
    assert_eq!(role(&opened, hole), Role::Tool);

    // A version that knows nothing of holes would show solid rods.
    let mut only_hole = Session::default();
    let id = cube(&mut only_hole, 1.0, [0.0; 3]);
    assert_eq!(version_for(only_hole.document()), 1);
    set_hole(&mut only_hole, &[id], true);
    assert_eq!(version_for(only_hole.document()), 2);
}

#[test]
fn a_step_that_becomes_permanent_leaves_its_partner_hidden() {
    let mut session = Session::default();
    let block = cube(&mut session, 1.0, [0.0; 3]);
    let other = cube(&mut session, 1.0, [0.5, 0.0, 0.0]);
    let third = cube(&mut session, 1.0, [-0.75, 0.0, 0.0]);
    run(
        &mut session,
        add(&[block], combine(Some(other), Combining::Cut)),
    );
    run(
        &mut session,
        add(&[block], combine(Some(third), Combining::Cut)),
    );
    assert_volume(&session, block, 0.25);
    let permanent = |index| Command::MakeModifierPermanent {
        objects: vec![block],
        index,
    };
    run(&mut session, permanent(0));
    assert_volume(&session, block, 0.25);
    let is_visible = |session: &Session, id| session.document().object(id).unwrap().visible;
    assert!(!is_visible(&session, other));
    assert!(is_visible(&session, third), "it is still at work");
    run(&mut session, permanent(0));
    assert_volume(&session, block, 0.25);
    assert!(!is_visible(&session, third));
}

#[test]
fn joining_cuts_the_holes_for_good() {
    // In a group they are cut already, without one they are not.
    for is_grouped in [true, false] {
        let (mut session, block, hole) = pierced();
        if !is_grouped {
            ungroup(&mut session, &[block, hole]);
        }
        let objects = vec![block, hole];
        run(
            &mut session,
            Command::JoinObjects {
                objects,
                into: hole,
            },
        );
        let document = session.document();
        assert_eq!(document.object_ids().collect::<Vec<_>>(), [hole]);
        assert_eq!(role(&session, hole), Role::Solid);
        assert_volume(&session, hole, 1.0 - THROUGH);
    }
    // Holes alone make one hole.
    let mut session = Session::default();
    let holes = [0.0, 3.0].map(|x| cube(&mut session, 1.0, [x, 0.0, 0.0]));
    set_hole(&mut session, &holes, true);
    let (objects, into) = (holes.to_vec(), holes[0]);
    run(&mut session, Command::JoinObjects { objects, into });
    assert_eq!(role(&session, holes[0]), Role::Hole);
    assert_volume(&session, holes[0], 2.0);
}

#[test]
fn joining_what_is_being_edited_keeps_only_numbers_that_still_mean_the_same() {
    let chosen = Elements::Faces([1, 2, 3].into());
    let nothing = Elements::none(ElementKind::Faces);
    let join_while_editing = |session: &mut Session, objects: [ObjectId; 2], into| {
        let kind = ElementKind::Faces;
        run(session, Command::StartEditing { object: into, kind });
        let (elements, how) = (chosen.clone(), SelectHow::Replace);
        run(session, Command::SelectElements { elements, how });
        let objects = objects.to_vec();
        run(session, Command::JoinObjects { objects, into });
        Elements::clone(&session.document().edit().unwrap().elements)
    };
    let mut session = Session::default();
    let blocks = [0.0, 3.0].map(|x| cube(&mut session, 1.0, [x, 0.0, 0.0]));
    let kept = join_while_editing(&mut session, blocks, blocks[1]);
    assert_eq!(kept, chosen);
    // The hole itself is gone, and what it has cut has other parts.
    for of_block in [false, true] {
        let (mut session, block, hole) = pierced();
        let into = if of_block { block } else { hole };
        let kept = join_while_editing(&mut session, [block, hole], into);
        assert_eq!(kept, nothing, "into the block: {of_block}");
    }
}

#[test]
fn joining_leaves_what_others_still_need() {
    let mut session = Session::default();
    let blocks = [0.0, 1.0, 2.0].map(|x| cube(&mut session, 1.0, [x, 0.0, 0.0]));
    let hole = rod(&mut session, 0.5);
    set_hole(&mut session, &[hole], true);
    group(&mut session, &[blocks[0], blocks[1], blocks[2], hole]);
    let join = Command::JoinObjects {
        objects: vec![blocks[0], hole],
        into: blocks[0],
    };
    run(&mut session, join);
    assert_volume(&session, blocks[0], 1.0 - THROUGH / 2.0);
    assert_volume(&session, blocks[1], 1.0 - THROUGH / 2.0);
    assert_eq!(role(&session, hole), Role::Tool);
}

#[test]
fn only_the_model_counts() {
    let (mut session, block, hole) = pierced();
    let options = |objects: Option<Vec<ObjectId>>| ExportOptions {
        format: "stl".into(),
        objects,
        ..ExportOptions::default()
    };
    let document = session.document();
    let alone = document.export(&options(Some(vec![block]))).unwrap();
    assert_eq!(document.export(&options(None)).unwrap(), alone);
    let only_hole = document.export(&options(Some(vec![hole])));
    assert_eq!(only_hole, Err(CoreError::NothingToExport));
    let ground = Command::DropToGround {
        objects: vec![block, hole],
    };
    run(&mut session, shift(&[block, hole], [0.0, 0.0, 3.0]));
    run(&mut session, ground);
    let bounds = session.document().exact_bounds(block).unwrap().unwrap();
    assert!(
        bounds.min[2].abs() < 1e-6,
        "the rod reaches further down: {bounds:?}"
    );
    // On its own it is measured like everything else.
    let alone = Command::DropToGround {
        objects: vec![hole],
    };
    run(&mut session, alone);
    let bounds = session.document().exact_bounds(hole).unwrap().unwrap();
    assert!(bounds.min[2].abs() < 1e-6, "{bounds:?}");
}

#[test]
fn a_tool_can_only_be_hit_while_nothing_else_is_selected() {
    let (mut session, block, hole) = pierced();
    let down = Ray {
        origin: [0.0, 0.0, 10.0],
        direction: [0.0, 0.0, -1.0],
    };
    let hit = |session: &Session| {
        session
            .document()
            .ray_query(down)
            .unwrap()
            .map(|hit| hit.object)
    };
    let objects = vec![block];
    run(&mut session, Command::SetSelection { objects });
    assert_eq!(hit(&session), None, "it looks through the hole");
    // As right after grouping: the result is seen, not what made it.
    let objects = vec![block, hole];
    run(&mut session, Command::SetSelection { objects });
    assert_eq!(hit(&session), None);
    let objects = vec![hole];
    run(&mut session, Command::SetSelection { objects });
    assert_eq!(hit(&session), Some(hole));
    let infos = session.document().object_infos().unwrap();
    assert!(infos.iter().all(|info| info.seen));
}

#[test]
fn an_object_with_a_hole_can_be_edited() {
    let (mut session, block, _) = pierced();
    let kind = ElementKind::Points;
    run(
        &mut session,
        Command::StartEditing {
            object: block,
            kind,
        },
    );
    let elements = Elements::Points((0..8).collect());
    let how = SelectHow::Replace;
    run(&mut session, Command::SelectElements { elements, how });
    let double = Command::ResizeElements {
        factor: [2.0, 1.0, 1.0],
        pivot: [0.0; 3],
        soft: None,
    };
    run(&mut session, double);
    assert_volume(&session, block, 2.0 - THROUGH);
    let info = &session.document().object_infos().unwrap()[0];
    assert_eq!((info.source_min[0], info.source_max[0]), (-1.0, 1.0));
}

#[test]
fn an_exact_size_counts_with_what_is_cut_off() {
    let mut session = Session::default();
    let block = cube(&mut session, 1.0, [0.0; 3]);
    // Takes everything from 0.25 on.
    let hole = cube(&mut session, 2.0, [1.25, 0.0, -0.5]);
    set_hole(&mut session, &[hole], true);
    group(&mut session, &[block, hole]);
    let size = [0.5, 2.0, 1.0];
    run(
        &mut session,
        Command::SetSize {
            object: block,
            size,
        },
    );
    let info = &session.document().object_infos().unwrap()[0];
    let is_close = info
        .size
        .iter()
        .zip(size)
        .all(|(a, b)| (a - b).abs() < 1e-4);
    assert!(is_close, "{:?}", info.size);
}

/// Every answer that the session asks for, one after the other.
fn answer_all(session: &mut Session, calculator: &mut Calculator) -> usize {
    let mut count = 0;
    while let Some(question) = session.next_errand().unwrap() {
        let answer = match calculator.answer(&question.to_vec()[..]).unwrap() {
            Some(answer) => answer,
            None => {
                session.abandon_errand();
                let question = session.next_errand().unwrap().unwrap();
                calculator.answer(&question.to_vec()[..]).unwrap().unwrap()
            }
        };
        session.finish_errand(&answer.to_vec()[..]).unwrap();
        count += 1;
        assert!(count < 100, "it never ends");
    }
    count
}

#[test]
fn one_result_waits_for_another() {
    let (at_once, block, hole) = {
        let (mut session, block, hole) = pierced();
        run(&mut session, add(&[hole], row()));
        (session, block, hole)
    };
    let (mut later, ..) = pierced();
    later.let_effects_wait(0);
    run(&mut later, add(&[hole], row()));
    // The block still shows the hole as it was.
    assert_volume(&later, block, 1.0 - THROUGH);
    let mut calculator = Calculator::default();
    assert_eq!(answer_all(&mut later, &mut calculator), 2);
    assert_volume(&later, block, 1.0 - 2.0 * THROUGH);
    assert_eq!(later.document(), at_once.document());

    // The steps before get theirs as well when somebody goes there.
    later.undo().unwrap();
    assert_volume(&later, block, 1.0 - THROUGH);
    later.redo().unwrap();
    assert_volume(&later, block, 1.0 - 2.0 * THROUGH);
    assert_eq!(answer_all(&mut later, &mut calculator), 0);
}

fn row() -> Modifier {
    Modifier::Repeat {
        count: 2,
        beside: Beside::Right,
        gap: [0.5, 0.0, 0.0],
        join: true,
    }
}

#[test]
fn a_command_that_reads_results_waits_for_the_whole_chain() {
    let (mut session, block, hole) = pierced();
    session.let_effects_wait(0);
    run(&mut session, add(&[hole], row()));
    let align = Command::DropToGround {
        objects: vec![block],
    };
    run(&mut session, align);
    assert_volume(&session, block, 1.0 - 2.0 * THROUGH);
    assert_eq!(session.next_errand(), Ok(None));
}

#[test]
fn what_becomes_permanent_has_the_finished_partner_in_it() {
    let mut session = Session::default();
    let block = cube(&mut session, 1.0, [0.0; 3]);
    let other = cube(&mut session, 1.0, [0.5, 0.0, 0.0]);
    session.let_effects_wait(0);
    run(&mut session, add(&[other], row()));
    run(
        &mut session,
        add(&[block], combine(Some(other), Combining::Join)),
    );
    let permanent = Command::MakeModifierPermanent {
        objects: vec![block],
        index: 0,
    };
    run(&mut session, permanent);
    // Half of its own and two of the others.
    assert_volume(&session, block, 2.5);
}

#[test]
fn what_comes_while_something_is_tried_out_is_not_lost() {
    let (mut session, block, hole) = pierced();
    session.let_effects_wait(0);
    run(&mut session, add(&[hole], row()));
    let question = session.next_errand().unwrap().unwrap();
    session.preview(shift(&[block], [0.0, 0.0, 9.0])).unwrap();
    let mut calculator = Calculator::default();
    let answer = calculator.answer(&question.to_vec()[..]).unwrap().unwrap();
    session.finish_errand(&answer.to_vec()[..]).unwrap();
    session.cancel();
    answer_all(&mut session, &mut calculator);
    assert_volume(&session, block, 1.0 - 2.0 * THROUGH);
}

#[test]
fn a_dragged_partner_is_sent_alone() {
    let mut session = Session::default();
    let shape = Shape::Sphere {
        radius: 1.0,
        segments: 64,
        rings: 64,
    };
    let position = [0.0; 3];
    run(&mut session, Command::add(shape, position));
    let ball = *session.document().selection().first().unwrap();
    let block = cube(&mut session, 1.0, [0.0; 3]);
    session.let_effects_wait(0);
    run(
        &mut session,
        add(&[ball], combine(Some(block), Combining::Cut)),
    );
    let mut calculator = Calculator::default();
    let first = session.next_errand().unwrap().unwrap();
    let answer = calculator.answer(&first.to_vec()[..]).unwrap().unwrap();
    session.finish_errand(&answer.to_vec()[..]).unwrap();
    run(&mut session, shift(&[block], [0.1, 0.0, 0.0]));
    let second = session.next_errand().unwrap().unwrap();
    assert!(
        second.length() * 20 < first.length(),
        "{} after {}",
        second.length(),
        first.length()
    );
    let answer = calculator.answer(&second.to_vec()[..]).unwrap().unwrap();
    session.finish_errand(&answer.to_vec()[..]).unwrap();
    assert!(problem(&session, ball).is_none());
    // Another copy has nothing of it.
    run(&mut session, shift(&[block], [0.1, 0.0, 0.0]));
    let mut other = Calculator::default();
    assert_eq!(answer_all(&mut session, &mut other), 1);
}

#[test]
fn a_journal_brings_everything_back() {
    let limits = HistoryLimits::default();
    let mut session = Session::with_limits(Document::default(), limits);
    let block = cube(&mut session, 1.0, [0.0; 3]);
    let hole = rod(&mut session, 0.1);
    set_hole(&mut session, &[hole], true);
    group(&mut session, &[block, hole]);
    run(&mut session, shift(&[hole], [0.1, 0.0, 0.0]));
    let align = Command::AlignObjects {
        objects: vec![block, hole],
        axis: Axis::X,
        to: crate::arrange::AlignTo::Min,
        anchor: None,
    };
    // One group is one thing, and one thing cannot be lined up.
    assert!(session.execute(align).is_err());
    let journal = session.take_journal();
    let mut again = Session::default();
    again.recover(None, &journal).unwrap();
    assert_eq!(again.document(), session.document());
}

#[test]
fn the_room_of_what_is_turned_is_measured_at_its_points() {
    let mut document = Document::default();
    let disc = Shape::Cylinder {
        radius: 0.5,
        height: 0.2,
        segments: 128,
    };
    let turned = Transform::default().with_degrees([0.0, 0.0, 45.0]);
    let disc = document.add_mesh_object("shape.cylinder", disc.mesh().unwrap(), turned.unwrap());
    // The box around its turned box would be as wide as the diagonal of a square.
    let [width, depth, height] = document.room_of(&[disc]).unwrap();
    assert!((width - 1.0).abs() < 1e-3 && (depth - 1.0).abs() < 1e-3);
    assert!((height - 0.2).abs() < 1e-6);
    // What has just been deleted takes none, and a hole only if there is nothing else.
    let gone = ObjectId(99);
    assert_eq!(document.room_of(&[gone]), Ok([0.0; 3]));
    let mut session = Session::new(document);
    let far = cube(&mut session, 1.0, [9.0, 0.0, 0.0]);
    set_hole(&mut session, &[far], true);
    let room = |ids: &[ObjectId]| session.document().room_of(ids).unwrap();
    assert_eq!(room(&[disc, far, gone]), [width, depth, height]);
    assert_eq!(room(&[far]), [1.0; 3]);
}
