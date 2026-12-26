use super::*;
use crate::edit::{ElementKind, Elements, SelectBy, SelectHow};
use crate::mesh::MeshData;
use crate::modifiers::{Modifier, WallSide};
use crate::shapes::{Shape, cube};
use crate::text::{Text, TextAlign};
use crate::transform::Transform;

const MM: f32 = 0.001;

fn at(position: [f32; 3]) -> Transform {
    Transform::at(position.map(|value| value * MM))
}

/// One mesh in millimetres out of boxes from corner to corner, none of them joined.
fn boxes(list: &[([f32; 3], [f32; 3])]) -> MeshData {
    let cube = cube(1.0).unwrap();
    let points = list.iter().flat_map(|(from, to)| {
        // The cube stands on the ground, around the origin.
        let place = move |[x, y, z]: [f32; 3]| {
            let share = [x + 0.5, y + 0.5, z];
            std::array::from_fn(|axis| (from[axis] + (to[axis] - from[axis]) * share[axis]) * MM)
        };
        cube.points().iter().map(move |&point| place(point))
    });
    let corners = (0..list.len() as u32)
        .flat_map(|it| cube.corners().iter().map(move |&corner| 8 * it + corner));
    let starts = (0..=6 * list.len() as u32).map(|it| 4 * it).collect();
    MeshData::new(points.collect(), starts, corners.collect()).unwrap()
}

fn scene(meshes: Vec<MeshData>) -> Document {
    let mut document = Document::default();
    for mesh in meshes {
        document.add_mesh_object("shape.cube", mesh, Transform::default());
    }
    document
}

fn of_boxes(list: &[([f32; 3], [f32; 3])]) -> Document {
    scene(vec![boxes(list)])
}

fn check(document: &Document) -> PrintCheck {
    let check = document.check_print(&PrintOptions::default(), &|_| {});
    let check = check.unwrap();
    for finding in &check.report.findings {
        assert!(!finding.objects.is_empty() && finding.count > 0);
        for place in &finding.places {
            let within = |[first, count]: [u32; 2], all: usize| (first + count) as usize <= all;
            assert!(within(place.lines, check.lines.len()));
            assert!(within(place.triangles, check.triangles.len()));
            assert!(place.lines[1] + place.triangles[1] > 0);
        }
        // Whatever is offered can be done.
        for repair in &finding.repairs {
            repair.apply(&mut document.clone()).unwrap();
        }
    }
    check
}

fn flaws(document: &Document) -> Vec<PrintFlaw> {
    let findings = check(document).report.findings;
    findings.iter().map(|finding| finding.flaw).collect()
}

fn finding(document: &Document, flaw: PrintFlaw) -> PrintFinding {
    let findings = check(document).report.findings;
    let found = findings.iter().find(|finding| finding.flaw == flaw);
    found
        .unwrap_or_else(|| panic!("no {flaw:?} in {findings:?}"))
        .clone()
}

fn after(document: &Document, command: &Command) -> Document {
    let mut document = document.clone();
    command.apply(&mut document).unwrap();
    document
}

/// Without the faces with these numbers.
fn without(mesh: &MeshData, faces: &[usize]) -> MeshData {
    let left = mesh
        .faces()
        .enumerate()
        .filter(|(face, _)| !faces.contains(face));
    let left: Vec<_> = left.map(|(_, corners)| corners.to_vec()).collect();
    let mut starts = vec![0];
    for corners in &left {
        starts.push(starts[starts.len() - 1] + corners.len() as u32);
    }
    MeshData::new(mesh.points().to_vec(), starts, left.concat()).unwrap()
}

/// With these faces turned to the back.
fn turned(document: &Document, faces: Vec<u32>) -> Document {
    let object = document.objects().next().unwrap().0;
    let mut document = document.clone();
    for command in [
        Command::StartEditing {
            object,
            kind: ElementKind::Faces,
        },
        Command::SelectElements {
            elements: Elements::Faces(faces),
            how: SelectHow::Replace,
        },
        Command::FlipFaces {},
        Command::SelectBy {
            by: SelectBy::Nothing,
        },
        Command::StopEditing {},
    ] {
        command.apply(&mut document).unwrap();
    }
    document
}

