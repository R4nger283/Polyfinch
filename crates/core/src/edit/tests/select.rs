//! Choosing by a trait, by likeness, along the shortest way, and every n-th.

use super::*;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

fn by_trait(which: ElementTrait) -> Command {
    Command::SelectTrait { which, angle: 0.5 }
}

fn similar(by: SimilarBy) -> Command {
    let (difference, angle) = (0.01, 0.02);
    Command::SelectSimilar {
        by,
        difference,
        angle,
    }
}

fn every(step: u32, first: u32) -> Command {
    Command::SelectEvery { step, first }
}

/// Editing this mesh, with this selected.
fn with(mesh: MeshData, elements: Elements) -> Session {
    let mut session = edit(mesh, Transform::default());
    select(&mut session, elements);
    session
}

/// What the command selects in a new session. It must not change the mesh.
fn finds(mesh: &MeshData, kind: ElementKind, command: Command) -> Result<Elements, CoreError> {
    let mut session = edit(mesh.clone(), Transform::default());
    run(&mut session, Command::SelectKind { kind });
    let before = self::mesh(&session).clone();
    session.execute(command)?;
    check(session.document());
    assert_eq!(*self::mesh(&session), before);
    Ok(selected(&session).clone())
}

/// The first face with so many corners.
fn face_of(mesh: &MeshData, corners: usize) -> u32 {
    let mut faces = (0..).zip(mesh.faces());
    faces.find(|(_, face)| face.len() == corners).unwrap().0
}

#[test]
fn parts_are_found_by_their_traits() {
    use ElementTrait::{CrowdedEdges, Loose, ManySided, OpenEdges, SharpEdges, Triangles};
    let sheet = plane_grid(2.0, 3).unwrap();
    let count = |mesh, kind, which| finds(mesh, kind, by_trait(which)).map(|found| found.len());
    assert_eq!(count(&sheet, EDGES, OpenEdges), Ok(12));
    // The kind stays where it can show them.
    let points = finds(&sheet, POINTS, by_trait(OpenEdges)).unwrap();
    assert_eq!((points.kind(), points.len()), (POINTS, 12));
    let edges = finds(&sheet, FACES, by_trait(OpenEdges)).unwrap();
    assert_eq!((edges.kind(), edges.len()), (EDGES, 12));

    let fan = three_at_one_edge();
    let crowded = finds(&fan, EDGES, by_trait(CrowdedEdges));
    assert_eq!(crowded, Ok(Elements::Edges(vec![[0, 1]])));
    assert_eq!(count(&fan, EDGES, OpenEdges), Ok(6));
    assert_eq!(count(&fan, POINTS, Triangles), Ok(3));

    let parts = with_loose_parts();
    let wires = finds(&parts, FACES, by_trait(Loose));
    assert_eq!(wires, Ok(Elements::Edges(vec![[2, 4], [4, 5]])));
    // Point 2 also belongs to the square.
    let points = finds(&parts, POINTS, by_trait(Loose));
    assert_eq!(points, Ok(Elements::Points(vec![4, 5, 6])));

    // A wire from corner to corner of a cube: its ends alone would be the corners.
    let body = cube(1.0).unwrap().with_loose_edges(vec![[0, 6]]).unwrap();
    for kind in [POINTS, EDGES, FACES] {
        let wire = finds(&body, kind, by_trait(Loose));
        assert_eq!(wire, Ok(Elements::Edges(vec![[0, 6]])), "{kind:?}");
    }

    let round = cylinder();
    let many = finds(&round, FACES, by_trait(ManySided)).unwrap();
    assert_eq!(many.len(), 2);
    // Its walls bend by 30 degrees, the rims by 90.
    let sharp = |angle| {
        let which = SharpEdges;
        finds(&round, EDGES, Command::SelectTrait { which, angle }).map(|found| found.len())
    };
    assert_eq!(sharp(0.6), Ok(24));
    assert_eq!(sharp(0.5), Ok(36));
    assert_eq!(sharp(FRAC_PI_2), Err(CoreError::NothingFound));
    assert_eq!(count(&hourglass(), EDGES, SharpEdges), Ok(24));
}

