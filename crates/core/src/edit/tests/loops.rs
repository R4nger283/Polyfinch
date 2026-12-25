//! Lines and rows of edges: selecting, cutting and sliding them.

use super::*;
use crate::picking::Ray;

fn cut(edge: Option<[u32; 2]>, cuts: u32, slide: f32) -> Command {
    Command::CutLoop { edge, cuts, slide }
}

fn slide(amount: f32) -> Command {
    Command::SlideEdges { amount }
}

fn by(by: SelectBy) -> Command {
    Command::SelectBy { by }
}

fn start(mesh: MeshData, kind: ElementKind) -> Session {
    let mut session = edit(mesh, Transform::default());
    run(&mut session, Command::SelectKind { kind });
    session
}

/// The edge between two places.
fn edge_at(mesh: &MeshData, ends: [[f32; 3]; 2]) -> [u32; 2] {
    let number = |place: [f32; 3]| {
        let is_there =
            |point: &[f32; 3]| point.iter().zip(place).all(|(a, b)| (a - b).abs() < 1e-5);
        mesh.points().iter().position(is_there).unwrap() as u32
    };
    let [a, b] = ends.map(number);
    [a.min(b), a.max(b)]
}

fn marked_places(session: &Session) -> Vec<[f32; 3]> {
    let mesh = mesh(session);
    let topology = Topology::of(mesh);
    let points = selected(session).turned_into(POINTS, &topology);
    let Elements::Points(points) = points else {
        panic!("points expected")
    };
    points
        .iter()
        .map(|&point| mesh.points()[point as usize])
        .collect()
}

fn assert_all_at(session: &Session, axis: usize, place: f32) {
    let places = marked_places(session);
    assert!(!places.is_empty());
    for point in places {
        assert!((point[axis] - place).abs() < 1e-5, "{point:?}");
    }
}

/// A strip of quads that comes back to its beginning upside down.
fn moebius() -> MeshData {
    let count = 5_u32;
    let points = (0..count).flat_map(|step| {
        let around = step as f32 * std::f32::consts::TAU / count as f32;
        let (sin, cos) = (around / 2.0).sin_cos();
        [-0.3_f32, 0.3].map(|out| {
            let away = 1.0 + out * cos;
            [away * around.cos(), away * around.sin(), out * sin]
        })
    });
    let corners = (0..count).flat_map(|step| {
        let [a, b] = [2 * step, 2 * step + 1];
        match step + 1 == count {
            true => [a, b, 0, 1],
            false => [a, b, b + 2, a + 2],
        }
    });
    let starts = (0..=count).map(|face| 4 * face).collect();
    MeshData::new(points.collect(), starts, corners.collect()).unwrap()
}

/// Three quads in which a row turns around and crosses itself in the first one.
fn knot() -> MeshData {
    let points = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [2.0, 2.0, 1.0],
        [1.5, 1.5, 0.0],
    ];
    let corners = vec![0, 1, 2, 3, 3, 2, 5, 4, 5, 2, 1, 4];
    MeshData::new(points, vec![0, 4, 8, 12], corners).unwrap()
}

#[test]
fn a_cut_runs_around_a_cube() {
    let mut session = edit_cube();
    let around = edge_at(mesh(&session), [[-0.5, -0.5, 1.0], [0.5, -0.5, 1.0]]);
    run(&mut session, cut(Some(around), 1, 0.0));
    assert_eq!(counts(mesh(&session)), (12, 20, 10));
    assert!(is_closed(mesh(&session)));
    assert_near(volume(mesh(&session)), 1.0);
    // Faces were being selected, but the new line is made of edges.
    let Elements::Edges(edges) = selected(&session) else {
        panic!("edges expected")
    };
    assert_eq!(edges.len(), 4);
    assert_all_at(&session, 0, 0.0);
    session.undo().unwrap().unwrap();
    assert_eq!(*mesh(&session), cube(1.0).unwrap());

    // The order of the two points says which way is forwards.
    let [a, b] = around;
    let to_right = mesh(&session).points()[b as usize][0];
    run(&mut session, cut(Some([a, b]), 1, 0.5));
    assert_all_at(&session, 0, to_right * 0.5);
    session.undo().unwrap().unwrap();
    run(&mut session, cut(Some([b, a]), 1, 0.5));
    assert_all_at(&session, 0, -to_right * 0.5);
    session.undo().unwrap().unwrap();

    run(&mut session, cut(Some(around), 3, 0.0));
    assert_eq!(counts(mesh(&session)), (8 + 12, 12 + 24, 6 + 12));
    assert!(is_closed(mesh(&session)));
    let mut places: Vec<_> = marked_places(&session).iter().map(|it| it[0]).collect();
    places.sort_by(f32::total_cmp);
    places.dedup();
    assert_eq!(places, [-0.25, 0.0, 0.25]);
}