fn assert_near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "{actual} is not {expected}"
    );
}

#[test]
fn a_block_that_fits_has_no_flaws() {
    let document = of_boxes(&[([0.0; 3], [60.0, 40.0, 20.0])]);
    let report = check(&document).report;
    assert_eq!(report.findings, []);
    assert_eq!(report.unmeasured, []);
    for (actual, expected) in report.size.into_iter().zip([0.06, 0.04, 0.02]) {
        assert_near(actual, expected);
    }
    assert_near(report.thinnest.unwrap(), 0.02);
}

#[test]
fn nothing_to_print_is_an_error() {
    let options = PrintOptions::default();
    let empty = Document::default();
    let error = empty.check_print(&options, &|_| {}).unwrap_err();
    assert_eq!(error, CoreError::NothingToExport);
    let document = of_boxes(&[([0.0; 3], [9.0; 3])]);
    for wrong in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let plate = [0.2, wrong, 0.2];
        let wrong_plate = PrintOptions { plate, ..options };
        let wrong_wall = PrintOptions {
            thinnest: wrong,
            ..options
        };
        for options in [wrong_plate, wrong_wall] {
            let error = document.check_print(&options, &|_| {}).unwrap_err();
            assert!(matches!(error, CoreError::ValueOutOfRange { .. }));
        }
    }
}

#[test]
fn shapes_as_they_are_added_only_have_to_become_smaller() {
    let shapes = [
        Shape::Cube { size: 1.0 },
        Shape::Cylinder {
            radius: 0.5,
            height: 1.0,
            segments: 32,
        },
        Shape::Cone {
            radius: 0.5,
            height: 1.0,
            segments: 32,
        },
    ];
    for shape in shapes {
        let document = scene(vec![shape.mesh().unwrap()]);
        assert_eq!(flaws(&document), [PrintFlaw::TooLarge], "{shape:?}");
        let repair = &finding(&document, PrintFlaw::TooLarge).repairs[..];
        let [repair] = repair else {
            panic!("{repair:?}");
        };
        let smaller = after(&document, repair);
        assert_eq!(flaws(&smaller), [], "{shape:?}");
        // It stays where it stood, and nearly fills the plate.
        let size = check(&smaller).report.size;
        assert!(size[0] > 0.2 && size[0] < 0.21, "{size:?}");
        let id = smaller.objects().next().unwrap().0;
        assert!(smaller.exact_bounds_of([id]).unwrap().unwrap().min[2].abs() < 1e-6);
    }
}

#[test]
fn ready_made_machine_parts_can_be_printed_as_they_are() {
    let parts = [
        Shape::Star {
            radius: 25.0 * MM,
            inner_radius: 10.0 * MM,
            height: 10.0 * MM,
            points: 5,
        },
        Shape::Gear {
            tooth_size: 3.0 * MM,
            teeth: 16,
            height: 10.0 * MM,
            hole_radius: 5.0 * MM,
        },
        Shape::Gear {
            tooth_size: 2.0 * MM,
            teeth: 7,
            height: 10.0 * MM,
            hole_radius: 0.0,
        },
        Shape::Screw {
            radius: 10.0 * MM,
            length: 37.5 * MM,
            pitch: 5.0 * MM,
        },
        Shape::Nut {
            screw_radius: 10.0 * MM,
            height: 15.0 * MM,
            pitch: 5.0 * MM,
            gap: 0.3 * MM,
        },
    ];
    for part in parts {
        let document = scene(vec![part.mesh().unwrap()]);
        assert_eq!(flaws(&document), [], "{part:?}");
    }
}

