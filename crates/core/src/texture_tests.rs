use super::*;
use crate::command::Command;
use crate::edit::{ElementKind, Elements, SelectHow};
use crate::examples::PIXEL;
use crate::image::{Facing, ImageBytes, ImageLook, NewImage};
use crate::patterns::Pattern;
use crate::session::Session;
use crate::shapes::Shape;
use crate::transform::Transform;

/// Only the beginning of one, which is all that the core reads.
fn png(width: u32, height: u32) -> ImageBytes {
    let mut chunk = b"IHDR".to_vec();
    chunk.extend(width.to_be_bytes());
    chunk.extend(height.to_be_bytes());
    chunk.extend([8, 2, 0, 0, 0]);
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0d".to_vec();
    bytes.extend(&chunk);
    bytes.extend(crc32fast::hash(&chunk).to_be_bytes());
    ImageBytes::from(&bytes[..])
}

fn run(session: &mut Session, command: Command) {
    let name = command.name();
    let result = session.execute(command);
    assert!(result.is_ok(), "{name}: {result:?}");
}

fn fails(session: &mut Session, command: Command) -> CoreError {
    let before = session.document().clone();
    let error = session.execute(command).unwrap_err();
    assert_eq!(*session.document(), before);
    error
}

/// Boxes with these measures.
fn boxes(sizes: &[[f32; 3]]) -> (Session, Vec<ObjectId>) {
    let mut document = Document::default();
    let mut ids = vec![];
    for (number, &scale) in (0_u8..).zip(sizes) {
        let cube = Shape::Cube { size: 1.0 }.mesh().unwrap();
        let transform = Transform {
            position: [f32::from(number) * 10.0, 0.0, 0.0],
            scale,
            ..Transform::default()
        };
        ids.push(document.add_mesh_object("a", cube, transform));
    }
    (Session::new(document), ids)
}

fn put_on(objects: &[ObjectId], data: &ImageBytes) -> Command {
    Command::TextureObjects {
        objects: objects.to_vec(),
        data: data.clone(),
        map: None,
    }
}

fn put_map(objects: &[ObjectId], data: &ImageBytes, kind: MapKind) -> Command {
    Command::TextureObjects {
        objects: objects.to_vec(),
        data: data.clone(),
        map: Some(kind),
    }
}

fn change(objects: &[ObjectId], texture: TextureChange) -> Command {
    Command::PaintObjects {
        objects: objects.to_vec(),
        paint: Paint::Change(LookChange {
            texture: Some(texture),
            ..LookChange::default()
        }),
    }
}

/// The looks in the slots of an object.
fn looks(document: &Document, id: ObjectId) -> Vec<Option<MaterialLook>> {
    let object = document.object(id).unwrap();
    let mesh = document.mesh(object.mesh).unwrap();
    let material = |face| object.palette.material(mesh.slot(face));
    let look = |id| document.material(id).unwrap().look;
    (0..mesh.face_count())
        .map(|face| material(face).map(look))
        .collect()
}

fn texture(document: &Document, id: ObjectId) -> Texture {
    looks(document, id)[0].unwrap().texture.unwrap()
}

fn is_near(a: [f32; 2], b: [f32; 2]) -> bool {
    DVec2::from(a.map(f64::from)).distance(DVec2::from(b.map(f64::from))) < 1e-5
}

