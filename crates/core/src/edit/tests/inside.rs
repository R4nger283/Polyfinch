//! Faces inside of closed bodies: what `interiorFaces` finds, compared with rooms that are known.

use super::*;

/// A wall of a block of 3 x 3 x 3 rooms.
#[derive(Clone, Copy)]
struct Wall {
    /// Looks along the axis that it stands across.
    corners: [u32; 4],
    /// The two that it parts. 0 is the outside.
    rooms: [u32; 2],
}

const WALLS: usize = 108;
const OUTSIDE: u32 = 0;

fn walls_of_block() -> Vec<Wall> {
    let mut walls = Vec::with_capacity(WALLS);
    for axis in 0..3 {
        let place = |level: u32, b: u32, c: u32| {
            let mut place = [0; 3];
            place[axis] = level;
            place[(axis + 1) % 3] = b;
            place[(axis + 2) % 3] = c;
            place
        };
        let point = |[x, y, z]: [u32; 3]| 16 * x + 4 * y + z;
        let room = |[x, y, z]: [u32; 3]| 1 + 9 * x + 3 * y + z;
        for (level, b, c) in (0..36).map(|it| (it / 9, it / 3 % 3, it % 3)) {
            let around = [[b, c], [b + 1, c], [b + 1, c + 1], [b, c + 1]];
            let below = (level > 0).then(|| room(place(level - 1, b, c)));
            let above = (level < 3).then(|| room(place(level, b, c)));
            walls.push(Wall {
                corners: around.map(|[b, c]| point(place(level, b, c))),
                rooms: [below, above].map(|room| room.unwrap_or(OUTSIDE)),
            });
        }
    }
    walls
}

fn mesh_of(faces: &[Vec<u32>]) -> MeshData {
    let points = (0..64).map(|it| [it / 16, it / 4 % 4, it % 4].map(|x| x as f32));
    with_points(points.collect(), faces)
}

fn with_points(points: Vec<[f32; 3]>, faces: &[Vec<u32>]) -> MeshData {
    let mut starts = vec![0];
    for face in faces {
        starts.push(starts[starts.len() - 1] + face.len() as u32);
    }
    MeshData::new(points, starts, faces.concat()).unwrap()
}

/// The whole block, with its outer faces looking outwards.
fn block() -> Vec<Vec<u32>> {
    let looking = |wall: &Wall| match wall.rooms[0] == OUTSIDE {
        true => turned(&wall.corners),
        false => wall.corners.to_vec(),
    };
    walls_of_block().iter().map(looking).collect()
}

fn turned(face: &[u32]) -> Vec<u32> {
    face.iter().rev().copied().collect()
}

fn search() -> Command {
    let which = ElementTrait::InteriorFaces;
    Command::SelectTrait { which, angle: 0.5 }
}

fn inside_of(mesh: MeshData, transform: Transform) -> Vec<u32> {
    let mut session = edit(mesh, transform);
    match session.execute(search()) {
        Ok(_) => match selected(&session) {
            Elements::Faces(faces) => faces.clone(),
            other => panic!("faces were asked for, not {other:?}"),
        },
        Err(CoreError::NothingFound) => vec![],
        Err(error) => panic!("{error:?}"),
    }
}

fn found(mesh: MeshData) -> Vec<u32> {
    inside_of(mesh, Transform::default())
}

#[test]
fn only_what_cannot_be_seen_is_inside_of_a_block_of_rooms() {
    let is_inside = |wall: &Wall| !wall.rooms.contains(&OUTSIDE);
    let walls = walls_of_block();
    let inside: Vec<u32> = (0..)
        .zip(&walls)
        .filter_map(|(face, wall)| is_inside(wall).then_some(face))
        .collect();
    assert_eq!((walls.len(), inside.len()), (WALLS, 54));
    for transform in [Transform::default(), crooked()] {
        assert_eq!(inside_of(mesh_of(&block()), transform), inside);
    }

    // Without them the skin of the block is left, whole and closed.
    let mut session = edit(mesh_of(&block()), Transform::default());
    run(&mut session, search());
    run(&mut session, Command::DeleteElements {});
    let skin = mesh(&session);
    assert_eq!(skin.face_count(), 54);
    assert!(is_closed(skin));
    assert_near(volume(skin), 27.0);
    assert_eq!(fails(&mut session, search()), CoreError::NothingFound);
}

#[test]
fn a_wall_in_pieces_is_inside_as_well() {
    let halves = |face: &Vec<u32>| [[0, 1, 2], [0, 2, 3]].map(|it| it.map(|at| face[at]).to_vec());
    let faces: Vec<_> = block().iter().flat_map(halves).collect();
    assert_eq!(found(mesh_of(&faces)).len(), 108);
}

