//! The tools that came last, `unsubdivide`, `slidePoints`, `weld`, `rip`, `spin` and `shear`, on
//! many meshes at random, all measured by the same rules. The dice always fall the same way; with
//! `REVIEW_CASES=6000` they fall more often.

use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::DVec3;

use super::*;
use crate::edit::space::{Space, area_normal, exact};

/// SplitMix64, as in `scatter`.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut bits = self.0;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        bits ^ (bits >> 31)
    }

    fn below(&mut self, count: usize) -> usize {
        (self.roll() % count.max(1) as u64) as usize
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * (self.roll() >> 40) as f32 / (1 << 24) as f32
    }

    fn one_of<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())].clone()
    }

    fn way(&mut self) -> [f32; 3] {
        let sign = self.one_of(&[1.0, -1.0]);
        match self.below(6) {
            0 => [sign, 0.0, 0.0],
            1 => [0.0, sign, 0.0],
            2 => [0.0, 0.0, sign],
            _ => std::array::from_fn(|_| self.between(-1.0, 1.0)),
        }
    }
}

fn from_faces(points: Vec<[f32; 3]>, faces: &[&[u32]]) -> MeshData {
    let mut starts = vec![0];
    let mut corners = vec![];
    for face in faces {
        corners.extend_from_slice(face);
        starts.push(corners.len() as u32);
    }
    MeshData::new(points, starts, corners).unwrap()
}

/// A body with an L as its base: two faces with six corners that bend inwards.
fn ell() -> MeshData {
    let outline = [
        [0.0, 0.0],
        [1.0, 0.0],
        [1.0, 0.4],
        [0.4, 0.4],
        [0.4, 1.0],
        [0.0, 1.0],
    ];
    let at = |z: f32| outline.map(|[x, y]| [x - 0.5, y - 0.5, z]);
    let points = [at(0.0), at(0.5)].concat();
    let mut faces: Vec<Vec<u32>> = vec![(0..6).rev().collect(), (6..12).collect()];
    faces.extend((0..6).map(|a| {
        let b = (a + 1) % 6;
        vec![a, b, b + 6, a + 6]
    }));
    let faces: Vec<_> = faces.iter().map(Vec::as_slice).collect();
    from_faces(points, &faces)
}

/// A band with half a twist, which has only one side.
fn moebius() -> MeshData {
    let count = 9_u32;
    let points = (0..count).flat_map(|step| {
        let angle = TAU * step as f32 / count as f32;
        [-0.2_f32, 0.2].map(|width| {
            let away = 1.0 + width * (angle / 2.0).cos();
            [
                away * angle.cos(),
                away * angle.sin(),
                width * (angle / 2.0).sin(),
            ]
        })
    });
    let faces: Vec<_> = (0..count)
        .map(|step| {
            let a = step * 2;
            match step + 1 == count {
                false => vec![a, a + 2, a + 3, a + 1],
                true => vec![a, 1, 0, a + 1],
            }
        })
        .collect();
    let faces: Vec<_> = faces.iter().map(Vec::as_slice).collect();
    from_faces(points.collect(), &faces)
}

/// Two squares that touch in one point, like the black fields of a chessboard.
fn chessboard() -> MeshData {
    let points = (0..9).map(|at| [(at % 3) as f32 - 1.0, (at / 3) as f32 - 1.0, 0.0]);
    from_faces(points.collect(), &[&[0, 1, 4, 3], &[4, 5, 8, 7]]).without_lone_points()
}

/// A grid without its middle.
fn frame() -> MeshData {
    let grid = plane_grid(1.0, 3).unwrap();
    let faces = grid.faces().enumerate().filter(|(face, _)| *face != 4);
    let faces: Vec<_> = faces.map(|it| it.1).collect();
    from_faces(grid.points().to_vec(), &faces)
}

/// The same square seen from both sides, with the same points.
fn two_sided() -> MeshData {
    let points = vec![
        [-0.5, -0.5, 0.0],
        [0.5, -0.5, 0.0],
        [0.5, 0.5, 0.0],
        [-0.5, 0.5, 0.0],
        [1.5, 0.5, 0.0],
        [1.5, -0.5, 0.0],
    ];
    from_faces(points, &[&[0, 1, 2, 3], &[3, 2, 1, 0], &[1, 5, 4, 2]])
}

/// Four sheets on one edge.
fn cross() -> MeshData {
    let points = vec![
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 1.0],
        [-1.0, 0.0, 0.0],
        [-1.0, 0.0, 1.0],
        [0.0, -1.0, 0.0],
        [0.0, -1.0, 1.0],
    ];
    let faces: [&[u32]; 4] = [&[0, 2, 3, 1], &[0, 4, 5, 1], &[1, 7, 6, 0], &[0, 8, 9, 1]];
    from_faces(points, &faces)
}

/// Lines that fork and one that stands on the Z axis.
fn wires() -> MeshData {
    let points = vec![
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.5, 0.0, 1.2],
        [0.5, 0.0, 0.2],
        [1.0, 0.0, 1.4],
        [0.7, 0.5, 1.4],
    ];
    let edges = vec![[0, 1], [1, 2], [2, 3], [2, 4], [2, 5]];
    MeshData::new(points, vec![0], vec![])
        .unwrap()
        .with_loose_edges(edges)
        .unwrap()
}

trait Tidy {
    fn without_lone_points(self) -> Self;
}

impl Tidy for MeshData {
    fn without_lone_points(self) -> Self {
        let used: BTreeSet<_> = self.corners().iter().copied().collect();
        let number = |point: &u32| used.range(..point).count() as u32;
        let faces: Vec<Vec<u32>> = self
            .faces()
            .map(|face| face.iter().map(number).collect())
            .collect();
        let points = used.iter().map(|&point| self.points()[point as usize]);
        let faces: Vec<_> = faces.iter().map(Vec::as_slice).collect();
        from_faces(points.collect(), &faces)
    }
}

fn divided(mesh: MeshData, cuts: u32) -> MeshData {
    let mut session = edit(mesh, Transform::default());
    run(&mut session, Command::SelectBy { by: SelectBy::All });
    run(&mut session, Command::SubdivideElements { cuts });
    self::mesh(&session).clone()
}

