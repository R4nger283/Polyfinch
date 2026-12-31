//! Mirror editing.

use super::*;
use crate::edit::mirror::Mirror;

pub(super) fn mirrored(mesh: MeshData, kind: ElementKind) -> Session {
    let mut session = edit(mesh, Transform::default());
    run(&mut session, Command::SelectKind { kind });
    run(&mut session, Command::SetMirror { on: true });
    session
}

/// Every point, edge and face has its mirror image, and the faces look the same way in there. An
/// edge that looks sharp or soft does so on both sides.
pub(super) fn is_symmetric(mesh: &MeshData) -> bool {
    is_symmetric_but_for(mesh, &|_| false)
}

/// Without the faces and edges that `is_left_out` names by whether they lie in the mirror.
fn is_symmetric_but_for(mesh: &MeshData, is_left_out: &dyn Fn(bool) -> bool) -> bool {
    let topology = Topology::of(mesh);
    let mirror = Mirror::of(&topology);
    let is_left_out = |points: &[u32]| {
        let place = |&point: &u32| space::exact(mesh.points()[point as usize]);
        is_left_out(points.iter().map(place).all(|it| mirror.side_at(it) == 0.0))
    };
    let has_image = |face: u32| {
        let image = mirror.image_of_face(face);
        // In the mirror a face is its own image, from behind.
        image.is_some_and(|image| image == face || mirror.looks_alike(face, image))
            || is_left_out(topology.points(face))
    };
    (0..mesh.point_count() as u32).all(|point| mirror.image(point).is_some())
        && (0..mesh.face_count() as u32).all(has_image)
        && topology.edges().iter().all(|&[a, b]| {
            let image = mirror.image_of_edge([a, b]);
            let looks_alike = |[c, d]: [u32; 2]| mesh.edge_look(c, d) == mesh.edge_look(a, b);
            image.is_some_and(looks_alike) || is_left_out(&[a, b])
        })
}

/// The face, edge or point whose middle is there.
pub(super) fn at(session: &Session, kind: ElementKind, place: [f32; 3]) -> Elements {
    let mesh = mesh(session);
    let topology = Topology::of(mesh);
    let is_there = |points: &[u32]| {
        let sum = points.iter().fold([0.0; 3], |sum, &point| {
            std::array::from_fn(|axis| sum[axis] + mesh.points()[point as usize][axis])
        });
        (0..3).all(|axis| (sum[axis] / points.len() as f32 - place[axis]).abs() < 1e-4)
    };
    match kind {
        POINTS => {
            let mut points = 0..mesh.point_count() as u32;
            Elements::Points(vec![points.find(|&it| is_there(&[it])).unwrap()])
        }
        EDGES => {
            let mut edges = topology.edges().iter();
            Elements::Edges(vec![*edges.find(|ends| is_there(*ends)).unwrap()])
        }
        FACES => {
            let mut faces = (0..).zip(mesh.faces());
            Elements::Faces(vec![faces.find(|(_, face)| is_there(face)).unwrap().0])
        }
    }
}

pub(super) fn pick(session: &mut Session, kind: ElementKind, place: [f32; 3]) {
    let elements = at(session, kind, place);
    select(session, elements);
}

#[test]
fn both_sides_are_selected_but_only_one_leads() {
    let mut session = mirrored(cube(1.0).unwrap(), FACES);
    pick(&mut session, FACES, [-0.5, 0.0, 0.5]);
    let info = session.document().edit_info().unwrap().unwrap();
    assert!(info.mirror);
    assert_eq!(info.selected, 2);
    assert_eq!(info.middle, Some([-0.5, 0.0, 0.5]));
    assert_eq!(info.direction, Some([-1.0, 0.0, 0.0]));

    // Clicking the image selects the same two, and takes the lead.
    let right = at(&session, FACES, [0.5, 0.0, 0.5]);
    select(&mut session, right.clone());
    assert_eq!(*selected(&session), right);
    // Removing either one removes both.
    let elements = at(&session, FACES, [-0.5, 0.0, 0.5]);
    let how = SelectHow::Toggle;
    run(&mut session, Command::SelectElements { elements, how });
    assert!(selected(&session).is_empty());

    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, Command::SetMirror { on: false });
    assert_eq!(selected(&session).len(), 6);
}