#[test]
fn what_only_fits_lying_the_other_way_fits() {
    let block = [([0.0; 3], [200.0, 150.0, 10.0])];
    let options = |plate| PrintOptions {
        plate,
        ..PrintOptions::default()
    };
    let is_large = |plate| {
        let check = of_boxes(&block).check_print(&options(plate), &|_| {});
        let is_large = !check.unwrap().report.findings.is_empty();
        // The window that writes the file only asks for the size.
        assert_eq!(fits_plate([0.2, 0.15, 0.01], plate), !is_large);
        is_large
    };
    assert!(!is_large([0.2, 0.15, 0.01]));
    assert!(!is_large([0.15, 0.2, 0.01]));
    assert!(is_large([0.15, 0.19, 0.01]));
    assert!(is_large([0.2, 0.2, 0.009]));
}

#[test]
fn walls_become_thinner_with_the_model() {
    let shape = Shape::Cube { size: 1.0 };
    let mut document = scene(vec![without(&shape.mesh().unwrap(), &[1])]);
    let id = document.objects().next().unwrap().0;
    let thicken = Modifier::Thicken {
        thickness: 0.05,
        side: WallSide::Inside,
    };
    Command::AddModifier {
        objects: vec![id],
        modifier: thicken,
    }
    .apply(&mut document)
    .unwrap();
    let report = check(&document).report;
    assert_near(report.thinnest.unwrap(), 0.05);
    let repair = &finding(&document, PrintFlaw::TooLarge).repairs[0];
    let smaller = check(&after(&document, repair)).report;
    let factor = smaller.size[0] / report.size[0];
    assert_near(smaller.thinnest.unwrap(), 0.05 * factor);
    assert_eq!(smaller.findings, []);
}

#[test]
fn an_open_box_gets_a_lid_or_a_wall() {
    let whole = boxes(&[([0.0; 3], [40.0; 3])]);
    let document = scene(vec![without(&whole, &[1])]);
    let found = finding(&document, PrintFlaw::Open);
    assert_eq!(found.count, 1);
    assert_eq!(found.places[0].lines, [0, 4]);
    let report = check(&document).report;
    assert_eq!(report.unmeasured, found.objects);
    assert_eq!(report.thinnest, None);
    let [thicken, close] = &found.repairs[..] else {
        panic!("{:?}", found.repairs);
    };
    let closed = check(&after(&document, close)).report;
    assert_eq!((closed.findings, closed.unmeasured), (vec![], vec![]));
    assert_near(closed.thinnest.unwrap(), 0.04);
    let thick = check(&after(&document, thicken)).report;
    assert_eq!(thick.findings, []);
    assert_near(thick.thinnest.unwrap(), 0.002);
}

/// One face out of a fine ball is a hole and no opening for a wall.
#[test]
fn a_small_hole_is_only_closed() {
    let ball = Shape::Sphere {
        radius: 0.02,
        segments: 32,
        rings: 16,
    };
    let document = scene(vec![without(&ball.mesh().unwrap(), &[100, 300])]);
    let found = finding(&document, PrintFlaw::Open);
    assert_eq!((found.count, found.repairs.len()), (2, 1));
    let closed = after(&document, &found.repairs[0]);
    assert!(!flaws(&closed).contains(&PrintFlaw::Open));
}

#[test]
fn a_sheet_needs_a_wall() {
    let plane = Shape::Plane {
        size: 0.05,
        segments: 3,
    };
    let document = scene(vec![plane.mesh().unwrap()]);
    let found = finding(&document, PrintFlaw::Open);
    let [Command::AddModifier { .. }] = &found.repairs[..] else {
        panic!("{:?}", found.repairs);
    };
    let plate = after(&document, &found.repairs[0]);
    assert_eq!(flaws(&plate), []);
}