fn zoo() -> Vec<(&'static str, MeshData)> {
    let shape = |shape: Shape| shape.mesh().unwrap();
    let ball = Shape::Sphere {
        radius: 0.5,
        segments: 8,
        rings: 6,
    };
    let ico = Shape::Icosphere {
        radius: 0.5,
        subdivisions: 2,
    };
    let torus = Shape::Torus {
        radius: 0.5,
        tube_radius: 0.2,
        segments: 8,
        tube_segments: 6,
    };
    vec![
        ("cube", cube(1.0).unwrap()),
        ("divided cube", divided(cube(1.0).unwrap(), 1)),
        ("grid", plane_grid(1.0, 4).unwrap()),
        ("cylinder", cylinder()),
        ("ball", shape(ball)),
        ("icosphere", shape(ico)),
        ("torus", shape(torus)),
        ("ell", ell()),
        ("divided ell", divided(ell(), 1)),
        ("moebius", moebius()),
        ("chessboard", chessboard()),
        ("frame", frame()),
        ("two sided", two_sided()),
        ("cross", cross()),
        ("three at one edge", three_at_one_edge()),
        ("divided three", divided(three_at_one_edge(), 1)),
        ("hourglass", hourglass()),
        ("divided hourglass", divided(hourglass(), 1)),
        ("loose parts", with_loose_parts()),
        ("wires", wires()),
    ]
}

/// What a clean mesh has none of. Tools must not add any.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Flaws {
    /// Faces without an area.
    flat: usize,
    /// Faces on top of another one with the same points.
    doubles: usize,
    /// Edges at which more than two faces meet.
    crowded: usize,
    /// Edges between two faces that look to different sides.
    disagreeing: usize,
    /// Edges of only one face.
    open: usize,
    loose: usize,
    alone: usize,
    /// Points at the same place as another one.
    close: usize,
}

fn flaws(mesh: &MeshData, transform: Transform) -> Flaws {
    let space = Space::of(transform);
    let topology = Topology::of(mesh);
    let places: Vec<_> = mesh.points().iter().map(|&it| space.to_world(it)).collect();
    let mut seen = HashSet::new();
    let mut found = Flaws::default();
    for face in mesh.faces() {
        let corners: Vec<_> = face.iter().map(|&point| places[point as usize]).collect();
        let far = corners.iter().map(|it| it.distance(corners[0]));
        let far = far.fold(0.0, f64::max);
        found.flat += usize::from(area_normal(&corners).length() <= 1e-6 * far * far);
        found.doubles += usize::from(!seen.insert(crate::edit::merge::sorted(face)));
    }
    for edge in 0..topology.edge_count() as u32 {
        match topology.sides(edge).len() {
            0 => found.loose += 1,
            1 => found.open += 1,
            2 => found.disagreeing += usize::from(topology.joined_sides(edge).is_none()),
            _ => found.crowded += 1,
        }
    }
    let size = mesh
        .bounds()
        .unwrap()
        .size()
        .into_iter()
        .fold(0.0, f32::max);
    let near = |a: &[f32; 3], b: &[f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() <= size * 1e-6);
    for (number, point) in mesh.points().iter().enumerate() {
        found.alone += usize::from(topology.edges_at(number as u32).is_empty());
        // Every one with every other: too slow for the largest ones.
        let mut before = mesh.points()[..number.min(1000)].iter();
        found.close += usize::from(before.any(|other| near(other, point)));
    }
    found
}

#[derive(Clone)]
struct Case {
    name: &'static str,
    /// No two edges have the same length or direction.
    is_uneven: bool,
    mesh: MeshData,
    transform: Transform,
    elements: Elements,
    command: Command,
}

impl std::fmt::Debug for Case {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (elements, command) = (&self.elements, &self.command);
        let is_crooked = self.transform != Transform::default();
        let uneven = self.is_uneven;
        write!(
            f,
            "{} crooked {is_crooked} uneven {uneven} {elements:?} {command:?}",
            self.name
        )
    }
}

impl Case {
    fn session(&self) -> Session {
        let mut session = edit(self.mesh.clone(), self.transform);
        let kind = self.elements.kind();
        run(&mut session, Command::SelectKind { kind });
        select(&mut session, self.elements.clone());
        session
    }

    fn result(&self) -> Result<MeshData, CoreError> {
        let mut session = self.session();
        session.execute(self.command.clone())?;
        Ok(mesh(&session).clone())
    }
}

fn any_selection(dice: &mut Dice, mesh: &MeshData) -> Elements {
    let topology = Topology::of(mesh);
    let mut kind = dice.one_of(&[FACES, EDGES, POINTS]);
    if mesh.face_count() == 0 && kind == FACES {
        kind = EDGES;
    }
    let count = match kind {
        ElementKind::Faces => mesh.face_count(),
        ElementKind::Edges => topology.edge_count(),
        ElementKind::Points => mesh.point_count(),
    };
    let mut picks: Vec<u32> = match dice.below(8) {
        0 => (0..count as u32).collect(),
        1..4 => vec![dice.below(count) as u32],
        _ => (0..=dice.below(6))
            .map(|_| dice.below(count) as u32)
            .collect(),
    };
    picks.sort_unstable();
    picks.dedup();
    let elements = match kind {
        ElementKind::Faces => Elements::Faces(picks),
        ElementKind::Edges => {
            Elements::Edges(picks.iter().map(|&edge| topology.ends(edge)).collect())
        }
        ElementKind::Points => Elements::Points(picks),
    };
    match dice.below(4) {
        0 => elements.changed(SelectBy::More, &topology).unwrap(),
        _ => elements,
    }
}

fn any_soft(dice: &mut Dice) -> Soft {
    Soft {
        radius: dice.between(0.1, 2.0),
        falloff: Falloff::Smooth,
        connected: dice.below(2) == 0,
    }
}

/// Every point a little elsewhere.
fn uneven(mesh: &MeshData, dice: &mut Dice) -> MeshData {
    let points = mesh.points().iter();
    let points = points.map(|place| place.map(|value| value + dice.between(-0.02, 0.02)));
    mesh.with_points(points.collect()).unwrap()
}

const TOOLS: [&str; 6] = [
    "mesh.unsubdivide",
    "mesh.slidePoints",
    "mesh.weld",
    "mesh.rip",
    "mesh.spin",
    "mesh.shear",
];

fn any_command(dice: &mut Dice, tool: &str, mesh: &MeshData, transform: Transform) -> Command {
    let space = Space::of(transform);
    let some_place = |dice: &mut Dice| -> [f32; 3] {
        let place = match dice.below(3) {
            0 => std::array::from_fn(|_| dice.between(-1.5, 1.5)),
            _ => mesh.points()[dice.below(mesh.point_count())],
        };
        space.to_world(place).as_vec3().into()
    };
    match tool {
        "mesh.unsubdivide" => Command::UnsubdivideFaces {
            cuts: 1 + dice.below(3) as u32,
        },
        "mesh.slidePoints" => Command::SlidePoints {
            direction: dice.way(),
            amount: dice.one_of(&[0.1, 0.25, 0.5, 0.9]),
        },
        "mesh.weld" => Command::WeldPoints {
            to: dice.below(mesh.point_count()) as u32,
        },
        "mesh.rip" => Command::RipElements {
            offset: match dice.below(4) {
                0 => [0.0; 3],
                _ => dice.way().map(|part| part * 0.3),
            },
        },
        "mesh.spin" => {
            let angle = dice.between(-TAU, TAU);
            Command::SpinElements {
                angle: dice.one_of(&[TAU, -TAU, FRAC_PI_2, -PI, 1.0, angle]),
                steps: 3 + dice.below(9) as u32,
                axis: dice.way(),
                pivot: (dice.below(3) > 0).then(|| some_place(dice)),
                rise: dice.one_of(&[0.0, 0.0, 0.7, -0.4]),
            }
        }
        _ => {
            let (along, up) = dice.one_of(&[
                (Axis::X, Axis::Z),
                (Axis::Y, Axis::Z),
                (Axis::Z, Axis::X),
                (Axis::Y, Axis::X),
            ]);
            Command::ShearElements {
                along,
                up,
                angle: dice.between(-1.4, 1.4),
                pivot: some_place(dice),
                soft: (dice.below(3) == 0).then(|| any_soft(dice)),
            }
        }
    }
}