#[test]
fn a_fin_is_inside_only_if_it_stands_in_the_room() {
    let body = cube(1.0).unwrap();
    let fin = |out: f32| {
        let [a, b] = [0, 1].map(|point| body.points()[point]);
        let shifted = |[x, y, z]: [f32; 3]| [x * 0.5, y + out, z + out];
        let points = [body.points(), &[shifted(b), shifted(a)]].concat();
        let faces = body.faces().map(<[u32]>::to_vec);
        with_points(points, &faces.chain([vec![0, 1, 8, 9]]).collect::<Vec<_>>())
    };
    // The edge from point 0 to point 1 is below and in front, so inside is above and behind.
    assert_eq!(body.points()[0][1..], [-0.5, 0.0]);
    assert_eq!(body.points()[1][1..], [-0.5, 0.0]);
    assert_eq!(found(fin(0.3)), [6]);
    assert!(found(fin(-0.3)).is_empty());
}

#[test]
fn of_two_faces_in_one_place_one_is_too_many() {
    let body: Vec<_> = cube(1.0).unwrap().faces().map(<[u32]>::to_vec).collect();
    let points = cube(1.0).unwrap().points().to_vec();
    for face in 0..6 {
        let again = [body[face].clone(), turned(&body[face])];
        for mut again in again {
            again.rotate_left(face % 4);
            let mesh = with_points(points.clone(), &[&body[..], &[again]].concat());
            let [extra] = found(mesh.clone())[..] else {
                panic!("one of the two is inside");
            };
            assert!(extra == face as u32 || extra == 6, "{extra}");
            let mut session = edit(mesh, Transform::default());
            run(&mut session, search());
            run(&mut session, Command::DeleteElements {});
            let left = self::mesh(&session);
            assert_eq!(left.face_count(), 6);
            // The one that looks outwards stays.
            assert!(is_closed(left));
            assert_near(volume(left), 1.0);
        }
    }
}

#[test]
fn nothing_is_inside_of_what_has_no_room() {
    for mesh in all_meshes() {
        assert!(found(mesh).is_empty());
    }
    // A sheet that is there twice, and a body without a lid but with a wall in it.
    let sheet = vec![vec![0, 4, 5, 1], vec![1, 5, 4, 0], vec![0, 4, 5, 1]];
    assert!(found(mesh_of(&sheet)).is_empty());
    let is_left = |wall: &&Wall| {
        // The first two rooms in a row; the second one is open.
        wall.rooms == [0, 1]
            || wall.rooms == [1, 2]
            || wall.rooms == [1, 4]
            || wall.rooms == [1, 10]
    };
    let walls = walls_of_block();
    let open: Vec<_> = walls.iter().filter(is_left).collect();
    let mut faces: Vec<_> = open.iter().map(|wall| wall.corners.to_vec()).collect();
    assert_eq!((faces.len(), found(mesh_of(&faces))), (6, vec![]));
    let beside = walls.iter().filter(|wall| wall.rooms == [0, 2]);
    faces.extend(beside.map(|wall| wall.corners.to_vec()));
    assert_eq!((faces.len(), found(mesh_of(&faces))), (8, vec![]));
}

#[test]
fn thousands_of_faces_at_one_edge_take_no_time() {
    // Triangles around one edge like a wheel: between any two of them it is open.
    let turn = |it: u32| (it as f32 * 0.01).sin_cos();
    let rim = (0..20_000).map(|it| [turn(it).0, turn(it).1, 0.5]);
    let points = [[0.0; 3], [0.0, 0.0, 1.0]].into_iter().chain(rim);
    let faces: Vec<_> = (0..20_000).map(|it| vec![0, 1, it + 2]).collect();
    assert!(found(with_points(points.collect(), &faces)).is_empty());
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(400), failure_persistence: None, ..Default::default() })]

    /// Whichever walls are missing and wherever the others look: rooms that are open to the
    /// outside, or to another one that is, belong to it.
    #[test]
    fn rooms_without_some_walls_are_told_apart(
        missing in prop::collection::vec(0..WALLS, 0..40),
        looks_back in prop::collection::vec(any::<bool>(), WALLS),
    ) {
        let mut spaces = Sets::new(28);
        let mut left = Vec::new();
        for (number, wall) in walls_of_block().into_iter().enumerate() {
            match missing.contains(&number) {
                true => spaces.join(wall.rooms[0], wall.rooms[1]),
                false => left.push((wall, looks_back[number])),
            }
        }
        let faces: Vec<_> = left.iter().map(|(wall, looks_back)| match looks_back {
            true => turned(&wall.corners),
            false => wall.corners.to_vec(),
        }).collect();
        let mesh = mesh_of(&faces);
        let mut inside = Vec::new();
        for (face, (wall, _)) in (0..).zip(&left) {
            if wall.rooms.iter().all(|&room| spaces.find(room) != OUTSIDE) {
                inside.push(face);
            }
        }
        // Walls that hang on nothing are a body of their own, which has its own outside.
        let mut bodies = Sets::new(faces.len());
        let topology = Topology::of(&mesh);
        for edge in 0..topology.edge_count() as u32 {
            for pair in topology.sides(edge).windows(2) {
                bodies.join(topology.face(pair[0]), topology.face(pair[1]));
            }
        }
        let is_one = (0..faces.len() as u32).all(|face| bodies.find(face) == 0);
        let found = found(mesh.clone());
        match is_one {
            true => prop_assert_eq!(found, inside),
            false => prop_assert!(found.iter().all(|face| inside.contains(face))),
        }
    }
}