/// A lid would lie in the sheet itself or stand across it: only a wall helps.
#[test]
fn bent_sheets_need_a_wall_too() {
    let whole = boxes(&[([0.0; 3], [40.0; 3])]);
    let tube = Shape::Cylinder {
        radius: 0.02,
        height: 0.05,
        segments: 32,
    };
    let tube = tube.mesh().unwrap();
    let is_left = |face: usize| {
        let mut points = tube.face(face).unwrap().iter();
        points.all(|&point| tube.points()[point as usize][0] < 1e-6)
    };
    let ends = |face: usize| tube.face(face).unwrap().len() > 4;
    let half: Vec<_> = (0..tube.face_count())
        .filter(|&it| is_left(it) || ends(it))
        .collect();
    let plane = Shape::Plane {
        size: 0.05,
        segments: 3,
    };
    for sheet in [
        // Two walls of a box, half a pipe, and a plane with a hole in it.
        without(&whole, &[0, 1, 2, 3]),
        without(&tube, &half),
        without(&plane.mesh().unwrap(), &[4]),
    ] {
        let document = scene(vec![sheet]);
        let found = finding(&document, PrintFlaw::Open);
        let [Command::AddModifier { .. }] = &found.repairs[..] else {
            panic!("{:?}", found.repairs);
        };
        assert!(!flaws(&after(&document, &found.repairs[0])).contains(&PrintFlaw::Open));
    }
}

/// Also when it was not possible to make a wall thick enough before.
#[test]
fn a_new_wall_is_thick_enough_after_everything_became_smaller() {
    let document = scene(vec![without(&cube(1.0).unwrap(), &[1])]);
    let wall = finding(&document, PrintFlaw::Open).repairs[0].clone();
    let Command::AddModifier { modifier, .. } = &wall else {
        panic!("{wall:?}");
    };
    let Modifier::Thicken { thickness, .. } = modifier else {
        panic!("{modifier:?}");
    };
    assert_eq!(*thickness, 0.01);
    let thick = after(&document, &wall);
    let small = after(&thick, &finding(&thick, PrintFlaw::TooLarge).repairs[0]);
    let report = check(&small).report;
    assert_eq!(report.findings, []);
    assert_near(report.thinnest.unwrap(), 0.002);
}

/// Hidden parts and pictures would not fit to the rest any more.
#[test]
fn the_whole_scene_becomes_smaller() {
    let mut document = scene(vec![cube(1.0).unwrap(), cube(0.5).unwrap()]);
    crate::examples::image_command()
        .apply(&mut document)
        .unwrap();
    let ids: Vec<_> = document.object_ids().collect();
    let hide = Command::SetVisible {
        objects: vec![ids[1]],
        visible: false,
    };
    hide.apply(&mut document).unwrap();
    let found = finding(&document, PrintFlaw::TooLarge);
    assert_eq!(found.objects, ids[..1]);
    let small = after(&document, &found.repairs[0]);
    let scale = |document: &Document, id: ObjectId| document.object(id).unwrap().transform.scale[0];
    let share = |id| scale(&small, id) / scale(&document, id);
    assert_eq!(
        ids.iter().map(|&id| share(id)).collect::<Vec<_>>(),
        [0.2; 3]
    );
}

#[test]
fn faces_that_only_lie_next_to_each_other_are_closed() {
    let whole = boxes(&[([0.0; 3], [40.0; 3])]);
    let corners = whole.corners().iter();
    let points = corners.map(|&corner| whole.points()[corner as usize]);
    let starts = (0..=6).map(|it| 4 * it).collect();
    let loose = MeshData::new(points.collect(), starts, (0..24).collect()).unwrap();
    assert_eq!(flaws(&scene(vec![loose.clone()])), []);
    // Also when they do not quite meet.
    let mut points = loose.points().to_vec();
    for (number, point) in points.iter_mut().enumerate() {
        point[number % 3] += 1e-6 * (number % 5) as f32;
    }
    let gaping = loose.with_points(points).unwrap();
    let document = scene(vec![gaping]);
    let found = finding(&document, PrintFlaw::Open);
    assert_eq!(flaws(&after(&document, &found.repairs[0])), []);
}