/// Whether both have the same faces and loose edges at the same places, however they are numbered.
/// With `any_side` it does not matter from which side a face is seen.
fn looks_same(one: &MeshData, other: &MeshData, near: f64, any_side: bool) -> bool {
    let outlines = |mesh: &MeshData| -> Vec<(DVec3, Vec<DVec3>)> {
        let place = |&point: &u32| exact(mesh.points()[point as usize]);
        let faces = mesh.faces().map(|face| face.iter().map(place).collect());
        let edges = mesh.loose_edges().iter();
        let edges = edges.map(|edge| edge.iter().map(place).collect());
        let all = faces.chain(edges).map(|outline: Vec<DVec3>| {
            let middle = outline.iter().sum::<DVec3>() / outline.len() as f64;
            (middle, outline)
        });
        all.collect()
    };
    let (own, mut others) = (outlines(one), outlines(other));
    let is_close = |a: DVec3, b: DVec3| (a - b).abs().max_element() <= near;
    one.point_count() == other.point_count()
        && own.len() == others.len()
        && own.iter().all(|(middle, outline)| {
            let count = outline.len();
            let found = others.iter().position(|(there, other)| {
                let back: Vec<_> = other.iter().rev().copied().collect();
                let fits = |other: &[DVec3], first: usize| {
                    let turned = other.iter().cycle().skip(first);
                    outline.iter().zip(turned).all(|(&a, &b)| is_close(a, b))
                };
                is_close(*middle, *there)
                    && other.len() == count
                    && (0..count).any(|it| fits(other, it) || any_side && fits(&back, it))
            });
            found.map(|found| others.swap_remove(found)).is_some()
        })
}

/// Everything 8192 times as large or small; a power of two does not round.
fn scaled(case: &Case, scale: f32) -> Case {
    let by = |place: [f32; 3]| place.map(|value| value * scale);
    let points = case.mesh.points().iter().map(|&point| by(point)).collect();
    let mut command = case.command.clone();
    match &mut command {
        Command::RipElements { offset } => *offset = by(*offset),
        Command::SpinElements { pivot, rise, .. } => {
            *pivot = pivot.map(by);
            *rise *= scale;
        }
        Command::ShearElements { pivot, soft, .. } => {
            *pivot = by(*pivot);
            if let Some(soft) = soft {
                soft.radius *= scale;
            }
        }
        _ => {}
    }
    Case {
        mesh: case.mesh.with_points(points).unwrap(),
        transform: Transform {
            position: by(case.transform.position),
            ..case.transform
        },
        command,
        ..case.clone()
    }
}

/// The same thing with other numbers for points and faces.
fn renumbered(case: &Case, dice: &mut Dice) -> Case {
    let mut shuffled = |count: usize| {
        let mut order: Vec<u32> = (0..count as u32).collect();
        for at in (1..count).rev() {
            order.swap(at, dice.below(at + 1));
        }
        order
    };
    let mesh = &case.mesh;
    // By old number the new one.
    let (points, faces) = (shuffled(mesh.point_count()), shuffled(mesh.face_count()));
    let mut places = vec![[0.0; 3]; points.len()];
    for (&new, &place) in points.iter().zip(mesh.points()) {
        places[new as usize] = place;
    }
    let mut outlines = vec![(vec![], false); faces.len()];
    for (old, &new) in faces.iter().enumerate() {
        let face = mesh.face(old).unwrap().iter();
        let mut face: Vec<_> = face.map(|&point| points[point as usize]).collect();
        let first = new as usize % face.len();
        face.rotate_left(first);
        outlines[new as usize] = (face, mesh.is_smooth(old));
    }
    let slices: Vec<_> = outlines.iter().map(|(face, _)| face.as_slice()).collect();
    let point = |point: u32| points[point as usize];
    let edges = mesh.loose_edges().iter();
    let new = from_faces(places, &slices)
        .with_loose_edges(edges.map(|edge| edge.map(point)).collect())
        .unwrap()
        .with_smooth(outlines.iter().map(|it| it.1).collect())
        .unwrap();
    let elements = match &case.elements {
        Elements::Points(list) => Elements::Points(list.iter().map(|&it| point(it)).collect()),
        Elements::Edges(list) => Elements::Edges(list.iter().map(|it| it.map(point)).collect()),
        Elements::Faces(list) => {
            Elements::Faces(list.iter().map(|&it| faces[it as usize]).collect())
        }
    };
    let mut command = case.command.clone();
    if let Command::WeldPoints { to } = &mut command {
        *to = point(*to);
    }
    Case {
        mesh: new,
        elements: elements.tidied(),
        command,
        ..case.clone()
    }
}

fn turned_over(mesh: &MeshData) -> MeshData {
    let points = mesh.points().iter().map(|&[x, y, z]| [-x, y, z]);
    let faces: Vec<Vec<u32>> = mesh
        .faces()
        .map(|face| face.iter().rev().copied().collect())
        .collect();
    let faces: Vec<_> = faces.iter().map(Vec::as_slice).collect();
    let smooth = (0..mesh.face_count()).map(|face| mesh.is_smooth(face));
    from_faces(points.collect(), &faces)
        .with_loose_edges(mesh.loose_edges().to_vec())
        .unwrap()
        .with_smooth(smooth.collect())
        .unwrap()
}

/// What stands in the mirror, left and right swapped.
fn reflected(case: &Case) -> Case {
    let over = |[x, y, z]: [f32; 3]| [-x, y, z];
    let mut command = case.command.clone();
    match &mut command {
        Command::RipElements { offset } => *offset = over(*offset),
        Command::SlidePoints { direction, .. } => *direction = over(*direction),
        Command::SpinElements {
            angle, axis, pivot, ..
        } => {
            *angle = -*angle;
            *axis = over(*axis);
            *pivot = pivot.map(over);
        }
        Command::ShearElements {
            along,
            up,
            angle,
            pivot,
            ..
        } => {
            if *along == Axis::X || *up == Axis::X {
                *angle = -*angle;
            }
            *pivot = over(*pivot);
        }
        _ => {}
    }
    Case {
        mesh: turned_over(&case.mesh),
        command,
        ..case.clone()
    }
}