#[test]
fn a_picture_covers_each_object_once() {
    let (mut session, ids) = boxes(&[[2.0, 1.0, 1.0], [0.1; 3]]);
    let before = session.document().clone();
    run(&mut session, put_on(&ids, &png(400, 100)));
    let document = session.document();
    // As wide as the long side, or as high as the sides of the cube, whatever is more.
    let [large, small] = [ids[0], ids[1]].map(|id| texture(document, id));
    assert!(is_near(large.size, [4.0, 1.0]), "{large:?}");
    assert!(is_near(small.size, [0.4, 0.1]), "{small:?}");
    assert_eq!(large.image, small.image);
    assert_eq!(document.images().count(), 1);
    for id in ids {
        assert_eq!(looks(document, id)[0].unwrap().color, WHITE);
        let mesh = document.mesh_of(id).unwrap();
        let texture = texture(document, id);
        for &place in mesh.uvs() {
            let place = texture.place_in_picture(place);
            let is_inside = |it: f32| (-1e-5..=1.0 + 1e-5).contains(&it);
            assert!(place.into_iter().all(is_inside), "{place:?}");
        }
    }
    session.undo().unwrap();
    assert_eq!(*session.document(), before);
}

#[test]
fn another_picture_takes_the_place_of_the_first() {
    let (mut session, ids) = boxes(&[[1.0; 3]]);
    run(&mut session, put_on(&ids, &png(100, 100)));
    let adjusted = TextureAdjustment {
        width: Some(0.25),
        turn: Some(0.5),
        shift: Some([0.1, 0.2]),
    };
    run(&mut session, change(&ids, TextureChange::Adjust(adjusted)));
    let first = texture(session.document(), ids[0]);
    assert!(is_near(first.size, [0.25, 0.25]));
    run(&mut session, put_on(&ids, &png(200, 100)));
    let second = texture(session.document(), ids[0]);
    assert!(is_near(second.size, [0.25, 0.125]), "{second:?}");
    assert_eq!((second.turn, second.shift), (0.5, [0.1, 0.2]));
    // Nothing shows the first one any more.
    let images: Vec<_> = session.document().images().map(|(id, _)| id).collect();
    assert_eq!(images, [second.image]);
}

#[test]
fn the_rest_of_the_look_stays() {
    let (mut session, ids) = boxes(&[[1.0; 3]]);
    let gold = MaterialLook {
        color: Color([200, 100, 0]),
        metallic: 1.0,
        roughness: 0.2,
        ..MaterialLook::default()
    };
    let paint = Paint::Look(gold);
    let objects = ids.clone();
    run(&mut session, Command::PaintObjects { objects, paint });
    run(&mut session, put_on(&ids, &png(1, 1)));
    let look = looks(session.document(), ids[0])[0].unwrap();
    assert_eq!(
        (look.metallic, look.roughness, look.color),
        (1.0, 0.2, WHITE)
    );
    // A colour tints the picture.
    let tint = Paint::Change(LookChange {
        color: Some(gold.color),
        ..LookChange::default()
    });
    let objects = ids.clone();
    run(
        &mut session,
        Command::PaintObjects {
            objects,
            paint: tint,
        },
    );
    let tinted = looks(session.document(), ids[0])[0].unwrap();
    assert_eq!((tinted.color, tinted.texture), (gold.color, look.texture));
    run(&mut session, change(&ids, TextureChange::Remove));
    assert_eq!(looks(session.document(), ids[0])[0], Some(gold));
    assert_eq!(session.document().images().count(), 0);
}

#[test]
fn what_shows_no_picture_has_none_that_could_be_larger() {
    let (mut session, ids) = boxes(&[[1.0; 3]]);
    let before = session.document().clone();
    let wider = TextureAdjustment {
        width: Some(3.0),
        ..TextureAdjustment::default()
    };
    for texture in [TextureChange::Adjust(wider), TextureChange::Remove] {
        // Whether that is an error or no change does not matter.
        let _ = session.execute(change(&ids, texture));
        assert_eq!(*session.document(), before);
    }
}