#[test]
fn walls_inside_are_taken_out() {
    // Two rooms with a wall between them, which hangs together with the outer ones.
    let mesh = boxes(&[
        ([0.0; 3], [20.0; 3]),
        ([20.0, 0.0, 0.0], [40.0, 20.0, 20.0]),
    ]);
    let is_between = |face: &[u32]| {
        let mut places = face.iter().map(|&point| mesh.points()[point as usize][0]);
        places.all(|x| (x - 0.02).abs() < 1e-6)
    };
    let between: Vec<_> = (0..12)
        .filter(|&face| is_between(mesh.face(face).unwrap()))
        .collect();
    assert_eq!(between.len(), 2);
    let document = scene(vec![without(&mesh, &between[1..])]);
    let found = finding(&document, PrintFlaw::Open);
    // Walls on both sides of the one between them would stand in each other.
    let [Command::RepairObjects { .. }] = &found.repairs[..] else {
        panic!("{:?}", found.repairs);
    };
    assert_eq!(flaws(&after(&document, &found.repairs[0])), []);
}

#[test]
fn faces_that_show_their_back_are_turned() {
    let block = of_boxes(&[([0.0; 3], [40.0; 3])]);
    for wrong in [vec![2], vec![0, 1, 2, 3, 4, 5]] {
        let document = turned(&block, wrong.clone());
        assert_eq!(flaws(&document), [PrintFlaw::Turned], "{wrong:?}");
        let found = finding(&document, PrintFlaw::Turned);
        let triangles: u32 = found.places.iter().map(|place| place.triangles[1]).sum();
        assert_eq!(triangles as usize, 2 * wrong.len());
        assert_eq!(flaws(&after(&document, &found.repairs[0])), []);
    }
}

#[test]
fn a_hollow_is_no_mistake() {
    let mut list = vec![([0.0; 3], [40.0; 3]), ([10.0; 3], [30.0; 3])];
    let hollow = turned(&of_boxes(&list), (6..12).collect());
    let report = check(&hollow).report;
    // Nothing holds its ceiling.
    let [PrintFinding { flaw, amount, .. }] = &report.findings[..] else {
        panic!("{:?}", report.findings);
    };
    assert_eq!(*flaw, PrintFlaw::Hanging);
    assert_near(amount.unwrap(), 0.0004);
    assert_near(report.thinnest.unwrap(), 0.01);
    // With something in it that does not touch.
    list.push(([15.0; 3], [25.0; 3]));
    let filled = turned(&of_boxes(&list), (6..12).collect());
    assert_eq!(flaws(&filled), [PrintFlaw::Hanging]);
}

#[test]
fn parts_in_each_other_become_one() {
    let first = ([0.0; 3], [20.0; 3]);
    for (other, is_cut, count) in [
        // Across, right in the middle, as large but shifted, and along the same walls. In the last
        // one they do not cut each other in any line, so that each is a place.
        (([10.0, 5.0, 5.0], [40.0, 15.0, 15.0]), true, 1),
        (([5.0; 3], [15.0; 3]), false, 1),
        (([10.0; 3], [30.0; 3]), true, 1),
        (([10.0, 0.0, 0.0], [30.0, 20.0, 20.0]), false, 2),
    ] {
        let document = of_boxes(&[first, other]);
        let found = finding(&document, PrintFlaw::Crossing);
        assert_eq!(found.count, count, "{other:?}");
        let lines: u32 = found.places.iter().map(|place| place.lines[1]).sum();
        assert_eq!(lines > 0, is_cut, "{other:?}");
        let [repair] = &found.repairs[..] else {
            panic!("{other:?} {:?}", found.repairs);
        };
        let one = flaws(&after(&document, repair));
        assert!(!one.contains(&PrintFlaw::Crossing), "{other:?} {one:?}");
        assert!(!one.contains(&PrintFlaw::Open), "{other:?} {one:?}");
        // As objects of their own a slicer joins them.
        let apart = scene(vec![boxes(&[first]), boxes(&[other])]);
        assert!(!flaws(&apart).contains(&PrintFlaw::Crossing));
    }
}

#[test]
fn parts_that_only_touch_are_fine() {
    let first = ([0.0; 3], [20.0; 3]);
    for other in [
        // Side by side, with a smaller face, one above the other, along an edge and at a corner.
        ([20.0, 0.0, 0.0], [40.0, 20.0, 20.0]),
        ([20.0, 5.0, 0.0], [40.0, 15.0, 10.0]),
        ([0.0, 0.0, 20.0], [20.0, 20.0, 40.0]),
        ([5.0, 5.0, 20.0], [15.0, 15.0, 40.0]),
        ([20.0, 20.0, 0.0], [40.0, 40.0, 20.0]),
    ] {
        assert_eq!(flaws(&of_boxes(&[first, other])), [], "{other:?}");
    }
    let corner = ([20.0; 3], [40.0; 3]);
    assert_eq!(flaws(&of_boxes(&[first, corner])), [PrintFlaw::Hanging]);
}