/// This many cubes in a row, with one wall between two of them.
fn rooms(count: u32) -> MeshData {
    let points = (0..=count).flat_map(|x| {
        let corners = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        corners.map(|[y, z]| [x as f32, y, z])
    });
    // The first one looks out on the other side.
    let walls = (1..=count).map(|x| [0, 1, 2, 3].map(|corner| 4 * x + corner));
    let walls = std::iter::once([3, 2, 1, 0]).chain(walls);
    let sides = (0..count).flat_map(|x| {
        [[0, 1], [1, 2], [2, 3], [3, 0]].map(|[a, b]| [a, b, b + 4, a + 4].map(|it| 4 * x + it))
    });
    let corners: Vec<u32> = walls.chain(sides).flatten().collect();
    let starts = (0..=corners.len() as u32 / 4).map(|face| 4 * face);
    MeshData::new(points.collect(), starts.collect(), corners).unwrap()
}

#[test]
fn walls_inside_of_a_body_are_found() {
    let inside = by_trait(ElementTrait::InteriorFaces);
    let walls = Ok(Elements::Faces(vec![1, 2]));
    for kind in [POINTS, EDGES, FACES] {
        assert_eq!(finds(&rooms(3), kind, inside.clone()), walls, "{kind:?}");
    }
    // Without them it is one hollow body.
    let mut session = edit(rooms(3), Transform::default());
    run(&mut session, inside.clone());
    run(&mut session, Command::DeleteElements {});
    let hollow = session.document().edit_info().unwrap().unwrap();
    assert_eq!((hollow.faces, hollow.open_edges), (14, 0));

    // One crowded edge is not enough, and neither is a wall that hangs on three sides.
    let open = |mesh| {
        let mut session = edit(mesh, Transform::default());
        assert_eq!(fails(&mut session, inside.clone()), CoreError::NothingFound);
    };
    open(three_at_one_edge());
    open(rooms(1));
    let mut session = edit(rooms(2), Transform::default());
    select(&mut session, Elements::Faces(vec![3]));
    run(&mut session, Command::DeleteElements {});
    assert_eq!(fails(&mut session, inside), CoreError::NothingFound);
}

#[test]
fn searching_is_a_step_that_can_be_adjusted() {
    let round = cylinder();
    let (cap, wall) = (face_of(&round, 12), face_of(&round, 4));
    let mut session = with(round, Elements::Faces(vec![cap]));
    let like_it = |angle| Command::SelectSimilar {
        by: SimilarBy::Direction,
        difference: 0.0,
        angle,
    };
    select(&mut session, Elements::Faces(vec![wall]));
    let steps = session.depth();
    run(&mut session, like_it(FRAC_PI_4));
    assert_eq!(selected(&session).len(), 3);
    assert_eq!(session.history().adjustable, Some(like_it(FRAC_PI_4)));
    // From the clicked face again, not from what was found.
    session.adjust_last(like_it(1.1)).unwrap();
    assert_eq!(selected(&session).len(), 5);
    // Also back to where only that one is left, and from there again.
    session.adjust_last(like_it(0.0)).unwrap();
    assert_eq!(*selected(&session), Elements::Faces(vec![wall]));
    assert_eq!(session.history().adjustable, Some(like_it(0.0)));
    assert_eq!(session.depth(), steps + 1);
    let error = session.adjust_last(like_it(9.0)).unwrap_err();
    assert_eq!(error, CoreError::AngleOutOfRange);
    session.adjust_last(like_it(1.1)).unwrap();
    assert_eq!(selected(&session).len(), 5);
    // As a command of its own it is still told that there is nothing more.
    let error = fails(&mut session, by_trait(ElementTrait::Loose));
    assert_eq!(error, CoreError::NothingFound);
    assert_eq!(session.depth(), steps + 1);

    // Clicks afterwards are a step again, and cannot be adjusted.
    select(&mut session, Elements::Faces(vec![cap]));
    select(&mut session, Elements::Faces(vec![wall, cap]));
    assert_eq!(session.depth(), steps + 2);
    assert_eq!(session.history().adjustable, None);
    session.undo().unwrap();
    assert_eq!(selected(&session).len(), 5);
    session.undo().unwrap();
    assert_eq!(*selected(&session), Elements::Faces(vec![wall]));
}