/// Whether a point moves along one of its edges, and nothing but the triangles at this edge has to
/// disappear: no other way leads from the one to the other over a single point.
fn is_simple(case: &Case, to: u32) -> bool {
    let Elements::Points(points) = &case.elements else {
        return false;
    };
    let &[from] = &points[..] else {
        return false;
    };
    let topology = Topology::of(&case.mesh);
    let near = |point: u32| -> BTreeSet<u32> {
        let edges = topology.edges_at(point).iter();
        edges.flat_map(|&edge| topology.ends(edge)).collect()
    };
    let Some(edge) = topology.edge_between(from.min(to), from.max(to)) else {
        return false;
    };
    let faces = topology.sides(edge).iter().map(|&side| topology.face(side));
    let triangles = faces
        .filter(|&face| topology.corners(face).len() == 3)
        .count();
    let shared = near(from).intersection(&near(to)).count();
    shared == 2 + triangles
}

/// How many points lie only between two faces, and not on a straight line.
fn bends(mesh: &MeshData) -> usize {
    let topology = Topology::of(mesh);
    let place = |point: u32| exact(mesh.points()[point as usize]);
    let is_bend = |&point: &u32| {
        let &[a, b] = topology.edges_at(point) else {
            return false;
        };
        let way = |edge: u32| {
            let far = topology.ends(edge).into_iter().find(|&end| end != point);
            (place(far.unwrap()) - place(point)).normalize_or_zero()
        };
        let has_two = |edge: u32| topology.sides(edge).len() == 2;
        has_two(a) && has_two(b) && way(a).dot(way(b)) > -0.99
    };
    (0..mesh.point_count() as u32).filter(is_bend).count()
}

/// What breaks a rule that holds for every tool, or for this one.
fn judge(case: &Case, dice: &mut Dice) -> Vec<&'static str> {
    let mut found = vec![];
    let mut must = |is_true: bool, rule: &'static str| {
        if !is_true {
            found.push(rule);
        }
    };
    let mut session = case.session();
    let before = session.document().clone();
    let result = session.execute(case.command.clone());
    if let Err(error) = result {
        must(*session.document() == before, "an error changes nothing");
        let same = |other: &Case| other.result().err();
        for scale in [8192.0, 1.0 / 8192.0] {
            must(
                same(&scaled(case, scale))
                    .is_some_and(|it| it.report().code == error.report().code),
                "size: the same error",
            );
        }
        must(
            same(&renumbered(case, dice)).is_some(),
            "numbers: also an error",
        );
        return found;
    }
    check(session.document());
    let after = session.document().clone();
    let new = mesh(&session).clone();
    // As with `mesh.merge`, no edges or faces are left where points come together.
    let is_weld = matches!(case.command, Command::WeldPoints { .. });
    let has_any = !selected(&session).is_empty();
    must(
        has_any || is_weld && case.elements.kind() != POINTS,
        "something is selected",
    );
    session.undo().unwrap().unwrap();
    must(*session.document() == before, "undo leads back");
    session.redo().unwrap().unwrap();
    must(*session.document() == after, "redo leads there");
    must(case.result().as_ref() == Ok(&new), "always the same");
    session.undo().unwrap().unwrap();
    session.preview(case.command.clone()).unwrap();
    session.cancel();
    must(
        *session.document() == before,
        "a preview leaves nothing behind",
    );
    session.preview(case.command.clone()).unwrap();
    session.commit();
    must(*session.document() == after, "dragging leads to the same");
    if session.repeat_last().is_ok() {
        check(session.document());
    }
    session = case.session();
    session.execute(case.command.clone()).unwrap();

    let old = &case.mesh;
    let (was, is) = (flaws(old, case.transform), flaws(&new, case.transform));
    for all in [false, true] {
        let mesh = old.clone().with_smooth(vec![all; old.face_count()]);
        let case = Case {
            mesh: mesh.unwrap(),
            ..case.clone()
        };
        let same = |mesh: &MeshData| (0..mesh.face_count()).all(|it| mesh.is_smooth(it) == all);
        must(
            case.result().is_ok_and(|it| same(&it) || was.loose > 0),
            "smooth or not stays so",
        );
    }
    let smooth = |mesh: &MeshData| -> Vec<bool> {
        (0..mesh.face_count())
            .map(|it| mesh.is_smooth(it))
            .collect()
    };
    let has_rise = matches!(case.command, Command::SpinElements { rise, .. } if rise != 0.0);
    // On even meshes a point can come to lie on the line between two others.
    let has_own_way = matches!(case.command, Command::RipElements { .. }) || is_weld;
    let may_be_flat = has_rise || has_own_way && !case.is_uneven;
    must(is.flat <= was.flat || may_be_flat, "no new flat faces");
    must(
        is.doubles <= was.doubles || was.doubles > 0,
        "no new double faces",
    );
    match &case.command {
        Command::UnsubdivideFaces { .. } => {
            must(is.crowded <= was.crowded, "no new crowded edges");
            must(is.disagreeing <= was.disagreeing, "faces agree");
            must(was.open > 0 || is.open == 0, "closed stays closed");
            must(is.loose <= was.loose, "no new loose edges");
            must(is.alone <= was.alone, "no new lone points");
            must(bends(&new) <= bends(old), "no points left behind");
            let places: HashSet<_> = old.points().iter().map(|it| it.map(f32::to_bits)).collect();
            let mut points = new.points().iter();
            must(
                points.all(|it| places.contains(&it.map(f32::to_bits))),
                "points stay",
            );
        }
        Command::SlidePoints { .. } | Command::ShearElements { .. } => {
            must(new.corners() == old.corners(), "the same faces");
            must(new.loose_edges() == old.loose_edges(), "the same edges");
            must(smooth(&new) == smooth(old), "smooth faces stay so");
            must(is.close <= was.close, "no points at one place");
        }
        Command::WeldPoints { to } => {
            if is_simple(case, *to) {
                must(is.crowded <= was.crowded, "no new crowded edges");
                must(is.alone <= was.alone, "no new lone points");
                must(was.open > 0 || is.open == 0, "closed stays closed");
                // At a rim, the edges of a triangle that disappears are left.
                must(is.loose <= was.loose || was.open > 0, "no new loose edges");
            }
            let target = old.points()[*to as usize];
            must(new.points().contains(&target), "the target stays");
        }
        Command::RipElements { .. } => {
            must(is.crowded <= was.crowded, "no new crowded edges");
            must(
                is.disagreeing <= was.disagreeing || was.crowded > 0,
                "faces agree",
            );
            must(is.loose == was.loose, "the same loose edges");
            must(is.alone == was.alone, "no new lone points");
            must(smooth(&new) == smooth(old), "smooth faces stay so");
            must(
                is.close > 0 || new.point_count() > old.point_count(),
                "it is open",
            );
            // Whatever lies elsewhere now belongs to what is selected.
            let places: HashSet<_> = old.points().iter().map(|it| it.map(f32::to_bits)).collect();
            let topology = Topology::of(&new);
            let marks = Marks::new(selected(&session), &topology);
            let mut points = new.points().iter().enumerate();
            must(
                points.all(|(point, place)| {
                    marks.points[point] || places.contains(&place.map(f32::to_bits))
                }),
                "what was pulled is selected",
            );
        }
        Command::SpinElements { .. } => {
            must(is.alone <= was.alone, "no new lone points");
            // Faces that only touch each other in a point are pulled apart there.
            let marks = Marks::new(&case.elements, &Topology::of(old)).faces;
            let is_plain = case.is_uneven && !marks.contains(&true);
            must(is.close <= was.close || !is_plain, "no points at one place");
            if was.open + was.crowded + was.disagreeing == 0 && new.face_count() > 0 {
                let is_sheet = old.face_count() == 0;
                must(is.disagreeing == 0, "faces agree");
                if matches!(case.elements, Elements::Faces(_)) && !is_sheet {
                    must(is.open == 0, "closed stays closed");
                }
            }
        }
        _ => {}
    }

    // Size does not matter: nothing in the tools may know what a metre is.
    for scale in [8192.0_f32, 1.0 / 8192.0] {
        let other = scaled(case, scale).result();
        let is_same = other.as_ref().is_ok_and(|other| {
            let points = other.points().iter().zip(new.points());
            other.corners() == new.corners()
                && points.into_iter().all(|(other, own)| {
                    (0..3).all(|axis| (other[axis] / scale - own[axis]).abs() <= 1e-6)
                })
        });
        must(is_same, "size: the same shape");
        let large = Case {
            transform: Transform {
                scale: case.transform.scale.map(|it| it * scale),
                ..scaled(case, scale).transform
            },
            mesh: case.mesh.clone(),
            ..scaled(case, scale)
        };
        must(large.result().as_ref() == Ok(&new), "scale: the same shape");
    }
    // Where two ways are equally good, the one with the lower number is taken. Which rows go is
    // the matter of `undividing_leads_back`.
    let is_ripped_apart = was.crowded > 0 && matches!(case.command, Command::RipElements { .. });
    let is_undivided = matches!(case.command, Command::UnsubdivideFaces { .. });
    if !case.is_uneven || is_ripped_apart || is_undivided {
        return found;
    }
    // Lines that ask for different sides cannot all have theirs.
    let any_side = matches!(case.command, Command::SpinElements { .. });
    let is_same = |other: MeshData| looks_same(&other, &new, 1e-5, any_side);
    must(
        renumbered(case, dice).result().is_ok_and(is_same),
        "numbers do not matter",
    );
    // Which side of an opening goes along is, if both are equally far, a matter of left and right.
    let has_a_tie = matches!(case.command, Command::RipElements { .. });
    if case.transform == Transform::default() && !has_a_tie {
        let other = reflected(case).result();
        must(
            other.is_ok_and(|it| is_same(turned_over(&it))),
            "left and right are alike",
        );
    }
    found
}