#[test]
fn the_thinnest_wall_is_found() {
    // A plate with a thin fence on it.
    let list = [
        ([0.0; 3], [50.0, 50.0, 3.0]),
        ([10.0, 10.0, 3.0], [40.0, 10.6, 13.0]),
    ];
    let document = of_boxes(&list);
    let found = finding(&document, PrintFlaw::Thin);
    assert_eq!(flaws(&document), [PrintFlaw::Thin]);
    assert_near(found.amount.unwrap(), 0.0006);
    // Both of its sides are one place.
    assert_eq!((found.count, found.repairs.len()), (1, 0));
    // It is thick enough for a finer nozzle.
    let fine = PrintOptions {
        thinnest: 0.0005,
        ..PrintOptions::default()
    };
    let report = document.check_print(&fine, &|_| {}).unwrap().report;
    assert_eq!(report.findings, []);
    assert_near(report.thinnest.unwrap(), 0.0006);
    // Thin layers on each other are thick together.
    let layers: Vec<_> = (0..5)
        .map(|it| it as f32 * 0.4)
        .map(|z| ([0.0, 0.0, z], [30.0, 30.0, z + 0.4]))
        .collect();
    assert_eq!(flaws(&of_boxes(&layers)), []);
    let apart = layers.iter().map(|layer| boxes(&[*layer])).collect();
    assert_eq!(flaws(&scene(apart)), []);
    assert_eq!(flaws(&of_boxes(&layers[..1])), [PrintFlaw::Thin]);
}

/// Two faces that lie on each other are closed, but there is nothing between them.
#[test]
fn a_wall_without_thickness_is_the_thinnest() {
    let points = vec![
        [0.0; 3],
        [0.03, 0.0, 0.0],
        [0.03, 0.03, 0.0],
        [0.0, 0.03, 0.0],
    ];
    let both = MeshData::new(points, vec![0, 4, 8], vec![0, 1, 2, 3, 3, 2, 1, 0]).unwrap();
    let found = finding(&scene(vec![both]), PrintFlaw::Thin);
    assert_eq!(found.amount, Some(0.0));
}

#[test]
fn the_edge_of_a_wedge_is_not_a_thin_wall() {
    // A door stop: 30 degrees at its edge.
    let (x, y, z) = (0.05, 0.03, 0.05 * 30_f32.to_radians().tan());
    let points = vec![
        [0.0; 3],
        [x, 0.0, 0.0],
        [x, 0.0, z],
        [0.0, y, 0.0],
        [x, y, 0.0],
        [x, y, z],
    ];
    let corners = vec![0, 1, 2, 5, 4, 3, 0, 3, 4, 1, 1, 4, 5, 2, 2, 5, 3, 0];
    let wedge = MeshData::new(points, vec![0, 3, 6, 10, 14, 18], corners).unwrap();
    assert_eq!(flaws(&scene(vec![wedge])), []);
}