#[test]
fn a_label_goes_on_one_face() {
    let (mut session, ids) = boxes(&[[2.0, 1.0, 1.0]]);
    let object = ids[0];
    let kind = ElementKind::Faces;
    run(&mut session, Command::StartEditing { object, kind });
    let elements = Elements::Faces(vec![1]);
    let how = SelectHow::Replace;
    run(&mut session, Command::SelectElements { elements, how });
    let data = png(300, 100);
    let label = |faces| Command::TextureFaces {
        data: data.clone(),
        map: None,
        faces,
    };
    run(&mut session, label(None));
    let of_faces = looks(session.document(), object);
    let with_picture = |looks: &[Option<MaterialLook>]| -> Vec<usize> {
        let has_one = |look: &Option<MaterialLook>| look.is_some_and(|it| it.texture.is_some());
        (0..looks.len())
            .filter(|&face| has_one(&looks[face]))
            .collect()
    };
    assert_eq!(with_picture(&of_faces), [1]);
    run(&mut session, label(Some(vec![3])));
    assert_eq!(with_picture(&looks(session.document(), object)), [1, 3]);
    assert_eq!(
        fails(&mut session, label(Some(vec![6]))),
        CoreError::NoSuchElement
    );
}

fn lay(objects: &[ObjectId], layout: Layout) -> Command {
    Command::UnwrapObjects {
        objects: objects.to_vec(),
        layout,
    }
}

#[test]
fn a_picture_goes_with_the_surface_into_another_layout() {
    let (mut session, ids) = boxes(&[[2.0, 1.0, 1.0], [1.0; 3]]);
    run(&mut session, put_on(&ids, &png(200, 100)));
    let before = [0, 1].map(|index| texture(session.document(), ids[index]));
    run(&mut session, lay(&ids[..1], Layout::Square));
    let infos = session.document().object_infos().unwrap();
    let layouts: Vec<_> = infos.iter().map(|info| info.layout).collect();
    assert_eq!(layouts, [Some(Layout::Square), Some(Layout::Pieces)]);
    let square = texture(session.document(), ids[0]);
    assert_eq!((square.size, square.shift), ([1.0; 2], [0.5; 2]));
    assert_eq!(square.image, before[0].image);
    // The other one has nothing to do with it.
    assert_eq!(texture(session.document(), ids[1]), before[1]);

    // Once more, or only packed: whoever has moved the picture there keeps that.
    let adjustment = TextureAdjustment {
        turn: Some(1.0),
        ..TextureAdjustment::default()
    };
    run(
        &mut session,
        change(&ids[..1], TextureChange::Adjust(adjustment)),
    );
    let turned = texture(session.document(), ids[0]);
    run(&mut session, lay(&ids[..1], Layout::Square));
    let objects = ids[..1].to_vec();
    run(&mut session, Command::PackPlaces { objects });
    assert_eq!(texture(session.document(), ids[0]), turned);

    run(&mut session, lay(&ids[..1], Layout::Pieces));
    assert_eq!(texture(session.document(), ids[0]), before[0]);
}

/// A piece that somebody has moved lies otherwise than the program would have put it, but the
/// picture still has to go along when all of them go into a square.
#[test]
fn a_picture_goes_along_after_pieces_were_moved() {
    let size_after = |offset: Option<[f32; 2]>| {
        let (mut session, ids) = boxes(&[[2.0, 1.0, 1.0]]);
        run(&mut session, put_on(&ids, &png(200, 100)));
        if let Some(offset) = offset {
            let (object, kind) = (ids[0], ElementKind::Faces);
            let (elements, how) = (Elements::Faces(vec![0, 1, 2, 3]), SelectHow::Replace);
            run(&mut session, Command::StartEditing { object, kind });
            run(&mut session, Command::SelectElements { elements, how });
            let (angle, factor) = (0.0, [1.0; 2]);
            run(
                &mut session,
                Command::TransformPlaces {
                    offset,
                    angle,
                    factor,
                },
            );
            run(&mut session, Command::StopEditing {});
        }
        let objects = ids.clone();
        run(&mut session, Command::PackPlaces { objects });
        let Texture { size, shift, .. } = texture(session.document(), ids[0]);
        (size, shift)
    };
    let usual = size_after(None);
    assert_eq!(usual, ([1.0; 2], [0.5; 2]));
    for offset in [[5.0, 0.0], [5.0, 5.0], [-5.0, 1.0]] {
        assert_eq!(size_after(Some(offset)), usual, "{offset:?}");
    }
}