#[test]
fn everything_keeps_the_rules() {
    let cases = std::env::var("REVIEW_CASES").ok();
    let cases: usize = cases.and_then(|it| it.parse().ok()).unwrap_or(600);
    let mut dice = Dice(20_261_224);
    let zoo = zoo();
    let mut found: BTreeMap<(&str, &str, &str), (usize, String)> = BTreeMap::new();
    let mut done: BTreeMap<&str, [usize; 2]> = BTreeMap::new();
    for number in 0..cases {
        let tool = TOOLS[number % TOOLS.len()];
        let (name, mesh) = dice.one_of(&zoo);
        let smooth = (0..mesh.face_count()).map(|_| dice.below(2) == 0);
        let mesh = mesh.with_smooth(smooth.collect()).unwrap();
        let is_uneven = dice.below(2) == 0;
        let mesh = if is_uneven {
            uneven(&mesh, &mut dice)
        } else {
            mesh
        };
        let transform = match dice.below(3) {
            0 => crooked(),
            _ => Transform::default(),
        };
        let case = Case {
            name,
            is_uneven,
            elements: any_selection(&mut dice, &mesh),
            command: any_command(&mut dice, tool, &mesh, transform),
            transform,
            mesh,
        };
        let worked = usize::from(case.result().is_ok());
        done.entry(tool).or_default()[worked] += 1;
        for rule in judge(&case, &mut dice) {
            let example = || (0, format!("{case:?}"));
            let entry = found.entry((tool, rule, name)).or_insert_with(example);
            entry.0 += 1;
            // The shortest example says the most.
            let text = format!("{case:?}");
            if text.len() < entry.1.len() {
                entry.1 = text;
            }
        }
    }
    for (tool, [refused, worked]) in done {
        println!("{tool}: {worked} worked, {refused} were refused");
    }
    for ((tool, rule, _), (count, example)) in &found {
        println!("{tool}: {rule}: {count} times, e.g. {example}");
    }
    assert!(found.is_empty());
}

/// Whether it looks the same in the mirror, up to a thousandth part.
fn is_even(mesh: &MeshData) -> bool {
    // A face in the mirror is its own image, but seen from the other side.
    let is_beside = |face: &&[u32]| {
        let mut points = face.iter().map(|&point| mesh.points()[point as usize]);
        points.any(|[x, ..]| x.abs() > 1e-4)
    };
    let faces: Vec<_> = mesh.faces().filter(is_beside).collect();
    let edges = mesh.loose_edges().to_vec();
    let mesh = from_faces(mesh.points().to_vec(), &faces);
    let mesh = mesh.with_loose_edges(edges).unwrap();
    looks_same(&mesh, &turned_over(&mesh), 1e-3, false)
}