#[test]
fn a_cut_ends_where_the_quads_end() {
    // Straight through an open sheet.
    let mut session = start(plane_grid(3.0, 3).unwrap(), EDGES);
    let rim = edge_at(mesh(&session), [[-0.5, -1.5, 0.0], [0.5, -1.5, 0.0]]);
    run(&mut session, cut(Some(rim), 2, 0.0));
    assert_eq!(mesh(&session).face_count(), 9 + 3 * 2);
    assert_eq!(selected(&session).len(), 2 * 3);

    // Around a cylinder: the caps stay as they are.
    let mut session = start(cylinder(), EDGES);
    let upright = edge_at(mesh(&session), [[0.5, 0.0, 0.0], [0.5, 0.0, 1.0]]);
    run(&mut session, cut(Some(upright), 1, 0.0));
    assert_eq!(counts(mesh(&session)), (36, 60, 26));
    assert_eq!(selected(&session).len(), 12);
    assert_all_at(&session, 2, 0.5);
    assert!(is_closed(mesh(&session)));
    session.undo().unwrap().unwrap();

    // Down one side of it: the caps get one more corner.
    let topology = Topology::of(mesh(&session));
    let rims = topology.edges().iter().copied();
    let is_rim = |edge: &[u32; 2]| {
        let height = |point: u32| mesh(&session).points()[point as usize][2];
        edge.iter().all(|&point| height(point) > 0.9)
    };
    let rim = rims.clone().find(is_rim).unwrap();
    run(&mut session, cut(Some(rim), 1, 0.0));
    let corners = mesh(&session).faces().map(<[u32]>::len);
    assert_eq!(corners.filter(|&count| count == 13).count(), 2);
    assert_eq!(mesh(&session).face_count(), 15);
    assert!(is_closed(mesh(&session)));
}

#[test]
fn rows_that_cross_make_a_grid() {
    let mut session = start(plane_grid(1.0, 1).unwrap(), EDGES);
    run(&mut session, by(SelectBy::All));
    run(&mut session, cut(None, 2, 0.0));
    assert_eq!(counts(mesh(&session)), (16, 24, 9));
    assert_eq!(selected(&session).len(), 2 * 2 * 3);
    session.undo().unwrap().unwrap();
    run(&mut session, cut(None, 1, 0.5));
    assert_eq!(counts(mesh(&session)), (9, 12, 4));

    // All three rows of a cube.
    let mut session = edit_cube();
    run(&mut session, by(SelectBy::All));
    run(&mut session, cut(None, 1, 0.0));
    assert_eq!(counts(mesh(&session)), (26, 48, 24));
    assert!(is_closed(mesh(&session)));
    assert_near(volume(mesh(&session)), 1.0);
}

#[test]
fn a_row_may_be_twisted_or_cross_itself() {
    for (cuts, slide) in [(1, 0.0), (2, 0.0), (3, 0.4)] {
        let mut session = start(moebius(), EDGES);
        run(&mut session, cut(Some([0, 1]), cuts, slide));
        let faces = 5 * (cuts as usize + 1);
        assert_eq!(mesh(&session).face_count(), faces);

        let mut session = start(knot(), EDGES);
        run(&mut session, cut(Some([0, 1]), cuts, slide));
        let parts = cuts as usize + 1;
        assert_eq!(mesh(&session).face_count(), parts * parts + 2 * parts);
    }
}

#[test]
fn a_row_ends_at_an_edge_of_three_faces() {
    // Two quads side by side and a third one that stands on the edge between them.
    let points = vec![
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 1.0, 0.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
    ];
    let corners = vec![0, 2, 3, 1, 2, 4, 5, 3, 2, 3, 7, 6];
    let mesh_of_three = MeshData::new(points, vec![0, 4, 8, 12], corners).unwrap();
    let mut session = start(mesh_of_three, EDGES);
    run(&mut session, cut(Some([0, 1]), 1, 0.0));
    // The other two have five corners now.
    let mut sizes: Vec<_> = mesh(&session).faces().map(<[u32]>::len).collect();
    sizes.sort_unstable();
    assert_eq!(sizes, [4, 4, 5, 5]);
    session.undo().unwrap().unwrap();
    assert_eq!(
        fails(&mut session, cut(Some([2, 3]), 1, 0.0)),
        CoreError::NoQuads
    );
}