/// Whoever paints a picture for a surface that lies in a square paints the whole square.
#[test]
fn a_picture_fills_the_square() {
    let in_a_square = || {
        let (mut session, ids) = boxes(&[[2.0, 1.0, 1.0]]);
        let paint = Paint::Change(LookChange {
            color: Some(Color([0, 0, 255])),
            ..LookChange::default()
        });
        let objects = ids.clone();
        run(&mut session, Command::PaintObjects { objects, paint });
        run(&mut session, lay(&ids, Layout::Square));
        (session, ids)
    };
    let (mut session, ids) = in_a_square();
    let brick = Command::PaintObjects {
        objects: ids.clone(),
        paint: Paint::Pattern(Pattern::Brick),
    };
    let rough = put_map(&ids, &png(300, 200), MapKind::Roughness);
    for first in [None, Some(brick), Some(rough)] {
        let (mut session, ids) = in_a_square();
        let is_map = matches!(first, Some(Command::TextureObjects { .. }));
        if let Some(first) = first {
            run(&mut session, first);
        }
        // The second one takes its place.
        for picture in [png(200, 100), png(100, 100)] {
            run(&mut session, put_on(&ids, &picture));
            let now = texture(session.document(), ids[0]);
            assert_eq!((now.size, now.turn, now.shift), ([1.0; 2], 0.0, [0.5; 2]));
            assert_eq!(now.maps.roughness.is_some(), is_map);
            // In its own colours, not in that of the surface.
            let look = looks(session.document(), ids[0])[0].unwrap();
            assert_eq!(look.color, WHITE);
        }
    }

    // On one of its faces it is a label, and only as large as that.
    let (object, kind) = (ids[0], ElementKind::Faces);
    let (elements, how) = (Elements::Faces(vec![1]), SelectHow::Replace);
    run(&mut session, Command::StartEditing { object, kind });
    run(&mut session, Command::SelectElements { elements, how });
    let data = png(100, 100);
    let label = Command::TextureFaces {
        data,
        map: None,
        faces: None,
    };
    run(&mut session, label);
    let label = looks(session.document(), object)[1].unwrap();
    assert!(label.texture.unwrap().size[0] < 0.9);
}

/// Its size, its bumps and its glow say nothing about the picture that somebody chooses instead.
#[test]
fn a_picture_instead_of_a_pattern_lies_like_the_first_one() {
    let picture = png(200, 100);
    let (mut plain, only) = boxes(&[[2.0, 1.0, 1.0]]);
    run(&mut plain, put_on(&only, &picture));
    let expected = texture(plain.document(), only[0]);
    for pattern in Pattern::ALL {
        let (mut session, ids) = boxes(&[[2.0, 1.0, 1.0]]);
        let (objects, paint) = (ids.clone(), Paint::Pattern(pattern));
        run(&mut session, Command::PaintObjects { objects, paint });
        run(&mut session, put_on(&ids, &picture));
        let look = looks(session.document(), ids[0])[0].unwrap();
        let now = look.texture.unwrap();
        assert_eq!(
            (now.size, now.turn, now.shift, now.maps),
            (expected.size, 0.0, expected.shift, Maps::default()),
            "{pattern:?}"
        );
        assert_eq!((look.color, look.glow, look.metallic), (WHITE, 0.0, 0.0));
    }
}