#[test]
fn what_hangs_in_the_air_is_found() {
    // A table: only what is between its legs hangs.
    let leg = |x: f32, y: f32| ([x, y, 0.0], [x + 5.0, y + 5.0, 30.0]);
    let top = ([0.0, 0.0, 30.0], [60.0, 60.0, 35.0]);
    let legs = [
        leg(0.0, 0.0),
        leg(55.0, 0.0),
        leg(0.0, 55.0),
        leg(55.0, 55.0),
    ];
    let list = [&legs[..], &[top]].concat();
    let table = of_boxes(&list);
    let found = finding(&table, PrintFlaw::Hanging);
    let area = (60.0 * 60.0 - 4.0 * 25.0) * 1e-6;
    // Its triangles are looked at in parts.
    assert!(
        (found.amount.unwrap() - area).abs() < 0.15 * area,
        "{found:?}"
    );
    assert_eq!(flaws(&table), [PrintFlaw::Hanging]);
    // The other way around everything stands on something.
    let turned =
        |([a, b, c], [d, e, f]): ([f32; 3], [f32; 3])| ([a, b, 35.0 - f], [d, e, 35.0 - c]);
    let list: Vec<_> = list.into_iter().map(turned).collect();
    assert_eq!(flaws(&of_boxes(&list)), []);
    // However high the model floats, its lowest point comes down to the plate.
    let mut document = of_boxes(&[([0.0; 3], [20.0; 3])]);
    let id = document.objects().next().unwrap().0;
    let up = Command::MoveObjects {
        objects: vec![id],
        offset: [0.0, 0.0, 0.5],
    };
    up.apply(&mut document).unwrap();
    assert_eq!(flaws(&document), []);
}

/// Only what leans over by more than 45 degrees.
#[test]
fn slopes_hold_themselves() {
    let funnel = |radius: f32| {
        let cone = Shape::Cone {
            radius: 20.0 * MM,
            height: 20.0 * MM,
            segments: 64,
        };
        let mesh = cone.mesh().unwrap();
        // On its tip, which is cut off so that it stands.
        let place = |&[x, y, z]: &[f32; 3]| [x * radius, -y * radius, 20.0 * MM - z];
        let points = mesh.points().iter().map(place).collect();
        flaws(&scene(vec![mesh.with_points(points).unwrap()]))
    };
    assert_eq!(funnel(0.9), []);
    assert_eq!(funnel(1.0), []);
    assert_eq!(funnel(1.2), [PrintFlaw::Hanging]);
}

/// A slab that stands on its narrow side, with a round hole through it.
fn slab_with_hole(radius: f32) -> Document {
    const SEGMENTS: u32 = 48;
    let (low, high) = ([-40.0_f32, 0.0], [40.0_f32, 80.0]);
    let mut points = vec![];
    for y in [0.0, 10.0] {
        for number in 0..SEGMENTS {
            let angle = std::f32::consts::TAU * (number as f32 + 0.5) / SEGMENTS as f32;
            let way = [angle.cos(), angle.sin()];
            points.push([way[0] * radius, y, 40.0 + way[1] * radius]);
            // Straight out to the rim of the slab.
            let reach = 40.0 / way[0].abs().max(way[1].abs());
            let [x, z] = [way[0] * reach, 40.0 + way[1] * reach];
            points.push([x.clamp(low[0], high[0]), y, z.clamp(low[1], high[1])]);
        }
    }
    let mut corners = vec![];
    for number in 0..SEGMENTS {
        let next = (number + 1) % SEGMENTS;
        let (a, b) = (2 * number, 2 * next);
        let back = 2 * SEGMENTS;
        corners.extend([a, a + 1, b + 1, b]);
        corners.extend([a + back, b + back, b + 1 + back, a + 1 + back]);
        corners.extend([a, b, b + back, a + back]);
        corners.extend([a + 1, a + 1 + back, b + 1 + back, b + 1]);
    }
    let points = points.iter().map(|point| point.map(|value| value * MM));
    let starts = (0..=corners.len() as u32 / 4).map(|it| 4 * it).collect();
    scene(vec![
        MeshData::new(points.collect(), starts, corners).unwrap(),
    ])
}

#[test]
fn a_small_hole_through_a_wall_holds_itself() {
    assert_eq!(flaws(&slab_with_hole(4.0)), []);
    let found = finding(&slab_with_hole(20.0), PrintFlaw::Hanging);
    assert_eq!(found.count, 1);
    // A quarter of the hole.
    let area = std::f64::consts::FRAC_PI_2 * 0.02 * 0.01;
    assert!(
        (found.amount.unwrap() - area).abs() < 0.1 * area,
        "{found:?}"
    );
}