#[test]
fn moving_turning_and_stretching_happen_on_both_sides() {
    let mut session = mirrored(cube(1.0).unwrap(), POINTS);
    pick(&mut session, POINTS, [-0.5, -0.5, 1.0]);
    let offset = [-0.25, -0.1, 0.5];
    run(&mut session, Command::MoveElements { offset, soft: None });
    at(&session, POINTS, [-0.75, -0.6, 1.5]);
    at(&session, POINTS, [0.75, -0.6, 1.5]);
    // What would go through the mirror stops in it.
    let offset = [2.0, 0.0, 0.0];
    run(&mut session, Command::MoveElements { offset, soft: None });
    let in_mirror = mesh(&session).points().iter().filter(|it| it[0] == 0.0);
    assert_eq!(in_mirror.count(), 2);

    let mut session = mirrored(cube(1.0).unwrap(), FACES);
    pick(&mut session, FACES, [0.5, 0.0, 0.5]);
    let pivot = [0.5, 0.0, 0.5];
    run(
        &mut session,
        Command::ResizeElements {
            factor: [1.0, 0.5, 0.5],
            pivot,
            soft: None,
        },
    );
    run(
        &mut session,
        Command::RotateElements {
            axis: [0.0, 1.0, 0.0],
            angle: 0.3,
            pivot,
            soft: None,
        },
    );
    assert!(is_symmetric(mesh(&session)));
    assert!(volume(mesh(&session)) < 0.9);
}

#[test]
fn points_in_the_mirror_stay_in_it() {
    let mut session = mirrored(plane_grid(1.0, 4).unwrap(), POINTS);
    pick(&mut session, POINTS, [0.0; 3]);
    let soft = Some(Soft {
        radius: 0.4,
        falloff: Falloff::Smooth,
        connected: false,
    });
    let offset = [0.3, 0.1, 0.2];
    run(&mut session, Command::MoveElements { offset, soft });
    at(&session, POINTS, [0.0, 0.1, 0.2]);
    assert!(is_symmetric(mesh(&session)));
}

#[test]
fn every_tool_keeps_both_sides_alike() {
    let sheet = || plane_grid(1.0, 4).unwrap();
    let shapes: [(MeshData, ElementKind, [f32; 3], Command); 14] = [
        (cube(1.0).unwrap(), FACES, [0.5, 0.0, 0.5], extrude(0.4)),
        (cube(1.0).unwrap(), FACES, [0.5, 0.0, 0.5], inset(0.2)),
        (
            sheet(),
            FACES,
            [0.375, 0.125, 0.0],
            Command::ExtrudeElements {
                distance: 0.4,
                way: ExtrudeWay::Together,
                direction: Some([1.0, 0.5, 2.0]),
            },
        ),
        (
            sheet(),
            EDGES,
            [0.5, 0.125, 0.0],
            Command::ExtrudeElements {
                distance: 0.4,
                way: ExtrudeWay::Together,
                direction: Some([1.0, 0.0, 1.0]),
            },
        ),
        (sheet(), POINTS, [-0.25, 0.25, 0.0], extrude(0.3)),
        (sheet(), FACES, [0.125, 0.125, 0.0], extrude(0.3)),
        (sheet(), FACES, [0.125, 0.125, 0.0], inset(0.05)),
        (
            sheet(),
            FACES,
            [0.375, 0.125, 0.0],
            Command::DeleteElements {},
        ),
        (
            sheet(),
            EDGES,
            [0.25, 0.125, 0.0],
            Command::DissolveElements {},
        ),
        (
            sheet(),
            FACES,
            [-0.375, 0.125, 0.0],
            Command::SubdivideElements { cuts: 2 },
        ),
        (
            sheet(),
            FACES,
            [0.375, 0.125, 0.0],
            Command::MergePoints {
                at: MergeAt::Center,
            },
        ),
        (
            sheet(),
            EDGES,
            [0.25, 0.125, 0.0],
            Command::SlideEdges { amount: 0.5 },
        ),
        (
            sheet(),
            EDGES,
            [-0.375, 0.25, 0.0],
            Command::CutLoop {
                edge: None,
                cuts: 1,
                slide: 0.5,
            },
        ),
        (sheet(), FACES, [0.375, 0.125, 0.0], Command::FlipFaces {}),
    ];
    for (mesh_before, kind, place, command) in shapes {
        let name = command.name();
        let mut session = mirrored(mesh_before, kind);
        pick(&mut session, kind, place);
        let before = mesh(&session).clone();
        run(&mut session, command);
        assert_ne!(*mesh(&session), before, "{name}");
        assert!(is_symmetric(mesh(&session)), "{name} at {place:?}");
    }
}