#[test]
fn a_pattern_stays_as_large_in_another_layout() {
    let (mut session, ids) = boxes(&[[2.0; 3]]);
    run(
        &mut session,
        Command::PaintObjects {
            objects: ids.clone(),
            paint: Paint::Pattern(Pattern::Brick),
        },
    );
    let width = |session: &Session| {
        let document = session.document();
        let mesh = document.mesh_of(ids[0]).unwrap();
        let [a, b] =
            [mesh.uvs_of(0)[0], mesh.uvs_of(0)[1]].map(|uv| DVec2::from(uv.map(f64::from)));
        f64::from(texture(session.document(), ids[0]).size[0]) / a.distance(b)
    };
    let before = width(&session);
    for layout in [Layout::Square, Layout::Pieces] {
        run(&mut session, lay(&ids, layout));
        let now = width(&session);
        assert!(
            (now / before - 1.0).abs() < 1e-3,
            "{layout:?}: {now} {before}"
        );
        assert_eq!(texture(session.document(), ids[0]).shift, [0.0; 2]);
    }
}

/// In a square everything becomes smaller when there is more in it.
#[test]
fn a_pattern_stays_as_large_when_the_square_is_filled_anew() {
    let square = |paint: Command| {
        let (mut session, ids) = boxes(&[[2.0; 3]]);
        run(&mut session, paint);
        run(&mut session, lay(&ids, Layout::Square));
        session
    };
    let (_, ids) = boxes(&[[2.0; 3]]);
    let object = ids[0];
    let brick = Command::PaintObjects {
        objects: ids.clone(),
        paint: Paint::Pattern(Pattern::Brick),
    };
    let mut session = square(brick);
    let edge = |session: &Session| {
        let mesh = session.document().mesh_of(object).unwrap();
        let [a, b] =
            [mesh.uvs_of(0)[0], mesh.uvs_of(0)[1]].map(|uv| DVec2::from(uv.map(f64::from)));
        a.distance(b)
    };
    let size = |session: &Session| f64::from(texture(session.document(), object).size[0]);
    let edit = |session: &mut Session, elements: Elements| {
        let (kind, how) = (elements.kind(), SelectHow::Replace);
        run(session, Command::StartEditing { object, kind });
        run(session, Command::SelectElements { elements, how });
    };
    let ratio = size(&session) / edge(&session);
    let same = |session: &Session| (size(session) / edge(session) / ratio - 1.0).abs() < 1e-3;

    // One piece instead of six: the four walls in a row, with the floor and the ceiling on it.
    let first = edge(&session);
    let mesh = Arc::clone(session.document().mesh_of(object).unwrap());
    let topology = crate::edit::Topology::of(&mesh);
    let height = |point: u32| mesh.points()[point as usize][2];
    let (upright, flat): (Vec<_>, Vec<_>) = topology
        .edges()
        .iter()
        .copied()
        .partition(|&[a, b]| height(a) != height(b));
    let (low, high): (Vec<_>, Vec<_>) = flat.into_iter().partition(|&[a, _]| height(a) < 0.5);
    assert_eq!((upright.len(), low.len(), high.len()), (4, 4, 4));
    let net = [&upright[..1], &low[..3], &high[..3]].concat();
    edit(&mut session, Elements::Edges(net));
    run(&mut session, Command::SetSeam { is_seam: true });
    run(&mut session, Command::StopEditing {});
    assert!((edge(&session) / first - 1.0).abs() > 0.05);
    assert!(
        same(&session),
        "{} {ratio}",
        size(&session) / edge(&session)
    );

    // Somebody makes most of it smaller, and what is left gets more room.
    run(&mut session, lay(&ids, Layout::Square));
    edit(&mut session, Elements::Faces(vec![1, 2, 3, 4, 5]));
    run(
        &mut session,
        Command::TransformPlaces {
            offset: [0.0; 2],
            angle: 0.0,
            factor: [0.2; 2],
        },
    );
    run(&mut session, Command::StopEditing {});
    let first = edge(&session);
    let objects = ids.clone();
    run(&mut session, Command::PackPlaces { objects });
    assert!((edge(&session) / first - 1.0).abs() > 0.05);
    assert!(
        same(&session),
        "{} {ratio}",
        size(&session) / edge(&session)
    );

    // Any other picture stays where somebody has put it.
    let mut session = square(put_on(&ids, &png(10, 10)));
    let bigger = TextureAdjustment {
        width: Some(3.0),
        ..TextureAdjustment::default()
    };
    run(&mut session, change(&ids, TextureChange::Adjust(bigger)));
    let before = texture(session.document(), object);
    edit(&mut session, Elements::Faces(vec![1]));
    run(
        &mut session,
        Command::TransformPlaces {
            offset: [4.0; 2],
            angle: 0.0,
            factor: [1.0; 2],
        },
    );
    run(&mut session, Command::StopEditing {});
    let objects = ids.clone();
    run(&mut session, Command::PackPlaces { objects });
    assert_eq!(texture(session.document(), object), before);
}