#[test]
fn a_cut_is_refused_with_a_reason() {
    let mut session = edit_cube();
    let refused = [
        (cut(None, 1, 0.0), CoreError::NeedsEdges),
        (
            cut(Some([0, 1]), 0, 0.0),
            CoreError::CutsOutOfRange { max: 100 },
        ),
        (
            cut(Some([0, 1]), 101, 0.0),
            CoreError::CutsOutOfRange { max: 100 },
        ),
        (cut(Some([0, 1]), 1, 1.0), CoreError::SlideOutOfRange),
        (cut(Some([0, 1]), 1, f32::NAN), CoreError::SlideOutOfRange),
        (cut(Some([0, 6]), 1, 0.0), CoreError::NoSuchElement),
        (cut(Some([0, 99]), 1, 0.0), CoreError::NoSuchElement),
    ];
    for (command, error) in refused {
        assert_eq!(fails(&mut session, command), error);
    }
    let mut session = start(three_at_one_edge(), EDGES);
    run(&mut session, by(SelectBy::All));
    assert_eq!(fails(&mut session, cut(None, 1, 0.0)), CoreError::NoQuads);
    let mut session = start(with_loose_parts(), EDGES);
    let wire = cut(Some([4, 5]), 1, 0.0);
    assert_eq!(fails(&mut session, wire), CoreError::NoQuads);
}

#[test]
fn a_line_of_edges_runs_on() {
    let count = |mesh: MeshData, ends: [[f32; 3]; 2], how| {
        let mut session = start(mesh, EDGES);
        let edge = edge_at(super::mesh(&session), ends);
        select(&mut session, Elements::Edges(vec![edge]));
        run(&mut session, by(how));
        selected(&session).len()
    };
    let sheet = || plane_grid(3.0, 3).unwrap();
    let rim = [[-0.5, -1.5, 0.0], [0.5, -1.5, 0.0]];
    let inner = [[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0]];
    // Around the open rim, straight across the middle, and the rungs of a ladder.
    assert_eq!(count(sheet(), rim, SelectBy::Loop), 12);
    assert_eq!(count(sheet(), inner, SelectBy::Loop), 3);
    assert_eq!(count(sheet(), inner, SelectBy::Ring), 4);

    let angle = std::f32::consts::TAU / 12.0;
    let (sin, cos) = angle.sin_cos();
    let top = [[0.5, 0.0, 1.0], [0.5 * cos, 0.5 * sin, 1.0]];
    let upright = [[0.5, 0.0, 0.0], [0.5, 0.0, 1.0]];
    assert_eq!(count(cylinder(), top, SelectBy::Loop), 12);
    assert_eq!(count(cylinder(), top, SelectBy::Ring), 2);
    assert_eq!(count(cylinder(), upright, SelectBy::Ring), 12);
    assert_eq!(count(cylinder(), upright, SelectBy::Loop), 1);

    // A wire and one of the edges that three faces share.
    let wire = [[1.0, 1.0, 0.0], [2.0, 1.0, 0.0]];
    assert_eq!(count(with_loose_parts(), wire, SelectBy::Loop), 2);
    let shared = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
    assert_eq!(count(three_at_one_edge(), shared, SelectBy::Loop), 1);
}

#[test]
fn a_row_of_faces_and_a_line_of_points_run_on_too() {
    let mut session = edit_cube();
    assert_eq!(fails(&mut session, by(SelectBy::Loop)), CoreError::NoLoop);
    select(&mut session, Elements::Faces(vec![1]));
    // One face alone lies in two rows.
    assert_eq!(fails(&mut session, by(SelectBy::Loop)), CoreError::NoLoop);
    select(&mut session, Elements::Faces(vec![1, 2]));
    run(&mut session, by(SelectBy::Loop));
    assert_eq!(selected(&session).len(), 4);

    let mut session = start(plane_grid(3.0, 3).unwrap(), POINTS);
    let inner = edge_at(mesh(&session), [[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0]]);
    select(&mut session, Elements::Points(inner.to_vec()));
    run(&mut session, by(SelectBy::Loop));
    assert_eq!(selected(&session).len(), 4);
    assert_all_at(&session, 1, -0.5);
    select(&mut session, Elements::Points(vec![inner[0]]));
    assert_eq!(fails(&mut session, by(SelectBy::Ring)), CoreError::NoLoop);
}