#[test]
fn searching_keeps_what_can_be_redone_and_comes_back_after_a_crash() {
    let mut session = edit(rooms(2), Transform::default());
    run(&mut session, Command::SetFacesSmooth { smooth: true });
    session.undo().unwrap();
    let redo = session.history().redo;
    assert!(redo.is_some());
    run(&mut session, by_trait(ElementTrait::InteriorFaces));
    let sharp = by_trait(ElementTrait::SharpEdges);
    session.adjust_last(sharp.clone()).unwrap();
    assert_eq!(selected(&session).kind(), EDGES);
    assert_eq!(session.history().redo, redo);

    let mut other = Session::default();
    let recovery = other.recover(None, &session.take_journal()).unwrap();
    assert_eq!(recovery.lost, 0);
    assert_eq!(other.document(), session.document());
    assert_eq!(other.history().adjustable, Some(sharp));
    for session in [&mut session, &mut other] {
        session.undo().unwrap();
        assert!(selected(session).is_empty());
    }
}

#[test]
fn a_search_that_was_adjusted_to_nothing_after_saving_comes_back_as_well() {
    let round = cylinder();
    let wall = face_of(&round, 4);
    let mut session = with(round, Elements::Faces(vec![wall]));
    let like_it = |angle| Command::SelectSimilar {
        by: SimilarBy::Direction,
        difference: 0.0,
        angle,
    };
    run(&mut session, like_it(FRAC_PI_4));
    // The journal goes on from the file, so it does not know the search.
    let file = session.save(None).unwrap();
    session.mark_saved();
    session.adjust_last(like_it(0.0)).unwrap();
    assert_eq!(*selected(&session), Elements::Faces(vec![wall]));
    session.adjust_last(like_it(0.001)).unwrap();
    run(&mut session, inset(0.01));

    let mut other = Session::default();
    let journal = session.take_journal();
    let recovery = other.recover(Some(&file), &journal).unwrap();
    assert_eq!(recovery.lost, 0);
    assert_eq!(other.document(), session.document());
}

#[test]
fn what_is_not_there_changes_nothing() {
    let mut session = edit_cube();
    for which in [
        ElementTrait::OpenEdges,
        ElementTrait::CrowdedEdges,
        ElementTrait::Loose,
        ElementTrait::InteriorFaces,
        ElementTrait::Triangles,
        ElementTrait::ManySided,
    ] {
        let error = fails(&mut session, by_trait(which));
        assert_eq!(error, CoreError::NothingFound, "{which:?}");
    }
    for angle in [-0.1, 2.0, f32::NAN] {
        let which = ElementTrait::SharpEdges;
        let error = fails(&mut session, Command::SelectTrait { which, angle });
        assert_eq!(error, CoreError::AngleOutOfRange);
    }
    run(&mut session, by_trait(ElementTrait::SharpEdges));
    let error = fails(&mut session, by_trait(ElementTrait::SharpEdges));
    assert_eq!(error, CoreError::NothingChanges);
}