/// Shapes with the same on both sides of their middle.
fn even_shapes() -> Vec<MeshData> {
    let subdivided = |cuts| {
        let mut session = edit_cube();
        run(&mut session, Command::SelectBy { by: SelectBy::All });
        run(&mut session, Command::SubdivideElements { cuts });
        mesh(&session).clone()
    };
    let beside = |x: f32| {
        let cube = cube(1.0).unwrap();
        let points = cube
            .points()
            .iter()
            .map(|point| [point[0] + x, point[1], point[2]]);
        cube.with_points(points.collect()).unwrap()
    };
    let mut holes = mirrored(subdivided(3), FACES);
    for place in [
        [0.375, 0.375, 1.0],
        [0.125, 0.125, 0.0],
        [0.5, 0.125, 0.375],
    ] {
        pick(&mut holes, FACES, place);
        run(&mut holes, Command::DeleteElements {});
    }
    let round = [
        Shape::Cylinder {
            radius: 0.5,
            height: 1.0,
            segments: 8,
        },
        Shape::Sphere {
            radius: 0.5,
            segments: 8,
            rings: 5,
        },
    ];
    let mut shapes = vec![cube(1.0).unwrap(), subdivided(1), subdivided(2)];
    shapes.extend([4, 5].map(|squares| plane_grid(1.0, squares).unwrap()));
    shapes.extend(round.map(|shape| shape.mesh().unwrap()));
    shapes.extend([mesh(&holes).clone(), together(&[beside(1.0), beside(-1.0)])]);
    shapes
}

#[test]
fn a_line_slides_the_way_that_its_rail_shows() {
    let mut slid = 0;
    for shape in even_shapes() {
        assert!(is_symmetric(&shape));
        let topology = Topology::of(&shape);
        let edges = topology.edges().iter();
        for (&ends, by) in edges.flat_map(|ends| [(ends, None), (ends, Some(SelectBy::Loop))]) {
            for on in [false, true] {
                let mut session = edit(shape.clone(), Transform::default());
                run(&mut session, Command::SelectKind { kind: EDGES });
                run(&mut session, Command::SetMirror { on });
                select(&mut session, Elements::Edges(vec![ends]));
                if let Some(by) = by {
                    // Some edges do not run on.
                    let _ = session.execute(Command::SelectBy { by });
                }
                for end in ends {
                    let near = shape.points()[end as usize].map(f64::from);
                    let Some(rail) = session.document().slide_rail(near).unwrap() else {
                        let amount = 0.5;
                        assert!(session.execute(Command::SlideEdges { amount }).is_err());
                        continue;
                    };
                    let is_from = |point: &[f32; 3]| point.map(f64::from) == rail.from;
                    let from = shape.points().iter().position(is_from).unwrap();
                    for (amount, there) in [(0.5, rail.forward), (-0.5, rail.back)] {
                        let before = session.document().clone();
                        if session.execute(Command::SlideEdges { amount }).is_err() {
                            continue;
                        }
                        let now = mesh(&session).points()[from];
                        for axis in 0..3 {
                            let half = rail.from[axis].midpoint(there[axis]);
                            let away = (f64::from(now[axis]) - half).abs();
                            assert!(away < 1e-4, "{ends:?} {by:?} {on} {rail:?} {now:?}");
                        }
                        slid += 1;
                        session.undo().unwrap().unwrap();
                        assert_eq!(*session.document(), before);
                    }
                }
            }
        }
    }
    assert!(slid > 1000, "{slid}");
}

#[test]
fn a_line_that_slides_does_not_go_through_the_mirror() {
    let mut session = mirrored(cube(1.0).unwrap(), EDGES);
    // Along the front it runs into its own image.
    pick(&mut session, EDGES, [0.5, -0.5, 0.5]);
    let near = [0.5, -0.5, 1.0];
    let rail = session.document().slide_rail(near).unwrap().unwrap();
    let is_there = [rail.forward, rail.back].map(|end| end == [0.0, -0.5, 1.0]);
    let amount = match is_there {
        [true, false] => 1.0,
        [false, true] => -1.0,
        _ => panic!("{rail:?}"),
    };
    run(
        &mut session,
        Command::SlideEdges {
            amount: amount * 0.5,
        },
    );
    at(&session, EDGES, [0.25, -0.5, 0.5]);
    assert_near(volume(mesh(&session)), 0.75);
    session.undo().unwrap().unwrap();
    run(&mut session, Command::SlideEdges { amount });
    assert_near(volume(mesh(&session)), 0.5);
}