#[test]
fn a_material_with_a_picture_lays_out_what_it_is_put_on() {
    let (mut session, ids) = boxes(&[[1.0; 3], [2.0; 3]]);
    run(&mut session, put_on(&ids[..1], &png(10, 10)));
    let has_places =
        |session: &Session, id| !session.document().mesh_of(id).unwrap().uvs().is_empty();
    assert!(!has_places(&session, ids[1]));
    let object = session.document().object(ids[0]).unwrap();
    let material = object.palette.materials().next().unwrap();
    let take = Command::PaintObjects {
        objects: vec![ids[1]],
        paint: Paint::Material(material),
    };
    run(&mut session, take);
    assert!(has_places(&session, ids[1]));
    // The picture is the same size on both.
    let [one, two] = [ids[0], ids[1]].map(|id| texture(session.document(), id));
    assert_eq!(one, two);
}

#[test]
fn impossible_pictures_are_refused() {
    let (mut session, ids) = boxes(&[[1.0; 3]]);
    run(&mut session, put_on(&ids, &png(10, 10)));
    let fine = texture(session.document(), ids[0]);
    let wrong = [
        Texture {
            size: [0.0, 1.0],
            ..fine
        },
        Texture {
            size: [1.0, f32::NAN],
            ..fine
        },
        Texture {
            turn: f32::INFINITY,
            ..fine
        },
        Texture {
            shift: [0.0, 1e9],
            ..fine
        },
    ];
    for texture in wrong {
        let error = fails(&mut session, change(&ids, TextureChange::Put(texture)));
        assert!(
            matches!(error, CoreError::ValueOutOfRange { .. }),
            "{error:?}"
        );
    }
    let id = ImageId(99);
    let unknown = Texture { image: id, ..fine };
    let error = fails(&mut session, change(&ids, TextureChange::Put(unknown)));
    assert_eq!(
        error,
        CoreError::Image(crate::image::ImageError::NotFound { id })
    );
    let no_picture = put_on(&ids, &ImageBytes::from(&b"no picture"[..]));
    assert!(matches!(
        fails(&mut session, no_picture),
        CoreError::Image(_)
    ));
}

#[test]
fn pictures_are_saved_and_copied_with_what_shows_them() {
    let (mut session, ids) = boxes(&[[1.0; 3], [1.0; 3]]);
    run(&mut session, put_on(&ids[..1], &ImageBytes::from(PIXEL)));
    let document = session.document();
    assert_eq!(crate::file::version_for(document), 4);
    let file = document.to_file(None).unwrap();
    assert_eq!(Document::from_file(&file).unwrap(), *document);

    // Only the one that shows it takes it along.
    let part = |id| document.part(&BTreeSet::from([id]));
    let with = part(ids[0]);
    assert_eq!(with.images().count(), 1);
    assert_eq!(part(ids[1]).images().count(), 0);
    let mut other = Document::default();
    let new = other.insert(&with, [0.0; 3]).unwrap();
    let copy = *new.first().unwrap();
    let shown = texture(&other, copy);
    assert_eq!(other.image(shown.image).unwrap().bytes(), PIXEL);
    // Once more it is the same material and the same picture.
    other.insert(&with, [0.0; 3]).unwrap();
    assert_eq!((other.images().count(), other.materials().count()), (1, 1));
}