#[test]
fn both_sides_stay_even() {
    let cases = std::env::var("REVIEW_CASES").ok();
    let cases: usize = cases.and_then(|it| it.parse().ok()).unwrap_or(600);
    let mut dice = Dice(7);
    let mut zoo = zoo();
    zoo.retain(|(_, mesh)| is_even(mesh));
    println!("{:?}", zoo.iter().map(|it| it.0).collect::<Vec<_>>());
    let mut found: BTreeMap<(&str, String), (usize, String)> = BTreeMap::new();
    let mut done: BTreeMap<(&str, String), usize> = BTreeMap::new();
    for number in 0..cases {
        let tool = TOOLS[number % TOOLS.len()];
        let (name, mesh) = dice.one_of(&zoo);
        let transform = match dice.below(3) {
            0 => crooked(),
            _ => Transform::default(),
        };
        let command = any_command(&mut dice, tool, &mesh, transform);
        let case = Case {
            name,
            is_uneven: false,
            elements: any_selection(&mut dice, &mesh),
            command,
            transform,
            mesh,
        };
        let mut session = edit(case.mesh.clone(), transform);
        let kind = case.elements.kind();
        run(&mut session, Command::SelectKind { kind });
        if session.execute(Command::SetMirror { on: true }).is_err() {
            continue;
        }
        select(&mut session, case.elements.clone());
        let in_mirror = |mesh: &MeshData| mesh.points().iter().filter(|it| it[0] == 0.0).count();
        let before = session.document().clone();
        let mut broken = vec![];
        let weld = Command::name(&case.command) == "mesh.weld";
        let outcome = match session.execute(case.command.clone()) {
            Err(error) => {
                if *session.document() != before {
                    broken.push("an error changes nothing");
                }
                error.report().code.to_owned()
            }
            Ok(_) => {
                check(session.document());
                let new = self::mesh(&session);
                if !is_even(new) {
                    broken.push("both sides are alike");
                }
                if selected(&session).is_empty() && !(weld && kind != POINTS) {
                    broken.push("something is selected");
                }
                let is_same = matches!(tool, "mesh.shear" | "mesh.slidePoints");
                if is_same && in_mirror(new) < in_mirror(&case.mesh) {
                    broken.push("the seam stays in the mirror");
                }
                let (was, is) = (flaws(&case.mesh, transform), flaws(new, transform));
                if is.doubles > was.doubles && !weld {
                    broken.push("no new double faces");
                }
                if is.crowded > was.crowded && !weld {
                    broken.push("no new crowded edges");
                }
                "worked".to_owned()
            }
        };
        *done.entry((tool, outcome)).or_default() += 1;
        for rule in broken {
            let text = format!("{case:?}");
            let entry = found.entry((tool, rule.to_owned()));
            let entry = entry.or_insert_with(|| (0, text.clone()));
            entry.0 += 1;
            if text.len() < entry.1.len() {
                entry.1 = text;
            }
        }
    }
    println!("{done:?}");
    for ((tool, rule), (count, example)) in &found {
        println!("{tool}: {rule}: {count} times, e.g. {example}");
    }
    assert!(found.is_empty());
}

/// Moves one value of the last operation over its whole range, as the panel does, and says where
/// the result is not the one that the tool gives at once, or jumps.
fn sweep(
    name: &str,
    start: &Case,
    values: &[f32],
    most: f64,
    command: impl Fn(f32) -> Command,
) -> Vec<String> {
    let mut found = vec![];
    let base = start.session();
    let mut session = base.clone();
    session.execute(start.command.clone()).unwrap();
    let mut last: Option<(f32, MeshData)> = None;
    let mut refused: BTreeMap<String, Vec<f32>> = BTreeMap::new();
    for &value in values {
        let command = command(value);
        let mut fresh = base.clone();
        let result = fresh.execute(command.clone());
        let shown = session.document().clone();
        match (session.adjust_last(command), result) {
            (Ok(_), Ok(_)) if session.document() == fresh.document() => {}
            // Turned down until nothing is left of it, and up again.
            (Ok(_), Err(CoreError::NothingChanges)) if session.document() == base.document() => {
                continue;
            }
            (Err(a), Err(b)) if a.report().code == b.report().code => {
                if *session.document() != shown {
                    found.push(format!("{name}: {value}: an error changed something"));
                }
                refused
                    .entry(a.report().code.to_owned())
                    .or_default()
                    .push(value);
                continue;
            }
            other => {
                found.push(format!("{name}: {value}: adjusting differs {other:?}"));
                continue;
            }
        }
        check(session.document());
        let new = mesh(&session).clone();
        let is = flaws(&new, start.transform);
        let was = flaws(&start.mesh, start.transform);
        // With 0 both sides of what opened lie at one place, and a spring can end where it began.
        let is_new = matches!(start.command.name(), "mesh.rip" | "mesh.spin");
        let are_close = is.close > was.close && !is_new;
        if is.flat > was.flat || is.doubles > was.doubles || are_close {
            found.push(format!("{name}: {value}: {is:?}"));
        }
        if let Some((before, old)) = &last {
            match old.corners() == new.corners() {
                false => println!(
                    "{name}: {before} -> {value}: {:?} -> {:?}",
                    counts(old),
                    counts(&new)
                ),
                true => {
                    let ways = old.points().iter().zip(new.points());
                    let ways = ways.map(|(&a, &b)| exact(a).distance(exact(b)));
                    let way = ways.fold(0.0, f64::max);
                    if way > most * f64::from(value - before).abs() + 1e-5 {
                        found.push(format!("{name}: {before} -> {value}: jumps {way}"));
                    }
                }
            }
        }
        last = Some((value, new));
    }
    println!("{name}: refused {refused:?}");
    found
}

fn steps(low: f32, high: f32, count: u32) -> Vec<f32> {
    let step = |at| low + (high - low) * at as f32 / count as f32;
    (0..=count).map(step).collect()
}