#[test]
fn a_line_slides_and_the_shape_stays() {
    let mut session = edit_cube();
    let around = edge_at(mesh(&session), [[-0.5, -0.5, 1.0], [0.5, -0.5, 1.0]]);
    run(&mut session, cut(Some(around), 1, 0.0));
    run(&mut session, slide(0.5));
    let place = marked_places(&session)[0][0];
    assert_near(f64::from(place.abs()), 0.25);
    assert_all_at(&session, 0, place);
    assert_near(volume(mesh(&session)), 1.0);
    // Back by a third of the longer way.
    run(&mut session, slide(-1.0 / 3.0));
    assert_all_at(&session, 0, 0.0);
    run(&mut session, slide(-1.0));
    assert_all_at(&session, 0, -2.0 * place);

    for (amount, error) in [
        (1.5, CoreError::SlideOutOfRange),
        (f32::NAN, CoreError::SlideOutOfRange),
        (0.0, CoreError::NothingChanges),
    ] {
        assert_eq!(fails(&mut session, slide(amount)), error);
    }
}

#[test]
fn neighbouring_lines_slide_the_same_way() {
    let mut session = edit_cube();
    let around = edge_at(mesh(&session), [[-0.5, -0.5, 1.0], [0.5, -0.5, 1.0]]);
    run(&mut session, cut(Some(around), 2, 0.0));
    run(&mut session, slide(0.5));
    let mut places: Vec<_> = marked_places(&session).iter().map(|it| it[0]).collect();
    places.sort_by(f32::total_cmp);
    let (low, high) = (f64::from(places[0]), f64::from(places[7]));
    // From −1/6 and 1/6: one of them to the middle, the other one halfway to the end.
    assert_near((low + high).abs(), 1.0 / 3.0);
    assert_near(high - low, 1.0 / 3.0);
}