#[test]
fn angles_and_sizes_are_those_in_the_world() {
    // A roof that is much flatter when its object is.
    let points = vec![
        [0.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
        [-1.0, 0.0, 0.0],
        [-1.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
    ];
    let roof = MeshData::new(points, vec![0, 4, 8], vec![0, 1, 3, 2, 1, 0, 4, 5]).unwrap();
    let flat = Transform {
        scale: [1.0, 1.0, 0.1],
        ..Transform::default()
    };
    let flat = flat.with_degrees([10.0, 20.0, 30.0]).unwrap();
    let ridge = by_trait(ElementTrait::SharpEdges);
    let mut session = edit(roof.clone(), Transform::default());
    run(&mut session, ridge.clone());
    assert_eq!(*selected(&session), Elements::Edges(vec![[0, 1]]));
    let mut session = edit(roof, flat);
    assert_eq!(fails(&mut session, ridge), CoreError::NothingFound);

    // A cube of 2 x 0.5 x 1.5 m: only opposite faces are equally large.
    let mut session = edit(cube(1.0).unwrap(), crooked());
    select(&mut session, Elements::Faces(vec![1]));
    run(&mut session, similar(SimilarBy::Size));
    assert_eq!(*selected(&session), Elements::Faces(vec![0, 1]));
    run(&mut session, Command::SelectKind { kind: EDGES });
    let edge = topology_edge(&session, 0);
    select(&mut session, Elements::Edges(vec![edge]));
    run(&mut session, similar(SimilarBy::Size));
    assert_eq!(selected(&session).len(), 4);
}

fn topology_edge(session: &Session, edge: u32) -> [u32; 2] {
    Topology::of(mesh(session)).ends(edge)
}

#[test]
fn similar_faces_edges_and_points_are_found() {
    let round = cylinder();
    let cap = face_of(&round, 12);
    let wall = face_of(&round, 4);
    let found = |mesh: &MeshData, elements, command| {
        let mut session = with(mesh.clone(), elements);
        run(&mut session, command);
        selected(&session).len()
    };
    let faces = |face| Elements::Faces(vec![face]);
    for by in [SimilarBy::Size, SimilarBy::Count] {
        assert_eq!(found(&round, faces(cap), similar(by)), 2, "{by:?}");
        assert_eq!(found(&round, faces(wall), similar(by)), 12, "{by:?}");
    }
    // Up is not down. Within 45 degrees of a wall lie one more on each side, and that far away
    // from it the caps do not begin yet.
    let mut session = with(round.clone(), faces(cap));
    let error = fails(&mut session, similar(SimilarBy::Direction));
    assert_eq!(error, CoreError::NothingChanges);
    let near = Command::SelectSimilar {
        by: SimilarBy::Direction,
        difference: 0.0,
        angle: FRAC_PI_4,
    };
    assert_eq!(found(&round, faces(wall), near), 3);

    // The upright edges, whichever way they run.
    let topology = Topology::of(&round);
    let is_upright = |&[a, b]: &[u32; 2]| {
        let [a, b] = [a, b].map(|point| round.points()[point as usize]);
        (a[2] - b[2]).abs() > 0.5
    };
    let upright = *topology.edges().iter().find(|it| is_upright(it)).unwrap();
    let edges = Elements::Edges(vec![upright]);
    let command = similar(SimilarBy::Direction);
    assert_eq!(found(&round, edges, command), 12);

    // On a sheet of 3 x 3: the corners have two edges, the inner points four.
    let sheet = plane_grid(1.0, 3).unwrap();
    let corner = Elements::Points(vec![0]);
    assert_eq!(found(&sheet, corner, similar(SimilarBy::Count)), 4);
    let mut session = with(sheet, Elements::Points(vec![0]));
    let error = fails(&mut session, similar(SimilarBy::Size));
    assert_eq!(error, CoreError::NeedsEdges);
    select(&mut session, Elements::none(POINTS));
    let error = fails(&mut session, similar(SimilarBy::Count));
    assert_eq!(error, CoreError::NoElements);
    for difference in [-0.1, 1.5, f32::NAN] {
        let by = SimilarBy::Size;
        let command = Command::SelectSimilar {
            by,
            difference,
            angle: 0.0,
        };
        let error = fails(&mut session, command);
        assert!(matches!(error, CoreError::ValueOutOfRange { .. }));
    }
}

fn place_of(session: &Session, point: u32) -> [f32; 3] {
    mesh(session).points()[point as usize]
}

fn point_at(mesh: &MeshData, x: f32, y: f32) -> u32 {
    let is_there = |it: &[f32; 3]| (it[0] - x).abs() < 1e-4 && (it[1] - y).abs() < 1e-4;
    mesh.points().iter().position(is_there).unwrap() as u32
}

#[test]
fn the_shortest_way_joins_two_parts() {
    let sheet = plane_grid(1.0, 4).unwrap();
    let ends = [point_at(&sheet, -0.5, -0.5), point_at(&sheet, 0.5, 0.5)];
    let mut session = with(sheet.clone(), Elements::Points(ends.to_vec()));
    run(&mut session, Command::SelectPath {});
    let Elements::Points(way) = selected(&session).clone() else {
        panic!("points expected")
    };
    // Eight steps, never far from the straight line between both.
    assert_eq!(way.len(), 9);
    for point in way {
        let [x, y, _] = place_of(&session, point);
        assert!((x - y).abs() < 0.26, "{x} {y}");
    }

    // Between two edges, with both of them.
    let topology = Topology::of(&sheet);
    let edge = |ax, ay, bx, by| {
        let ends = [point_at(&sheet, ax, ay), point_at(&sheet, bx, by)];
        topology.ends(topology.edge_between(ends[0], ends[1]).unwrap())
    };
    let ends = [edge(-0.5, 0.0, -0.25, 0.0), edge(0.25, 0.0, 0.5, 0.0)];
    let mut session = with(sheet.clone(), Elements::Edges(ends.to_vec()));
    run(&mut session, Command::SelectPath {});
    assert_eq!(selected(&session).len(), 4);

    // From the bottom of a cube over one side to the top.
    let mut session = with(cube(1.0).unwrap(), Elements::Faces(vec![0, 1]));
    run(&mut session, Command::SelectPath {});
    assert_eq!(selected(&session).len(), 3);
    let error = fails(&mut session, Command::SelectPath {});
    assert_eq!(error, CoreError::NeedsTwo);
}

#[test]
fn lengths_along_the_way_are_those_in_the_world() {
    // From one side of a sheet to the other, with a hill in between.
    let over_the_hill = |scale| {
        let transform = Transform {
            scale,
            ..Transform::default()
        };
        let sheet = plane_grid(1.0, 2).unwrap();
        let middle = point_at(&sheet, 0.0, 0.0);
        let mut session = edit(sheet, transform);
        select(&mut session, Elements::Points(vec![middle]));
        run(
            &mut session,
            Command::MoveElements {
                offset: [0.0, 0.0, 0.4],
                soft: None,
            },
        );
        let mesh = mesh(&session);
        let ends = [point_at(mesh, -0.5, 0.0), point_at(mesh, 0.5, 0.0)];
        select(&mut session, Elements::Points(ends.to_vec()));
        run(&mut session, Command::SelectPath {});
        let Elements::Points(way) = selected(&session) else {
            panic!("points expected")
        };
        way.contains(&middle)
    };
    assert!(over_the_hill([1.0, 1.0, 1.0]));
    // The hill in the middle is 40 cm high now while the way around it is short.
    assert!(!over_the_hill([1.0, 0.1, 1.0]));
}

#[test]
fn separate_parts_have_no_way_between_them() {
    let two = together(&[cube(1.0).unwrap(), plane_grid(1.0, 1).unwrap()]);
    let mut session = with(two, Elements::Points(vec![0, 8]));
    let error = fails(&mut session, Command::SelectPath {});
    assert_eq!(error, CoreError::NotConnected);
    // Through the point in which two cubes meet lead edges but no surface.
    let mut session = with(hourglass(), Elements::Points(vec![0, 13]));
    run(&mut session, Command::SelectPath {});
    assert_eq!(selected(&session).len(), 7);
    let mut session = with(hourglass(), Elements::Faces(vec![0, 7]));
    let error = fails(&mut session, Command::SelectPath {});
    assert_eq!(error, CoreError::NotConnected);
    // Along a wire, and over an edge with three faces.
    let mut session = with(with_loose_parts(), Elements::Points(vec![0, 5]));
    run(&mut session, Command::SelectPath {});
    assert_eq!(selected(&session).len(), 5);
    let mut session = with(three_at_one_edge(), Elements::Faces(vec![0, 2]));
    let error = fails(&mut session, Command::SelectPath {});
    assert_eq!(error, CoreError::NothingChanges);
}

#[test]
fn every_second_one_stays_selected() {
    // Around the rim of a cylinder.
    let round = cylinder();
    let cap = face_of(&round, 12);
    let rim = Elements::Faces(vec![cap]).turned_into(EDGES, &Topology::of(&round));
    let touch = |session: &Session| {
        let Elements::Edges(edges) = selected(session) else {
            panic!("edges expected")
        };
        let ends: HashSet<_> = edges.iter().flatten().collect();
        ends.len() < 2 * edges.len()
    };
    let mut session = with(round.clone(), rim.clone());
    run(&mut session, every(2, 0));
    assert_eq!(selected(&session).len(), 6);
    assert!(!touch(&session));
    for (step, first, left) in [(3, 0, 4), (4, 0, 3), (2, 1, 6), (2, 7, 6), (12, 0, 1)] {
        let mut session = with(round.clone(), rim.clone());
        run(&mut session, every(step, first));
        assert_eq!(selected(&session).len(), left, "{step} {first}");
    }

    // Rungs of a ladder do not touch each other and still have an order.
    let upright = Topology::of(&round);
    let upright = upright.edges().iter().filter(|ends| {
        let [a, b] = ends.map(|point| round.points()[point as usize]);
        (a[2] - b[2]).abs() > 0.5
    });
    let mut session = with(round.clone(), Elements::Edges(upright.copied().collect()));
    run(&mut session, every(3, 0));
    assert_eq!(selected(&session).len(), 4);
}

#[test]
fn a_row_is_counted_by_place_and_not_by_number() {
    // A line of points whose numbers run criss-cross.
    let order = [3, 0, 5, 1, 4, 2];
    let mut points = vec![[0.0; 3]; 6];
    for (place, &point) in order.iter().enumerate() {
        points[point as usize] = [place as f32, 0.0, 0.0];
    }
    let mesh = MeshData::new(points, vec![0], vec![]).unwrap();
    let edges = order.windows(2).map(|pair| [pair[0], pair[1]]).collect();
    let mesh = mesh.with_loose_edges(edges).unwrap();
    let mut session = edit(mesh, Transform::default());
    select(&mut session, Elements::Points((0..6).collect()));
    run(&mut session, every(2, 0));
    assert_eq!(*selected(&session), Elements::Points(vec![3, 4, 5]));

    // A sheet becomes a chessboard.
    let sheet = plane_grid(1.0, 4).unwrap();
    let mut session = with(sheet, Elements::Faces((0..16).collect()));
    run(&mut session, every(2, 0));
    let Elements::Faces(faces) = selected(&session) else {
        panic!("faces expected")
    };
    let mesh = self::mesh(&session);
    let color = |&face: &u32| {
        let corners = mesh.face(face as usize).unwrap().iter();
        let of = |axis: usize| {
            let low = corners
                .clone()
                .map(|&point| mesh.points()[point as usize][axis]);
            ((low.fold(f32::INFINITY, f32::min) + 0.5) * 4.0).round() as u32
        };
        (of(0) + of(1)) % 2
    };
    assert_eq!(faces.len(), 8);
    assert!(faces.iter().all(|face| color(face) == color(&faces[0])));
}

#[test]
fn impossible_steps_are_refused() {
    let mut session = edit_cube();
    assert_eq!(fails(&mut session, every(2, 0)), CoreError::NoElements);
    select(&mut session, Elements::Faces(vec![0]));
    for step in [0, 1, 1001] {
        let error = fails(&mut session, every(step, 0));
        assert!(matches!(error, CoreError::ValueOutOfRange { .. }));
    }
    assert_eq!(fails(&mut session, every(2, 0)), CoreError::NothingChanges);
    assert_eq!(fails(&mut session, every(2, 1)), CoreError::NothingFound);
}

#[test]
fn with_a_mirror_both_sides_are_chosen_alike() {
    let mut session = edit(plane_grid(1.0, 4).unwrap(), Transform::default());
    run(&mut session, Command::SetMirror { on: true });
    let sheet = mesh(&session).clone();
    let ends = [point_at(&sheet, 0.25, -0.5), point_at(&sheet, 0.5, 0.25)];
    select(&mut session, Elements::Points(ends.to_vec()));
    run(&mut session, Command::SelectPath {});
    let edit = session.document().edit_info().unwrap().unwrap();
    assert_eq!(edit.selected, 10);
    run(&mut session, every(2, 0));
    let edit = session.document().edit_info().unwrap().unwrap();
    assert_eq!(edit.selected, 6);
}