#[test]
fn adjusting_never_jumps() {
    let case = |name, mesh: MeshData, elements, command| Case {
        name,
        is_uneven: false,
        mesh,
        elements,
        command,
        transform: Transform::default(),
    };
    let spin = |angle, steps, axis, pivot, rise| Command::SpinElements {
        angle,
        steps,
        axis,
        pivot,
        rise,
    };
    let mut found = vec![];
    let mut angles = steps(-TAU, TAU, 72);
    angles.extend(
        [-1e-2, 1e-2]
            .into_iter()
            .chain([3e-3, 9e-5, 5e-6, 1e-6].map(|less| TAU - less)),
    );
    angles.sort_by(f32::total_cmp);
    let up = [0.0, 0.0, 1.0];
    let points = vec![
        [0.0, 0.0, 0.0],
        [0.5, 0.0, 0.0],
        [0.7, 0.0, 1.0],
        [0.4, 0.0, 1.5],
    ];
    let line = MeshData::new(points, vec![0], vec![]).unwrap();
    let line = line.with_loose_edges(vec![[0, 1], [1, 2], [2, 3]]).unwrap();
    let edges = Elements::Edges(line.loose_edges().to_vec());
    let vase = case("vase", line, edges, spin(1.0, 12, up, None, 0.0));
    let sheet = |x: f32| {
        let points = vec![
            [x, 0.0, 0.0],
            [x + 0.4, 0.0, 0.0],
            [x + 0.4, 0.0, 0.4],
            [x, 0.0, 0.4],
        ];
        from_faces(points, &[&[0, 1, 2, 3]])
    };
    let ring = case(
        "ring",
        sheet(1.0),
        Elements::Faces(vec![0]),
        spin(1.0, 12, up, None, 0.0),
    );
    let hinge = Some([0.6, 0.0, 1.0]);
    let side = [0.0, 1.0, 0.0];
    let bend = spin(1.0, 12, side, hinge, 0.0);
    let bend = case("bend", cube(1.0).unwrap(), Elements::Faces(vec![1]), bend);
    for start in [&vase, &ring, &bend] {
        let Command::SpinElements { axis, pivot, .. } = start.command else {
            panic!("a spin");
        };
        for (rise, what) in [
            (0.0, "angle"),
            (0.5, "angle with a rise"),
            (-0.5, "angle, down"),
        ] {
            let name = format!("{} {what}", start.name);
            let turn = |angle| spin(angle, 12, axis, pivot, rise);
            found.extend(sweep(&name, start, &angles, 2.0, turn));
        }
        let mut rises = steps(-2.0, 2.0, 80);
        rises.extend([-1e-3, -1e-5, -1e-7, 1e-7, 1e-5, 1e-3]);
        rises.sort_by(f32::total_cmp);
        for angle in [TAU, 1.0, -PI] {
            let name = format!("{} rise at {angle}", start.name);
            let turn = |rise| spin(angle, 12, axis, pivot, rise);
            found.extend(sweep(&name, start, &rises, 1.5, turn));
        }
        let counts = [1.0, 2.0, 3.0, 4.0, 5.0, 7.0, 32.0, 200.0, 1001.0];
        for angle in [TAU, FRAC_PI_2] {
            let name = format!("{} steps at {angle}", start.name);
            let turn = |steps: f32| spin(angle, steps as u32, axis, pivot, 0.0);
            // Many steps on a small way: only that it works.
            found.extend(sweep(&name, start, &counts, 1e9, turn));
        }
        let name = format!("{} pivot", start.name);
        let turn = |x| spin(1.0, 12, axis, Some([x, 0.0, 1.0]), 0.0);
        found.extend(sweep(&name, start, &steps(-2.0, 2.0, 81), 2.0, turn));
    }

    let lean = |angle, height| Command::ShearElements {
        along: Axis::X,
        up: Axis::Z,
        angle,
        pivot: [0.0, 0.0, height],
        soft: None,
    };
    let start = case(
        "lean",
        cube(1.0).unwrap(),
        Elements::Faces(vec![1]),
        lean(0.5, 0.0),
    );
    let angles = steps(-89.0_f32.to_radians(), 89.0_f32.to_radians(), 178);
    let to_lean = |angle| lean(angle, 0.0);
    found.extend(sweep("lean", &start, &angles, 4000.0, to_lean));
    let to_lean = |height| lean(1.0, height);
    found.extend(sweep(
        "lean from",
        &start,
        &steps(-3.0, 3.0, 60),
        2.0,
        to_lean,
    ));

    let softly = |radius| Command::ShearElements {
        along: Axis::X,
        up: Axis::Y,
        angle: 0.5,
        pivot: [0.0; 3],
        soft: Some(Soft {
            radius,
            falloff: Falloff::Smooth,
            connected: false,
        }),
    };
    let grid = plane_grid(1.0, 4).unwrap();
    let start = case("softly", grid, Elements::Points(vec![6, 12]), softly(0.5));
    found.extend(sweep("softly", &start, &steps(0.0, 3.0, 120), 20.0, softly));

    let slide = |amount| Command::SlidePoints {
        direction: [1.0, 0.2, 0.1],
        amount,
    };
    let grid = plane_grid(1.0, 4).unwrap();
    let start = case(
        "slide",
        grid.clone(),
        Elements::Points(vec![6, 12]),
        slide(0.5),
    );
    let mut amounts = steps(0.0, 1.0, 50);
    amounts.pop();
    found.extend(sweep("slide", &start, &amounts, 1.0, slide));

    for (name, elements) in [
        ("rip point", Elements::Points(vec![12])),
        ("rip edge", Elements::Edges(vec![[11, 12], [12, 13]])),
        ("rip face", Elements::Faces(vec![5, 6])),
    ] {
        for (which, way) in [
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.6, 0.7, 0.0],
        ]
        .into_iter()
        .enumerate()
        {
            let rip = |far: f32| Command::RipElements {
                offset: way.map(|part| part * far),
            };
            let start = case(name, grid.clone(), elements.clone(), rip(0.1));
            let mut far = steps(-0.2, 0.2, 40);
            far.extend([-1e-3, -1e-5, -1e-7, 1e-7, 1e-5, 1e-3]);
            far.sort_by(f32::total_cmp);
            let name = format!("{name} {which}");
            found.extend(sweep(&name, &start, &far, 1.0, rip));
        }
    }

    let undivide = |cuts: f32| Command::UnsubdivideFaces { cuts: cuts as u32 };
    let many = plane_grid(1.0, 12).unwrap();
    let all = Elements::Faces((0..144).collect());
    let start = case("undivide", many, all, undivide(1.0));
    let mut cuts = steps(0.0, 14.0, 14);
    cuts.extend([50.0, 100.0, 101.0]);
    found.extend(sweep("undivide", &start, &cuts, 1e9, undivide));
    for text in &found {
        println!("{text}");
    }
    assert!(found.is_empty(), "{} of them", found.len());
}

/// A row and its image that end at the same edge with more than two faces cut it in two places.
#[test]
fn rows_that_end_at_a_crowded_edge_can_be_cut_or_not() {
    let mut session = edit(hourglass(), Transform::default());
    let edges = vec![[2, 3], [0, 1], [2, 6], [6, 8]];
    select(&mut session, Elements::Edges(edges));
    let spin = Command::SpinElements {
        angle: TAU,
        steps: 4,
        axis: [0.0, 0.0, -0.5],
        pivot: None,
        rise: -0.5,
    };
    run(&mut session, spin);
    run(&mut session, Command::SetMirror { on: true });
    for face in 0..mesh(&session).face_count() as u32 {
        let mut session = session.clone();
        select(&mut session, Elements::Faces(vec![face]));
        let before = session.document().clone();
        let cut = Command::CutLoop {
            edge: None,
            cuts: 1,
            slide: -0.75,
        };
        match session.execute(cut) {
            Ok(_) => check(session.document()),
            Err(_) => assert_eq!(session.document(), &before),
        }
    }
}