#[test]
fn further_pictures_lie_where_the_first_one_lies() {
    let (mut session, ids) = boxes(&[[1.0; 3]]);
    let pictures = [
        png(30, 10),
        png(10, 10),
        png(20, 10),
        png(10, 40),
        png(10, 50),
    ];
    let [colors, rough, metal, bumps, light] = &pictures;
    run(&mut session, put_on(&ids, colors));
    let first = texture(session.document(), ids[0]);
    let kinds = [
        (rough, MapKind::Roughness),
        (metal, MapKind::Metallic),
        (bumps, MapKind::Bumps),
        (light, MapKind::Glow),
    ];
    for (data, kind) in kinds {
        run(&mut session, put_map(&ids, data, kind));
    }
    let document = session.document();
    let look = looks(document, ids[0])[0].unwrap();
    let all = look.texture.unwrap();
    assert_eq!(
        Texture {
            maps: first.maps,
            ..all
        },
        first
    );
    // The pictures alone say how it looks at first.
    let numbers = (look.roughness, look.metallic, look.glow, look.glow_color);
    assert_eq!(numbers, (1.0, 1.0, 1.0, Some(WHITE)));
    let shown = all
        .images()
        .map(|id| document.image(id).unwrap().bytes().to_vec());
    let expected = pictures.iter().map(|it| it.as_slice().to_vec());
    assert!(shown.eq(expected));
    assert_eq!(document.images().count(), 5);

    // The next one of a kind only takes its place, whatever the number is by now.
    let duller = LookChange {
        metallic: Some(0.5),
        ..LookChange::default()
    };
    let paint = Paint::Change(duller);
    let objects = ids.clone();
    run(&mut session, Command::PaintObjects { objects, paint });
    run(&mut session, put_map(&ids, rough, MapKind::Metallic));
    let look = looks(session.document(), ids[0])[0].unwrap();
    let maps = look.texture.unwrap().maps;
    assert_eq!((look.metallic, maps.metallic), (0.5, maps.roughness));
    assert_eq!(session.document().images().count(), 4);

    // Other colours keep to the place of the rest, whatever shape their picture has.
    run(&mut session, put_on(&ids, &png(10, 10)));
    assert_eq!(texture(session.document(), ids[0]).size, first.size);

    run(
        &mut session,
        change(&ids, TextureChange::RemoveMap(MapKind::Bumps)),
    );
    let left = texture(session.document(), ids[0]).maps;
    assert_eq!(
        left,
        Maps {
            bumps: None,
            ..maps
        }
    );
    // What only counted beside a picture goes with it.
    run(
        &mut session,
        change(&ids, TextureChange::RemoveMap(MapKind::Glow)),
    );
    let look = looks(session.document(), ids[0])[0].unwrap();
    let numbers = (look.roughness, look.metallic, look.glow, look.glow_color);
    assert_eq!(numbers, (1.0, 0.5, 0.0, None));
    run(&mut session, change(&ids, TextureChange::Remove));
    let look = looks(session.document(), ids[0])[0].unwrap();
    assert_eq!(
        look,
        MaterialLook {
            color: look.color,
            ..MaterialLook::default()
        }
    );
    assert_eq!(session.document().images().count(), 0);
}

#[test]
fn a_further_picture_does_not_need_colours() {
    let (mut session, ids) = boxes(&[[1.0; 3]]);
    let blue = Color([0, 0, 200]);
    let paint = Paint::Look(MaterialLook {
        color: blue,
        ..MaterialLook::default()
    });
    let objects = ids.clone();
    run(&mut session, Command::PaintObjects { objects, paint });
    run(&mut session, put_map(&ids, &png(20, 10), MapKind::Bumps));
    let document = session.document();
    let look = looks(document, ids[0])[0].unwrap();
    let texture = look.texture.unwrap();
    // White paper under the colour that was there.
    assert_eq!(
        (look.color, look.roughness),
        (blue, MaterialLook::default().roughness)
    );
    let white = document.image(texture.image).unwrap();
    assert_eq!((white.bytes(), white.pixels()), (WHITE_PICTURE, [1, 1]));
    assert!(is_near(texture.size, [2.0, 1.0]), "{texture:?}");
    let file = document.to_file(None).unwrap();
    assert_eq!(Document::from_file(&file).unwrap(), *document);
    let unknown = Texture {
        maps: Maps {
            glow: Some(ImageId(99)),
            ..texture.maps
        },
        ..texture
    };
    fails(&mut session, change(&ids, TextureChange::Put(unknown)));
}

