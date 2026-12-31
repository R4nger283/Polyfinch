//! What a window gets that shows the surface flat.

use std::collections::BTreeSet;

use super::*;
use crate::edit::FlatView;
use crate::unwrap::Layout;

fn laid_cube(layout: Layout) -> Session {
    let mut session = edit_cube();
    let objects = vec![session.document().edit().unwrap().object];
    run(&mut session, Command::UnwrapObjects { objects, layout });
    session
}

fn view(session: &Session) -> FlatView {
    session.document().flat_view().unwrap()
}

fn piece_at(session: &Session, place: [f64; 2], next: bool) -> Vec<u32> {
    session.document().piece_at(place, next).unwrap()
}

/// The middle of a face in the picture.
fn middle_of(session: &Session, face: usize) -> [f64; 2] {
    let places = mesh(session).uvs_of(face);
    let sum = places.iter().fold([0.0; 2], |sum, place| {
        [sum[0] + f64::from(place[0]), sum[1] + f64::from(place[1])]
    });
    sum.map(|all| all / places.len() as f64)
}

#[test]
fn a_surface_without_a_picture_has_nothing_to_show() {
    let session = edit_cube();
    assert_eq!(view(&session), FlatView::default());
    assert_eq!(piece_at(&session, [0.0; 2], false), Vec::<u32>::new());
}

#[test]
fn it_shows_only_what_is_being_edited() {
    let mut session = laid_cube(Layout::Square);
    run(&mut session, Command::StopEditing {});
    assert!(session.document().flat_view().is_err());
    assert!(session.document().piece_at([0.5; 2], false).is_err());
}

#[test]
fn every_edge_is_drawn_once_for_each_place_it_has() {
    // All six sides are pieces of their own.
    let mut session = laid_cube(Layout::Square);
    let apart = view(&session);
    assert_eq!(apart.info.layout, Some(Layout::Square));
    assert_eq!(apart.info.pieces, 6);
    assert_eq!(apart.outlines.len(), 6 * 4 * 4);
    assert!(apart.lines.is_empty() && apart.marked_counts.is_empty());
    assert_eq!(apart.info.selected, None);
    let bounds = apart.info.bounds.unwrap();
    for way in 0..2 {
        assert!(bounds.min[way] >= 0.0 && bounds.max[way] <= 1.0);
    }

    // Cut open like a paper box: five of the edges still hang together.
    let mesh = mesh(&session);
    let place = |point: u32| mesh.points()[point as usize];
    let mut seams = BTreeSet::new();
    for face in mesh.faces() {
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            let [[_, from, low], [_, to, high]] = [a, b].map(place);
            // The upright ones, and all but one at the top.
            let is_upright = low != high;
            let holds_the_lid = from < 0.0 && to < 0.0;
            if is_upright || (low > 0.5 && !holds_the_lid) {
                seams.insert([a.min(b), a.max(b)]);
            }
        }
    }
    assert_eq!(seams.len(), 7);
    let seams = seams.into_iter().collect();
    select(&mut session, Elements::Edges(seams));
    run(&mut session, Command::SetSeam { is_seam: true });
    let open = view(&session);
    assert_eq!(open.info.pieces, 1);
    assert_eq!(open.lines.len(), 5 * 4);
    assert_eq!(open.outlines.len(), 7 * 2 * 4);
}

#[test]
fn it_shows_where_the_selected_faces_are() {
    let mut session = laid_cube(Layout::Square);
    select(&mut session, Elements::Faces(vec![1, 4]));
    let view = view(&session);
    assert_eq!(view.marked_counts, [4, 4]);
    let expected = [1, 4].map(|face| mesh(&session).uvs_of(face)).concat();
    assert_eq!(view.marked_corners, expected.as_flattened());
    let selected = view.info.selected.unwrap();
    for way in 0..2 {
        let along = || expected.iter().map(|place| place[way]);
        assert_eq!(selected.min[way], along().fold(f32::INFINITY, f32::min));
        assert_eq!(selected.max[way], along().fold(f32::NEG_INFINITY, f32::max));
    }
}

#[test]
fn a_click_finds_the_piece_there() {
    let session = laid_cube(Layout::Square);
    for face in 0..6 {
        assert_eq!(
            piece_at(&session, middle_of(&session, face), false),
            [face as u32]
        );
        // There is nothing else to go on to.
        assert_eq!(
            piece_at(&session, middle_of(&session, face), true),
            [face as u32]
        );
    }
    for place in [[-0.1, 0.5], [2.0, 2.0], [f64::NAN, 0.0], [f64::INFINITY; 2]] {
        assert_eq!(
            piece_at(&session, place, false),
            Vec::<u32>::new(),
            "{place:?}"
        );
    }
}

#[test]
fn where_pieces_lie_on_each_other_a_second_click_goes_on() {
    let mut session = laid_cube(Layout::Pieces);
    assert_eq!(view(&session).info.layout, Some(Layout::Pieces));
    let mut seen: Vec<u32> = vec![];
    let mut faces = piece_at(&session, [0.0; 2], false);
    for _ in 0..6 {
        assert_eq!(faces.len(), 1);
        seen.extend(&faces);
        select(&mut session, Elements::Faces(faces.clone()));
        // The selected one is what a drag takes, whatever else lies there.
        assert_eq!(piece_at(&session, [0.1, 0.1], false), faces);
        faces = piece_at(&session, [0.0; 2], true);
    }
    assert_eq!(faces, seen[..1], "it begins again");
    seen.sort_unstable();
    assert_eq!(seen, [0, 1, 2, 3, 4, 5]);
}