/// `cargo test --release -p polyfinch-core --lib review::speed -- --ignored --nocapture`
#[test]
#[ignore = "only measures"]
fn speed() {
    let grid = plane_grid(1.0, 224).unwrap();
    let ball = Shape::Sphere {
        radius: 0.5,
        segments: 320,
        rings: 160,
    };
    let some = |count: u32| Elements::Points((0..count).map(|it| it * 40 + 20_000).collect());
    let line = |count: u32| (0..count).map(|it| [22_612 + it, 22_613 + it]).collect();
    let faces = |count: u32| Elements::Faces((20_000..20_000 + count).collect());
    let offset = [0.02, 0.01, 0.1];
    let slide = Command::SlidePoints {
        direction: [1.0, 0.3, 0.1],
        amount: 0.4,
    };
    let shear = |soft| Command::ShearElements {
        along: Axis::X,
        up: Axis::Y,
        angle: 0.3,
        pivot: [0.0; 3],
        soft,
    };
    let soft = Some(Soft {
        radius: 0.2,
        falloff: Falloff::Smooth,
        connected: true,
    });
    let spin = |angle| Command::SpinElements {
        angle,
        steps: 32,
        axis: [0.0, 1.0, 0.0],
        pivot: Some([3.0, 0.0, 0.0]),
        rise: 0.0,
    };
    let all = |mesh: &MeshData| Elements::Faces((0..mesh.face_count() as u32).collect());
    for (shape, mesh) in [("grid", grid), ("ball", ball.mesh().unwrap())] {
        for (what, elements, command) in [
            // What every tool costs at least.
            (
                "move 1 point",
                some(1),
                Command::MoveElements { offset, soft: None },
            ),
            (
                "move 5000 faces",
                faces(5000),
                Command::MoveElements { offset, soft: None },
            ),
            (
                "divide all",
                all(&mesh),
                Command::SubdivideElements { cuts: 1 },
            ),
            ("slide 1 point", some(1), slide.clone()),
            ("slide 500 points", some(500), slide.clone()),
            ("rip 1 point", some(1), Command::RipElements { offset }),
            (
                "rip 60 edges",
                Elements::Edges(line(60)),
                Command::RipElements { offset },
            ),
            (
                "rip 5000 faces",
                faces(5000),
                Command::RipElements { offset },
            ),
            ("weld 1 point", some(1), Command::WeldPoints { to: 30_000 }),
            ("shear 5000 faces", faces(5000), shear(None)),
            ("shear 5000 faces softly", faces(5000), shear(soft)),
            ("shear all", all(&mesh), shear(None)),
            ("spin 1 face", faces(1), spin(1.0)),
            ("spin 5000 faces", faces(5000), spin(1.0)),
            ("spin 60 edges", Elements::Edges(line(60)), spin(1.0)),
            (
                "undivide all",
                all(&mesh),
                Command::UnsubdivideFaces { cuts: 1 },
            ),
            (
                "undivide all by 4",
                all(&mesh),
                Command::UnsubdivideFaces { cuts: 3 },
            ),
        ] {
            let case = Case {
                name: shape,
                is_uneven: false,
                mesh: mesh.clone(),
                transform: Transform::default(),
                elements,
                command,
            };
            let base = case.session();
            for mirror in [false, true] {
                let mut session = base.clone();
                if mirror && session.execute(Command::SetMirror { on: true }).is_err() {
                    continue;
                }
                let mut times = vec![];
                let mut answer = String::from("worked");
                for _ in 0..9 {
                    let start = std::time::Instant::now();
                    if let Err(error) = session.preview(case.command.clone()) {
                        answer = error.report().code.to_owned();
                    }
                    times.push(start.elapsed().as_secs_f64() * 1e3);
                }
                times.sort_by(f64::total_cmp);
                let side = if mirror { "with mirror" } else { "" };
                println!("{shape} {what} {side}: {:.1} ms, {answer}", times[0]);
            }
        }
        let case = Case {
            name: shape,
            is_uneven: false,
            mesh: mesh.clone(),
            transform: Transform::default(),
            elements: some(1),
            command: slide.clone(),
        };
        let session = case.session();
        let start = std::time::Instant::now();
        let rails = session.document().point_rails([0.0; 3]).unwrap();
        let time = start.elapsed().as_secs_f64() * 1e3;
        println!("{shape} rails: {time:.1} ms, {}", rails.unwrap().ends.len());
    }
}

/// `mesh.subdivide` and `mesh.unsubdivide` with the same number lead back to the same shape,
/// however points and faces are numbered in between.
#[test]
fn undividing_leads_back() {
    let mut dice = Dice(3);
    let mut found = vec![];
    for (name, mesh) in zoo() {
        // Two faces with the same points are no grid.
        if mesh.face_count() == 0 || name.starts_with("divided") || name == "two sided" {
            continue;
        }
        let mesh = mesh.with_loose_edges(vec![]).unwrap();
        // More than one cut divides faces with many corners into triangles.
        let most = if name == "cylinder" { 1 } else { 3 };
        for cuts in 1..=most {
            for is_uneven in [false, true] {
                let mesh = if is_uneven {
                    uneven(&mesh, &mut dice)
                } else {
                    mesh.clone()
                };
                let many = divided(mesh.clone(), cuts);
                let case = Case {
                    name,
                    is_uneven,
                    elements: Elements::Faces((0..many.face_count() as u32).collect()),
                    mesh: many,
                    transform: Transform::default(),
                    command: Command::UnsubdivideFaces { cuts },
                };
                let numbered = (0..5).map(|_| renumbered(&case, &mut dice));
                let results: Vec<_> = std::iter::once(case.clone())
                    .chain(numbered)
                    .map(|case| match case.result() {
                        Err(error) => error.report().code.to_owned(),
                        Ok(new) if looks_same(&new, &mesh, 1e-5, false) => "back".to_owned(),
                        Ok(new) => format!("{:?} not {:?}", counts(&new), counts(&mesh)),
                    })
                    .collect();
                if results.iter().any(|it| it != "back") {
                    found.push(format!("{name} {cuts} uneven {is_uneven}: {results:?}"));
                }
            }
        }
    }
    for text in &found {
        println!("{text}");
    }
    assert!(found.is_empty());
}

/// Two triangles on one edge fall onto each other when the corner of the one is pulled onto that
/// of the other. Both of them go, otherwise the body has a hole or a leaf inside.
#[test]
fn welding_across_an_edge_keeps_a_body_closed() {
    let shape = Shape::Icosphere {
        radius: 0.5,
        subdivisions: 2,
    };
    let ball = shape.mesh().unwrap();
    let topology = Topology::of(&ball);
    let mut found = BTreeMap::new();
    for edge in 0..topology.edge_count() as u32 {
        let far = topology.sides(edge).iter().map(|&side| {
            let ahead = topology.next(topology.next(side));
            topology.point(ahead)
        });
        let far: Vec<_> = far.collect();
        let mut session = edit(ball.clone(), Transform::default());
        select(&mut session, Elements::Points(vec![far[0]]));
        run(&mut session, Command::WeldPoints { to: far[1] });
        let is = flaws(mesh(&session), Transform::default());
        let what = format!("{:?} {is:?}", counts(mesh(&session)));
        *found.entry(what).or_insert(0) += 1;
    }
    for (what, count) in &found {
        println!("{count} times {what}");
    }
    assert!(
        found
            .keys()
            .all(|it| it.contains("doubles: 0, crowded: 0, disagreeing: 0, open: 0"))
    );
}