#[test]
fn a_place_is_found_in_a_turned_picture() {
    let texture = Texture {
        image: ImageId(1),
        size: [2.0, 1.0],
        turn: std::f32::consts::FRAC_PI_2,
        shift: [1.0, 0.0],
        maps: Maps::default(),
    };
    // Its middle, then half its width along what was to the right and is upwards now.
    assert!(is_near(texture.place_in_picture([1.0, 0.0]), [0.5, 0.5]));
    assert!(is_near(texture.place_in_picture([1.0, 1.0]), [1.0, 0.5]));
    assert!(is_near(texture.place_in_picture([0.5, 0.0]), [0.5, 1.0]));
}

#[test]
fn a_reference_picture_becomes_a_plane_that_shows_the_same() {
    let look = ImageLook {
        opacity: 0.75,
        locked: true,
        ..ImageLook::default()
    };
    let new = |look| NewImage {
        text: "Poster".into(),
        pixels: None,
        position: [1.0, 2.0, 3.0],
        width: 4.0,
        facing: Facing::Right,
        look,
    };
    let mirrored = ImageLook {
        mirrored: true,
        ..look
    };
    let upright = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let as_in_a_mirror = [[1.0, 0.0], [0.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
    for (look, expected) in [(look, upright), (mirrored, as_in_a_mirror)] {
        let (mut session, boxes) = boxes(&[[1.0; 3]]);
        run(
            &mut session,
            new(look).into_command(png(400, 200).as_slice()),
        );
        let card = *session.document().selection().first().unwrap();
        let before = session.document().clone();
        let old = before.object(card).unwrap();
        let command = Command::ImagesToPlanes {
            objects: vec![boxes[0], card],
        };
        run(&mut session, command);

        let document = session.document();
        assert_eq!(document.object(boxes[0]), before.object(boxes[0]));
        let plane = document.object(card).unwrap();
        assert_eq!(plane.image, None);
        // Nothing is left of the card.
        assert_eq!(document.meshes().count(), before.meshes().count());
        assert_eq!((&plane.name, plane.transform), (&old.name, old.transform));
        let mesh = document.mesh(plane.mesh).unwrap();
        assert_eq!(mesh.points(), before.mesh(old.mesh).unwrap().points());
        let material = plane.palette.materials().next().unwrap();
        let look = document.material(material).unwrap().look;
        assert_eq!((look.color, look.transparency), (WHITE, 0.25));
        let texture = look.texture.unwrap();
        assert_eq!(texture.size, [4.0, 2.0]);
        for (&place, expected) in mesh.uvs().iter().zip(expected) {
            let place = DVec2::from(texture.place_in_picture(place).map(f64::from));
            assert!(place.distance(DVec2::from(expected)) < 1e-6, "{place}");
        }
        assert_eq!(document.images().count(), 1);

        // From now on it can be edited, and it is no picture any more.
        let again = Command::ImagesToPlanes {
            objects: vec![card],
        };
        assert_eq!(fails(&mut session, again), ImageError::NoImage.into());
        let edit = Command::StartEditing {
            object: card,
            kind: ElementKind::Faces,
        };
        run(&mut session, edit);
        for _ in 0..2 {
            session.undo().unwrap();
        }
        assert_eq!(*session.document(), before);
    }
}