#[test]
fn a_line_in_the_mirror_cannot_leave_it() {
    let mut session = mirrored(plane_grid(1.0, 4).unwrap(), EDGES);
    pick(&mut session, EDGES, [0.0, 0.125, 0.0]);
    assert_eq!(session.document().slide_rail([0.0; 3]), Ok(None));
    let slide = Command::SlideEdges { amount: 0.5 };
    assert_eq!(fails(&mut session, slide), CoreError::NothingChanges);
}

#[test]
fn a_cut_through_an_edge_is_made_on_the_other_side_as_well() {
    let mut session = mirrored(plane_grid(1.0, 4).unwrap(), EDGES);
    let Elements::Edges(edges) = at(&session, EDGES, [0.375, 0.0, 0.0]) else {
        panic!("an edge was asked for");
    };
    run(
        &mut session,
        Command::CutLoop {
            edge: Some(edges[0]),
            cuts: 1,
            slide: 0.5,
        },
    );
    assert_eq!(mesh(&session).face_count(), 24);
    assert!(is_symmetric(mesh(&session)));
}

#[test]
fn an_object_without_sides_is_refused() {
    let one_sided = plane_grid(1.0, 1).unwrap();
    let points = one_sided.points().iter();
    let points = points.map(|&[x, y, z]| [x + 3.0, y, z]).collect();
    let mut session = edit(one_sided.with_points(points).unwrap(), Transform::default());
    let error = fails(&mut session, Command::SetMirror { on: true });
    assert_eq!(error, CoreError::NotSymmetric);
    let mut session = edit_cube();
    run(&mut session, Command::SetMirror { on: true });
    run(&mut session, Command::StopEditing {});
    let error = fails(&mut session, Command::SetMirror { on: true });
    assert_eq!(error, CoreError::NotEditing);
}

pub(super) fn any_even_tool() -> impl Strategy<Value = Command> {
    let small = || -0.2_f32..0.2;
    let far = || prop::array::uniform3(small());
    prop_oneof![
        3 => far().prop_map(|offset| Command::MoveElements { offset, soft: None }),
        2 => (far(), 0.1_f32..0.6).prop_map(|(offset, radius)| {
            let soft = Some(Soft { radius, falloff: Falloff::Smooth, connected: false });
            Command::MoveElements { offset, soft }
        }),
        1 => (small(), far()).prop_map(|(angle, pivot)| {
            Command::RotateElements { axis: [0.2, 1.0, 0.4], angle, pivot, soft: None }
        }),
        1 => (0.6_f32..1.4, far()).prop_map(|(factor, pivot)| {
            Command::ResizeElements { factor: [factor, 1.0, 1.2], pivot, soft: None }
        }),
        1 => (small(), small()).prop_map(|(angle, foot)| Command::ShearElements {
            along: Axis::X,
            up: Axis::Z,
            angle,
            pivot: [foot; 3],
            soft: None,
        }),
        3 => small().prop_map(extrude),
        2 => (0.01_f32..0.1).prop_map(inset),
        1 => Just(Command::SubdivideElements { cuts: 1 }),
        2 => (1_u32..3).prop_map(|cuts| Command::UnsubdivideFaces { cuts }),
        1 => Just(Command::DeleteElements {}),
        1 => (-0.5_f32..0.5).prop_map(|amount| Command::SlideEdges { amount }),
        1 => (prop::array::uniform3(-1.0_f32..1.0), 0.05_f32..0.6)
            .prop_map(|(direction, amount)| Command::SlidePoints { direction, amount }),
        1 => (1_u32..3, -0.5_f32..0.5).prop_map(|(cuts, slide)| Command::CutLoop { edge: None, cuts, slide }),
        1 => (small(), far()).prop_map(|(distance, way)| {
            let way = [way[0], way[1], way[2] + 0.3];
            Command::ExtrudeElements { distance, way: ExtrudeWay::Together, direction: Some(way) }
        }),
        1 => small().prop_map(|distance| {
            Command::ExtrudeElements { distance, way: ExtrudeWay::Each, direction: None }
        }),
        1 => Just(Command::DissolveElements {}),
        1 => Just(Command::MergePoints { at: MergeAt::Center }),
        1 => Just(Command::MergePoints { at: MergeAt::EachPiece }),
        2 => (0.02_f32..0.5).prop_map(|distance| Command::MergeNearPoints { distance }),
        2 => (0.0_f32..1.0).prop_map(|angle| Command::DissolveFlat { angle }),
        2 => (0_u32..3, -1_i32..2).prop_map(|(cuts, twist)| Command::BridgeEdges { cuts, twist }),
        1 => (0..20_u32).prop_map(|to| Command::WeldPoints { to }),
        1 => any::<bool>().prop_map(|grid| Command::FillGap { grid }),
        1 => Just(Command::CloseHoles { most_edges: 0 }),
        1 => Just(Command::FlipFaces {}),
        1 => Just(Command::FixFacing {}),
        2 => any::<bool>().prop_map(|sharp| Command::MarkSharp { sharp }),
        2 => any::<bool>().prop_map(|is_seam| Command::SetSeam { is_seam }),
    ]
}