#[test]
fn a_rim_slides_inwards_or_down() {
    let mut session = start(cylinder(), FACES);
    let cap = |face: &&[u32]| {
        let height = |&point: &u32| mesh(&session).points()[point as usize][2];
        face.len() == 12 && face.iter().all(|point| height(point) > 0.9)
    };
    let cap = mesh(&session).faces().position(|face| cap(&face)).unwrap() as u32;
    // The outline of a face is a line as well.
    select(&mut session, Elements::Faces(vec![cap]));
    let mut found = vec![];
    for amount in [0.5, -0.5] {
        run(&mut session, slide(amount));
        let place = marked_places(&session)[0];
        found.push((place[0].hypot(place[1]), place[2]));
        assert_all_at(&session, 2, place[2]);
        session.undo().unwrap().unwrap();
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let [(narrow, top), (wide, low)] = found[..] else {
        panic!("two results expected")
    };
    for (actual, expected) in [(narrow, 0.25), (top, 1.0), (wide, 0.5), (low, 0.5)] {
        assert_near(f64::from(actual), expected);
    }
}

#[test]
fn an_open_line_slides_with_its_ends_on_the_rim() {
    let mut session = start(plane_grid(3.0, 3).unwrap(), EDGES);
    let inner = edge_at(mesh(&session), [[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0]]);
    select(&mut session, Elements::Edges(vec![inner]));
    run(&mut session, by(SelectBy::Loop));
    run(&mut session, slide(0.5));
    let place = marked_places(&session)[0][1];
    assert_near(f64::from((place + 0.5).abs()), 0.5);
    assert_all_at(&session, 1, place);

    // The rim itself can only go inwards, and there it turns the corners evenly.
    let mut session = start(plane_grid(3.0, 1).unwrap(), EDGES);
    run(&mut session, by(SelectBy::All));
    let results = [0.5, -0.5].map(|amount| session.execute(slide(amount)).is_ok());
    assert_eq!(results.iter().filter(|&&worked| worked).count(), 1);
    let size = mesh(&session).bounds().unwrap().size();
    assert_near(f64::from(size[0]), 1.5);
    assert_near(f64::from(size[1]), 1.5);
}

#[test]
fn only_lines_slide() {
    let mut session = edit_cube();
    assert_eq!(fails(&mut session, slide(0.5)), CoreError::NeedsEdges);
    run(&mut session, by(SelectBy::All));
    assert_eq!(fails(&mut session, slide(0.5)), CoreError::CannotSlide);
    let mut session = start(three_at_one_edge(), EDGES);
    select(&mut session, Elements::Edges(vec![[0, 1]]));
    assert_eq!(fails(&mut session, slide(0.5)), CoreError::CannotSlide);
    let mut session = start(with_loose_parts(), EDGES);
    select(&mut session, Elements::Edges(vec![[4, 5]]));
    assert_eq!(fails(&mut session, slide(0.5)), CoreError::NothingChanges);
    let mut session = start(moebius(), EDGES);
    run(&mut session, cut(Some([0, 1]), 1, 0.0));
    run(&mut session, slide(0.3));
}

#[test]
fn cutting_again_uses_what_is_selected_now() {
    let mut session = edit_cube();
    let around = edge_at(mesh(&session), [[-0.5, -0.5, 1.0], [0.5, -0.5, 1.0]]);
    run(&mut session, cut(Some(around), 1, 0.0));
    let up = edge_at(mesh(&session), [[-0.5, -0.5, 0.0], [-0.5, -0.5, 1.0]]);
    select(&mut session, Elements::Edges(vec![up]));
    session.repeat_last().unwrap();
    check(session.document());
    assert_all_at(&session, 2, 0.5);
}

/// Looks straight down on the top of a cube that is `crooked`, at a place on it.
fn look_at(session: &Session, place: [f32; 3]) -> (Ray, Sight) {
    let document = session.document();
    let object = document.editing().unwrap().object;
    let transform = document.object(object).unwrap().transform;
    let [target, above] = [place, [place[0], place[1], place[2] + 3.0]]
        .map(|point| space::exact(transform.apply(point)));
    let direction = (target - above).normalize();
    let ray = Ray {
        origin: above.into(),
        direction: direction.into(),
    };
    let sight = Sight {
        eye: Some(above.into()),
        direction: direction.into(),
        through: false,
    };
    (ray, sight)
}

#[test]
fn a_place_on_the_screen_means_the_nearest_edge() {
    let mut session = edit(cube(1.0).unwrap(), crooked());
    // On the top, near the front edge and to the right of its middle.
    let (ray, sight) = look_at(&session, [0.2, -0.45, 1.0]);
    let hit = session.document().cut_query(ray, 0.01, sight).unwrap();
    let hit = hit.unwrap();
    let front = edge_at(mesh(&session), [[-0.5, -0.5, 1.0], [0.5, -0.5, 1.0]]);
    assert_eq!(hit.edge, front);
    // Once around: four pieces.
    assert_eq!(hit.line.len(), 8);
    assert_eq!(hit.line[0], hit.line[7]);
    let there = crooked().apply([0.0, -0.5, 1.0]).map(f64::from);
    for (actual, expected) in hit.rail.from.into_iter().zip(there) {
        assert_near(actual, expected);
    }

    let row = |kind| {
        let document = session.document();
        let hit = document.loop_query(ray, kind, 0.003, sight).unwrap();
        hit.map(|hit| hit.elements.len())
    };
    // The faces that the edge lies between, all around; no edge is within reach.
    assert_eq!((row(FACES), row(EDGES), row(POINTS)), (Some(4), None, None));
    let (ray, sight) = look_at(&session, [0.2, -0.499, 1.0]);
    let hit = session.document().loop_query(ray, EDGES, 0.01, sight);
    let Some(ElementHit { elements, .. }) = hit.unwrap() else {
        panic!("an edge is there")
    };
    assert_eq!(elements, Elements::Edges(vec![front]));

    // Beside the object there is nothing.
    let (ray, sight) = look_at(&session, [3.0, 0.0, 1.0]);
    assert_eq!(session.document().cut_query(ray, 0.01, sight), Ok(None));

    run(&mut session, cut(Some(front), 1, 0.0));
    let near = crooked().apply([0.0, -0.5, 1.0]).map(f64::from);
    let rail = session.document().slide_rail(near).unwrap().unwrap();
    let ends = [[0.5, -0.5, 1.0], [-0.5, -0.5, 1.0]].map(|it| crooked().apply(it));
    let away = |place: [f64; 3], end: [f32; 3]| {
        place
            .iter()
            .zip(end)
            .all(|(a, b)| (a - f64::from(b)).abs() < 1e-5)
    };
    let is_right = away(rail.forward, ends[0]) && away(rail.back, ends[1]);
    let is_left = away(rail.forward, ends[1]) && away(rail.back, ends[0]);
    assert!(is_right || is_left, "{rail:?}");
    run(&mut session, by(SelectBy::Nothing));
    assert_eq!(session.document().slide_rail(near), Ok(None));
}