#[test]
fn an_arm_that_sticks_out_needs_a_support() {
    let list = [
        ([0.0; 3], [20.0, 20.0, 40.0]),
        // As narrow as a small hole is wide.
        ([20.0, 8.0, 30.0], [60.0, 12.0, 34.0]),
    ];
    assert_eq!(flaws(&of_boxes(&list)), [PrintFlaw::Hanging]);
}

#[test]
fn linked_copies_are_mended_together() {
    let mut document = scene(vec![without(&boxes(&[([0.0; 3], [20.0; 3])]), &[1])]);
    let id = document.objects().next().unwrap().0;
    let copy = Command::DuplicateObjects {
        objects: vec![id],
        offset: [0.05, 0.0, 0.0],
        linked: true,
    };
    copy.apply(&mut document).unwrap();
    let found = finding(&document, PrintFlaw::Open);
    assert_eq!((found.objects.len(), found.count), (2, 2));
    assert_eq!(flaws(&after(&document, &found.repairs[0])), []);
}

#[test]
fn only_what_is_exported_counts() {
    let open = without(&boxes(&[([0.0; 3], [20.0; 3])]), &[1]);
    let mut document = scene(vec![boxes(&[([50.0, 0.0, 0.0], [70.0, 20.0, 20.0])]), open]);
    let ids: Vec<_> = document.objects().map(|(id, _)| id).collect();
    assert_eq!(flaws(&document), [PrintFlaw::Open]);
    let hide = Command::SetVisible {
        objects: vec![ids[1]],
        visible: false,
    };
    hide.apply(&mut document).unwrap();
    assert_eq!(flaws(&document), []);
}

/// What a hole needs has to shrink along with what it cuts.
#[test]
fn holes_become_smaller_with_the_model() {
    let mut document = Document::default();
    let block = Shape::Cube { size: 1.0 };
    let rod = Shape::Cylinder {
        radius: 0.25,
        height: 3.0,
        segments: 32,
    };
    let block = document.add_mesh_object("a", block.mesh().unwrap(), at([0.0; 3]));
    let rod = document.add_mesh_object("b", rod.mesh().unwrap(), at([0.0, 0.0, -1000.0]));
    for command in [
        Command::SetHole {
            objects: vec![rod],
            hole: true,
        },
        Command::CreateGroup {
            objects: vec![block, rod],
            text: "Group".into(),
        },
    ] {
        command.apply(&mut document).unwrap();
    }
    let found = finding(&document, PrintFlaw::TooLarge);
    assert_eq!(found.objects, [block]);
    let smaller = after(&document, &found.repairs[0]);
    assert_eq!(flaws(&smaller), []);
    let volume = |document: &Document| document.evaluated(block).unwrap().mesh.face_count();
    assert_eq!(volume(&smaller), volume(&document));
    assert!(volume(&smaller) > 6);
}

#[test]
fn words_can_be_printed() {
    let text = Text {
        words: "Ayşe & Ömer 85%".into(),
        size: 0.03,
        depth: 0.004,
        align: TextAlign::Center,
    };
    let mut document = scene(vec![text.mesh().unwrap()]);
    let options = PrintOptions {
        plate: [0.4; 3],
        ..PrintOptions::default()
    };
    let findings = |document: &Document| {
        let check = document.check_print(&options, &|_| {});
        check.unwrap().report.findings
    };
    assert_eq!(findings(&document), []);
    // On a plate, a little into it.
    let plate = boxes(&[([-190.0, -40.0, -2.0], [190.0, 60.0, 0.1])]);
    document.add_mesh_object("plate", plate, Transform::default());
    assert_eq!(findings(&document), []);
}

/// The way through the steps never goes back, and ends.
#[test]
fn it_says_how_far_it_is() {
    let heard = std::cell::RefCell::new(vec![]);
    let document = of_boxes(&[([0.0; 3], [20.0; 3])]);
    let tell = |part| heard.borrow_mut().push(part);
    document
        .check_print(&PrintOptions::default(), &tell)
        .unwrap();
    let heard = heard.into_inner();
    assert!(heard.is_sorted(), "{heard:?}");
    assert_eq!(heard.last(), Some(&1.0));
}