/// Bodies, sheets with holes, several bodies, and some that touch.
fn even_bodies() -> &'static [MeshData] {
    static SHAPES: std::sync::OnceLock<Vec<MeshData>> = std::sync::OnceLock::new();
    SHAPES.get_or_init(|| {
        let round = |segments| {
            let (radius, height) = (0.5, 1.0);
            Shape::Cylinder {
                radius,
                height,
                segments,
            }
            .mesh()
            .unwrap()
        };
        let ball = Shape::Sphere {
            radius: 0.5,
            segments: 8,
            rings: 5,
        };
        let cubes = |places: &[f32]| {
            let place = |&x: &f32| {
                let cube = cube(1.0).unwrap();
                let points = cube
                    .points()
                    .iter()
                    .map(|point| [point[0] + x, point[1], point[2]]);
                cube.with_points(points.collect()).unwrap()
            };
            together(&places.iter().map(place).collect::<Vec<_>>())
        };
        let mut holes = mirrored(cube(1.0).unwrap(), FACES);
        run(&mut holes, Command::SelectBy { by: SelectBy::All });
        run(&mut holes, Command::SubdivideElements { cuts: 3 });
        for place in [
            [0.375, 0.375, 1.0],
            [0.375, -0.375, 1.0],
            [0.125, 0.125, 0.0],
            [0.5, 0.125, 0.375],
        ] {
            pick(&mut holes, FACES, place);
            run(&mut holes, Command::DeleteElements {});
        }
        vec![
            cube(1.0).unwrap(),
            plane_grid(1.0, 4).unwrap(),
            plane_grid(1.0, 5).unwrap(),
            round(8),
            ball.mesh().unwrap(),
            mesh(&holes).clone(),
            cubes(&[1.0, -1.0]),
            cubes(&[0.5, -0.5]),
            cubes(&[-1.0, 0.0, 1.0]),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(400), failure_persistence: None, ..Default::default() })]

    /// Points stay in pairs, whatever is done.
    #[test]
    fn a_symmetric_object_stays_symmetric(
        shape in 0..even_bodies().len(),
        steps in prop::collection::vec((any_elements(), any_even_tool()), 1..6),
    ) {
        let mut session = mirrored(even_bodies()[shape].clone(), FACES);
        for ((kind, picks), tool) in steps {
            if let Some(elements) = choose(mesh(&session), kind, &picks) {
                select(&mut session, elements);
            }
            let name = tool.name();
            if session.execute(tool).is_ok() {
                check(session.document());
                let mesh = mesh(&session);
                for &[x, y, z] in mesh.points() {
                    let has_image = |other: &[f32; 3]| {
                        let away = [other[0] + x, other[1] - y, other[2] - z];
                        away.iter().all(|it| it.abs() < 1e-3)
                    };
                    prop_assert!(mesh.points().iter().any(has_image), "{} {:?}", name, [x, y, z]);
                }
                if ["mesh.merge", "mesh.mergeNear", "mesh.weld"].contains(&name) && !is_symmetric(mesh) {
                    // An outline that meets itself in several points can be taken apart in more
                    // than one way.
                    break;
                }
                if !is_symmetric(mesh) && is_symmetric_but_for(mesh, &|is_in_mirror| is_in_mirror) {
                    // Sheets that lie on each other in the mirror: it is even, but which of their
                    // points belong together cannot be told any more.
                    break;
                }
                prop_assert!(is_symmetric(mesh), "faces after {}", name);
            }
        }
    }
}
