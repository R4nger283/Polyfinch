use super::*;
use crate::command::Command;
use crate::examples;
use crate::file::FileError;
use crate::frames::{Around, Axes};
use crate::journal::Patch;
use crate::picking::Ray;
use crate::session::Session;
use crate::shapes::Shape;

/// Only the beginning of a PNG, which is all that the core looks at.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut chunk = b"IHDR".to_vec();
    chunk.extend(width.to_be_bytes());
    chunk.extend(height.to_be_bytes());
    chunk.extend([8, 2, 0, 0, 0]);
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0d".to_vec();
    bytes.extend(&chunk);
    bytes.extend(crc32fast::hash(&chunk).to_be_bytes());
    bytes
}

/// `orientation` in the byte order that `is_little` says.
fn jpeg(width: u16, height: u16, orientation: Option<(u16, bool)>) -> Vec<u8> {
    let mut bytes = b"\xff\xd8\xff\xe0\0\x04JF".to_vec();
    if let Some((value, is_little)) = orientation {
        let short = |value: u16| match is_little {
            true => value.to_le_bytes(),
            false => value.to_be_bytes(),
        };
        let long = |value: u32| match is_little {
            true => value.to_le_bytes(),
            false => value.to_be_bytes(),
        };
        let mut tiff = if is_little {
            b"II*\0".to_vec()
        } else {
            b"MM\0*".to_vec()
        };
        tiff.extend(long(8));
        tiff.extend(short(2));
        for (tag, value) in [(0x010f, 0), (0x0112, value)] {
            tiff.extend(short(tag));
            tiff.extend(short(3));
            tiff.extend(long(1));
            tiff.extend(short(value));
            tiff.extend([0, 0]);
        }
        bytes.extend(b"\xff\xe1");
        bytes.extend((tiff.len() as u16 + 8).to_be_bytes());
        bytes.extend(b"Exif\0\0");
        bytes.extend(tiff);
    }
    // One more 0xff than necessary, which is allowed.
    bytes.extend(b"\xff\xff\xc2\0\x0b\x08");
    bytes.extend(height.to_be_bytes());
    bytes.extend(width.to_be_bytes());
    bytes.extend([1, 1, 0x11, 0]);
    bytes
}

fn new_image() -> NewImage {
    NewImage {
        text: "Araba".into(),
        pixels: None,
        position: [0.0, 1.0, 2.0],
        width: 4.0,
        facing: Facing::Front,
        look: ImageLook::default(),
    }
}

fn add(session: &mut Session, bytes: &[u8]) -> ObjectId {
    session.execute(new_image().into_command(bytes)).unwrap();
    *session.document().selection().first().unwrap()
}

fn cube(session: &mut Session, position: [f32; 3]) -> ObjectId {
    let shape = Shape::Cube { size: 1.0 };
    let command = Command::add(shape, position);
    session.execute(command).unwrap();
    *session.document().selection().first().unwrap()
}

fn look(session: &mut Session, object: ObjectId, change: ImageLook) {
    let command = Command::SetImageLook {
        objects: vec![object],
        opacity: Some(change.opacity),
        depth: Some(change.depth),
        mirrored: Some(change.mirrored),
        locked: Some(change.locked),
    };
    session.execute(command).unwrap();
}

fn info(document: &Document, id: ObjectId) -> crate::ObjectInfo {
    let infos = document.object_infos().unwrap();
    infos.into_iter().find(|info| info.id == id).unwrap()
}

#[test]
fn the_size_comes_from_the_header() {
    let read = |bytes: &[u8]| Image::new(bytes.into()).map(|image| (image.format, image.pixels));
    let (png_file, wide) = (Ok((ImageFormat::Png, [640, 480])), [640, 480]);
    assert_eq!(read(&png(640, 480)), png_file);
    assert_eq!(read(examples::PIXEL).map(|(_, pixels)| pixels), Ok([1, 1]));
    let upright = Ok((ImageFormat::Jpeg, wide));
    let turned = Ok((ImageFormat::Jpeg, [480, 640]));
    assert_eq!(read(&jpeg(640, 480, None)), upright);
    for is_little in [false, true] {
        for way in 0..10 {
            let expected = if (5..=8).contains(&way) {
                turned
            } else {
                upright
            };
            assert_eq!(read(&jpeg(640, 480, Some((way, is_little)))), expected);
        }
    }
}

#[test]
fn damaged_and_too_large_pictures_are_refused_without_a_panic() {
    let read = |bytes: &[u8]| Image::new(bytes.into()).map(drop);
    for good in [png(3, 2), jpeg(3, 2, Some((6, true)))] {
        assert_eq!(read(&good), Ok(()));
        for length in 0..good.len() - 4 {
            assert_eq!(read(&good[..length]), Err(ImageError::NotAnImage));
        }
        for at in 0..good.len() {
            for value in [0, 1, 0x7f, 0xff] {
                let mut bytes = good.clone();
                bytes[at] = value;
                let _ = read(&bytes);
            }
        }
    }
    for bytes in [&b"GIF89a"[..], b"", b"\xff\xd8\xff\xd9", &png(0, 5)] {
        assert_eq!(read(bytes), Err(ImageError::NotAnImage));
    }
    for (width, height) in [(16_385, 1), (1, 16_385), (16_384, 8193)] {
        assert_eq!(read(&png(width, height)), Err(ImageError::TooLarge));
    }
    assert_eq!(read(&png(16_384, 8192)), Ok(()));
    let mut long = png(5, 5);
    long.resize(MAX_IMAGE_BYTES + 1, 0);
    assert_eq!(read(&long), Err(ImageError::TooLarge));
    long.pop();
    assert_eq!(read(&long), Ok(()));
}

#[test]
fn a_file_that_ends_too_early_is_noticed() {
    let photo = [
        &jpeg(3, 2, Some((6, true)))[..],
        b"\xff\xda\0\x02pixels\xff\0",
    ]
    .concat();
    let whole = [&photo[..], b"\xff\xd9"].concat();
    for file in [examples::PIXEL, crate::texture::WHITE_PICTURE, &whole] {
        assert_eq!(Image::check_whole(file), Ok(()));
        let more = [file, b"what a camera adds"].concat();
        assert_eq!(Image::check_whole(&more), Ok(()));
        for length in 0..file.len() {
            assert!(Image::check_whole(&file[..length]).is_err(), "{length}");
        }
    }
    assert_eq!(Image::check_whole(&photo), Err(ImageError::Damaged));

    // The small picture that a camera keeps among its notes has an end of its own.
    let small = b"\xff\xe1\0\x06\xff\xd8\xff\xd9";
    let noted = [&photo[..2], small, &photo[2..]].concat();
    assert_eq!(Image::check_whole(&noted), Err(ImageError::Damaged));

    // Behind the header: the length, the kind and then the pixels.
    let mut pixels = crate::texture::WHITE_PICTURE.to_vec();
    pixels[42] ^= 1;
    assert_eq!(Image::check_whole(&pixels), Err(ImageError::Damaged));
}

#[test]
fn a_picture_becomes_a_card_of_the_right_size() {
    let mut session = Session::default();
    let id = add(&mut session, &png(200, 100));
    let card = info(session.document(), id);
    assert_eq!(card.size, [4.0, 0.0, 2.0]);
    assert_eq!(
        (card.bounds_min, card.bounds_max),
        ([-2.0, 1.0, 1.0], [2.0, 1.0, 3.0])
    );
    assert_eq!(
        (card.name.key.as_str(), card.selected),
        ("object.image", true)
    );
    assert_eq!(
        (card.point_count, card.face_count, card.triangle_count),
        (0, 0, 0)
    );
    let image = card.image.unwrap();
    assert_eq!(image.look, ImageLook::default());
    let [stored] = &session.document().image_infos()[..] else {
        panic!("one picture");
    };
    assert_eq!((stored.id, stored.pixels), (image.image, [200, 100]));
    assert_eq!(
        session.document().image(stored.id).unwrap().bytes(),
        png(200, 100)
    );
}

#[test]
fn a_card_faces_where_it_should() {
    // Where its right side, its upper edge and its front point to, as in `camera.test.ts`.
    for (facing, right, up, front) in [
        (Facing::Front, [1, 0, 0], [0, 0, 1], [0, -1, 0]),
        (Facing::Back, [-1, 0, 0], [0, 0, 1], [0, 1, 0]),
        (Facing::Right, [0, 1, 0], [0, 0, 1], [1, 0, 0]),
        (Facing::Left, [0, -1, 0], [0, 0, 1], [-1, 0, 0]),
        (Facing::Top, [1, 0, 0], [0, 1, 0], [0, 0, 1]),
        (Facing::Bottom, [1, 0, 0], [0, -1, 0], [0, 0, -1]),
    ] {
        let rotation = facing.rotation();
        let transform = Transform {
            rotation,
            ..Transform::default()
        };
        let turned = |point| transform.apply(point).map(|value| value.round() as i32);
        assert_eq!(turned([1.0, 0.0, 0.0]), right, "{facing:?}");
        assert_eq!(turned([0.0, 0.0, 1.0]), up, "{facing:?}");
        assert_eq!(turned([0.0, -1.0, 0.0]), front, "{facing:?}");
    }
}

/// Two cards of one picture, a third of another one, and a cube.
fn scene() -> (Session, [ObjectId; 4]) {
    let mut session = Session::default();
    let solid = cube(&mut session, [0.0; 3]);
    let first = add(&mut session, &png(20, 10));
    let second = add(&mut session, &png(20, 10));
    let third = add(&mut session, &jpeg(7, 9, Some((6, false))));
    let change = ImageLook {
        opacity: 0.25,
        depth: ImageDepth::Behind,
        mirrored: true,
        locked: true,
    };
    look(&mut session, second, change);
    (session, [solid, first, second, third])
}

#[test]
fn a_card_keeps_the_proportions_of_its_picture() {
    let mut session = Session::default();
    let solid = cube(&mut session, [0.0; 3]);
    let id = add(&mut session, &png(200, 100));
    let size = |session: &Session, id| {
        let size = info(session.document(), id).size;
        size.map(|side| (side * 1e4).round() / 1e4)
    };
    let set = |session: &mut Session, size| {
        session.execute(Command::SetSize { object: id, size })?;
        Ok::<_, CoreError>(())
    };
    // The side that is changed most counts for both.
    for (wanted, expected) in [
        ([6.0, 0.0, 2.0], [6.0, 0.0, 3.0]),
        ([6.0, 0.0, 1.0], [2.0, 0.0, 1.0]),
        ([2.0, 9.0, 1.0], [2.0, 0.0, 1.0]),
        ([4.0, 0.0, 2.0], [4.0, 0.0, 2.0]),
    ] {
        set(&mut session, wanted).unwrap();
        assert_eq!(size(&session, id), expected, "{wanted:?}");
    }
    for wrong in [f32::NAN, 0.0, -1.0, f32::INFINITY] {
        for wanted in [[wrong, 0.0, 2.0], [4.0, 0.0, wrong]] {
            assert!(set(&mut session, wanted).is_err(), "{wanted:?}");
        }
    }
    for (axes, factor, expected) in [
        (None, [3.0, 1.0, 1.0], [12.0, 0.0, 6.0]),
        (Some(Axes::World), [1.0, 1.0, 0.5], [6.0, 0.0, 3.0]),
        (None, [1.0, 7.0, 1.0], [6.0, 0.0, 3.0]),
    ] {
        let resize = Command::ResizeObjects {
            objects: vec![solid, id],
            factor,
            pivot: [0.0; 3],
            around: Around::Pivot,
            axes,
            axes_of: None,
        };
        session.execute(resize).unwrap();
        assert_eq!(size(&session, id), expected, "{factor:?}");
    }
    // Everything else stretches as before.
    assert_eq!(size(&session, solid), [3.0, 7.0, 0.5]);
    let transform = Transform {
        scale: [1.0, 1.0, 2.0],
        ..Transform::default()
    };
    let place = Command::SetTransform {
        object: id,
        transform,
    };
    session.execute(place).unwrap();
    let [width, _, height] = size(&session, id);
    assert_eq!(width, height * 2.0);
}

#[test]
fn a_card_that_was_squeezed_before_is_put_right_by_the_next_size() {
    let mut session = Session::default();
    let id = add(&mut session, &png(200, 100));
    let mut document = session.document().clone();
    document.object_mut(id).unwrap().transform.scale = [4.0, 4.0, 1.0];
    let squeezed = info(&document, id).size;
    // Moving it does not touch its size.
    let (object, position) = (id, [1.0; 3]);
    let command = Command::SetPosition { object, position };
    command.apply(&mut document).unwrap();
    assert_eq!(info(&document, id).size, squeezed);
    let size = [6.0, 0.0, squeezed[2]];
    Command::SetSize { object, size }
        .apply(&mut document)
        .unwrap();
    assert_eq!(info(&document, id).size, [6.0, 0.0, 3.0]);
}

#[test]
fn a_click_on_a_group_leaves_its_locked_cards_alone() {
    let (mut session, [solid, first, second, _]) = scene();
    let group = Command::CreateGroup {
        objects: vec![solid, first, second],
        text: String::new(),
    };
    session.execute(group).unwrap();
    // `second` is locked.
    let clicked = session.document().with_groups(&[solid]).unwrap();
    assert_eq!(clicked, [solid, first]);
}

#[test]
fn the_object_commands_work_on_cards_and_undo_goes_all_the_way_back() {
    let (mut session, [solid, first, second, third]) = scene();
    let start = session.document().clone();
    assert_eq!(start.image_infos().len(), 2);
    let objects = vec![first];
    for command in [
        Command::MoveObjects {
            objects: objects.clone(),
            offset: [1.0, 0.0, 0.0],
        },
        Command::SetSize {
            object: first,
            size: [2.0, 1.0, 3.0],
        },
        Command::RenameObject {
            object: first,
            text: "Yan".into(),
        },
        Command::SetVisible {
            objects: objects.clone(),
            visible: false,
        },
        Command::CreateGroup {
            objects: vec![solid, first],
            text: String::new(),
        },
        Command::AttachObjects {
            objects: vec![second],
            to: first,
        },
    ] {
        session.execute(command).unwrap();
    }
    for linked in [false, true] {
        let command = Command::DuplicateObjects {
            objects: vec![first, third],
            offset: [0.0, 9.0, 0.0],
            linked,
        };
        session.execute(command).unwrap();
        assert_eq!(session.document().image_infos().len(), 2, "stored once");
    }
    let clip = session.copy(&[third]).unwrap();
    let delete = Command::DeleteObjects {
        objects: session.document().object_ids().collect(),
    };
    session.execute(delete).unwrap();
    assert!(session.document().image_infos().is_empty());

    let mut other = Session::default();
    let text = serde_json::to_string(&clip).unwrap();
    let clip: crate::Clip = serde_json::from_str(&text).unwrap();
    for _ in 0..2 {
        let clip = clip.clone();
        let offset = [0.0; 3];
        other
            .execute(Command::PasteObjects { clip, offset })
            .unwrap();
    }
    let pasted = other.document();
    assert_eq!(pasted.object_ids().count(), 2);
    assert_eq!(pasted.image_infos().len(), 1);
    assert_eq!(pasted.image_infos()[0].pixels, [9, 7]);

    for _ in 0..9 {
        session.undo().unwrap().unwrap();
    }
    assert_eq!(session.document(), &start);
    while session.undo().unwrap().is_some() {}
    assert_eq!(session.document(), &Document::default());
    while session.redo().unwrap().is_some() {}
    assert!(session.document().image_infos().is_empty());
}

#[test]
fn a_change_says_which_pictures_to_load() {
    let mut session = Session::default();
    let change = session
        .execute(new_image().into_command(&png(2, 2)))
        .unwrap();
    let id = session.document().image_infos()[0].id;
    assert_eq!(change.changed_images, [id]);
    let undone = session.undo().unwrap().unwrap();
    assert_eq!(undone.changed_images, [id]);
    // Another picture gets the same id.
    let change = session
        .execute(new_image().into_command(&png(3, 3)))
        .unwrap();
    assert_eq!(change.changed_images, [id]);
    let again = session
        .execute(new_image().into_command(&png(3, 3)))
        .unwrap();
    assert!(again.changed_images.is_empty());
    let json = serde_json::to_string(&again).unwrap();
    assert!(!json.contains("changedImages"), "{json}");
}

#[test]
fn files_keep_pictures_once_each() {
    let (session, _) = scene();
    let document = session.document();
    let file = document.to_file(None).unwrap();
    let back = Document::from_file(&file).unwrap();
    assert_eq!(&back, document);
    assert_eq!(back.to_file(None).unwrap(), file);
    let count = |part: &[u8]| file.windows(part.len()).filter(|it| it == &part).count();
    // Uncompressed, so the bytes can be found as they are.
    assert_eq!(count(&png(20, 10)), 1);
    assert_eq!(count(&jpeg(7, 9, Some((6, false)))), 1);
    // Named before the content and in the table at the end.
    assert_eq!(count(b".png") + count(b".jpg"), 4);
}

#[test]
fn files_without_pictures_say_nothing_about_them() {
    let document = Document::with_starting_cube().unwrap();
    let text = serde_json::to_string(&Patch::between(&Document::default(), &document)).unwrap();
    assert!(!text.contains("image"), "{text}");
}

#[test]
fn a_journal_replays_pictures() {
    let (mut session, [_, first, ..]) = scene();
    session
        .execute(Command::MoveObjects {
            objects: vec![first],
            offset: [1.0, 2.0, 3.0],
        })
        .unwrap();
    session.undo().unwrap();
    let journal = session.take_journal();
    let mut other = Session::default();
    let recovery = other.recover(None, &journal).unwrap();
    assert_eq!(recovery.lost, 0);
    assert_eq!(other.document(), session.document());

    // Taking back steps from before the last save is written down as a patch.
    let file = session.save(None).unwrap();
    while session.undo().unwrap().is_some() {}
    let journal = journal + &session.take_journal();
    assert!(journal.contains(r#""do":"patch""#));
    let recovery = other.recover(Some(&file), &journal).unwrap();
    assert_eq!(recovery.lost, 0);
    assert_eq!(other.document(), session.document());
    // And forward again, where the patch brings the pictures back.
    while session.redo().unwrap().is_some() {}
    let journal = journal + &session.take_journal();
    let recovery = other.recover(Some(&file), &journal).unwrap();
    assert_eq!((recovery.lost, other.document()), (0, session.document()));
}

#[test]
fn impossible_pictures_change_nothing() {
    let mut session = Session::default();
    let solid = cube(&mut session, [0.0; 3]);
    let before = session.document().clone();
    let wrong_size = ImageError::WrongSize {
        real: [4, 2],
        claimed: [2, 4],
    };
    type Change = fn(&mut NewImage);
    let cases: [(Change, CoreError); 7] = [
        (|new| new.pixels = Some([2, 4]), wrong_size.into()),
        (|new| new.width = 0.0, CoreError::ObjectOutOfRange),
        (|new| new.width = f32::NAN, CoreError::ObjectOutOfRange),
        (|new| new.position[1] = 1e9, CoreError::ObjectOutOfRange),
        (
            |new| new.look.opacity = f32::NAN,
            ImageError::OpacityOutOfRange.into(),
        ),
        (
            |new| new.look.opacity = 1.01,
            ImageError::OpacityOutOfRange.into(),
        ),
        (
            |new| new.text = "ş".repeat(101),
            CoreError::NameTooLong { max: 100 },
        ),
    ];
    for (change, expected) in cases {
        let mut new = new_image();
        change(&mut new);
        let result = session.execute(new.into_command(&png(4, 2)));
        assert_eq!(result.unwrap_err(), expected);
    }
    let result = session.execute(new_image().into_command(b"BM not a picture"));
    assert_eq!(result.unwrap_err(), ImageError::NotAnImage.into());
    let not_a_card = Command::SetImageLook {
        objects: vec![solid],
        opacity: None,
        depth: None,
        mirrored: Some(true),
        locked: None,
    };
    assert_eq!(
        session.execute(not_a_card).unwrap_err(),
        ImageError::NoImage.into()
    );
    assert_eq!(session.document(), &before);

    let command = r#"{"name":"image.add","params":{"data":"no base64!","text":"","position":[0,0,0],"width":1}}"#;
    assert!(serde_json::from_str::<Command>(command).is_err());
}

#[test]
fn cards_are_no_geometry() {
    let (mut session, [solid, first, second, _]) = scene();
    let refused = Err(CoreError::Image(ImageError::NoGeometry));
    for command in [
        Command::StartEditing {
            object: first,
            kind: crate::ElementKind::Faces,
        },
        Command::JoinObjects {
            objects: vec![solid, first],
            into: solid,
        },
        Command::SetOrigin {
            objects: vec![first, second],
            at: crate::OriginAt::Base,
        },
        Command::SetObjectsSmooth {
            objects: vec![first],
            smooth: true,
        },
        Command::ApplyTransform {
            objects: vec![first],
            position: true,
            rotation: true,
            scale: true,
        },
    ] {
        assert_eq!(session.execute(command).map(drop), refused);
    }
    // In a mixed selection the others change, and the card stays a card.
    let objects = vec![solid, first];
    let at = crate::OriginAt::Center;
    let smooth = Command::SetObjectsSmooth {
        objects: objects.clone(),
        smooth: true,
    };
    session.execute(smooth).unwrap();
    let origin = Command::SetOrigin {
        objects: objects.clone(),
        at,
    };
    session.execute(origin).unwrap();
    let fixed = Command::ApplyTransform {
        objects,
        position: true,
        rotation: true,
        scale: true,
    };
    session.execute(fixed).unwrap();
    session.document().to_file(None).unwrap();

    let document = session.document();
    let measures = document.export_measures(None).unwrap();
    assert_eq!((measures.object_count, measures.triangle_count), (1, 12));
    assert_eq!(
        document.export_measures(Some(&[first])),
        Err(CoreError::NothingToExport)
    );
    // Something new may stand where a picture is.
    let shape = Shape::Cube { size: 1.0 };
    let place = document.place_for(&shape, [1.5, 1.0]).unwrap();
    assert_eq!(place, [1.5, 1.0, 0.0]);
}

#[test]
fn clicks_find_solid_things_first() {
    let mut session = Session::default();
    let solid = cube(&mut session, [0.0, 2.0, 1.5]);
    let near = add(&mut session, &png(10, 10));
    let far = add(&mut session, &png(10, 10));
    let object = far;
    let position = [0.0, 5.0, 2.0];
    session
        .execute(Command::SetPosition { object, position })
        .unwrap();
    let hit = |session: &Session, x: f64| {
        let ray = Ray {
            origin: [x, -10.0, 2.0],
            direction: [0.0, 1.0, 0.0],
        };
        let hit = session.document().ray_query(ray).unwrap();
        hit.map(|hit| (hit.object, hit.distance.round()))
    };
    // The nearest card stands before the cube, but the cube is what counts.
    assert_eq!(hit(&session, 0.0), Some((solid, 12.0)));
    assert_eq!(hit(&session, 1.0), Some((near, 11.0)));
    assert_eq!(hit(&session, 9.0), None);
    let change = |depth, locked| ImageLook {
        depth,
        locked,
        ..ImageLook::default()
    };
    look(&mut session, far, change(ImageDepth::Front, false));
    assert_eq!(hit(&session, 1.0), Some((far, 15.0)));
    assert_eq!(hit(&session, 0.0), Some((solid, 12.0)));
    look(&mut session, far, change(ImageDepth::Front, true));
    look(&mut session, near, change(ImageDepth::Behind, false));
    assert_eq!(hit(&session, 1.0), Some((near, 11.0)));

    let around = |half: f64| {
        let corners = [[-half, -half], [half, -half], [half, half], [-half, half]];
        corners.map(|[x, z]| Ray {
            origin: [x, -10.0, 2.0 + z],
            direction: [0.0, 1.0, 0.0],
        })
    };
    let document = session.document();
    assert_eq!(document.box_query(around(1.0)), Ok(vec![solid]));
    assert_eq!(document.box_query(around(2.5)), Ok(vec![solid, near]));

    // The same with the outline and the brush: 10 pixels for a metre.
    let [a, b, c, d] = around(5.0);
    let view = crate::ScreenView {
        corners: [d, c, b, a],
        size: [100.0, 100.0],
        sight: crate::Sight {
            eye: None,
            direction: [0.0, 1.0, 0.0],
            through: false,
        },
    };
    let outline = |half: f64| {
        let (low, high) = (50.0 - half * 10.0, 50.0 + half * 10.0);
        let points = vec![[low, low], [high, low], [high, high], [low, high]];
        document.objects_in_area(view, &crate::ScreenArea::Outline { points })
    };
    assert_eq!(outline(1.0), Ok(vec![solid]));
    assert_eq!(outline(2.5), Ok(vec![solid, near]));
    let brush = |radius: f64| {
        let path = vec![[50.0, 50.0]];
        document.objects_in_area(view, &crate::ScreenArea::Brush { path, radius })
    };
    assert_eq!(brush(3.0), Ok(vec![solid]));
    // Even if all of it lies below: a brush asks for its way in pieces, and only chance would
    // decide whether one of them holds the whole picture.
    assert_eq!(brush(40.0), Ok(vec![solid]));
}

#[test]
fn files_with_impossible_cards_are_refused() {
    let (session, [solid, first, ..]) = scene();
    let document = session.document();
    let patch = Patch::between(&Document::default(), document);
    let good = serde_json::to_value(&patch).unwrap();
    let open = |value: serde_json::Value| {
        let patch: Patch = serde_json::from_value(value).unwrap();
        patch.applied_to(&Document::default()).map(drop)
    };
    assert_eq!(open(good.clone()), Ok(()));
    let position = |id: ObjectId| {
        let objects = good["objects"].as_array().unwrap();
        objects.iter().position(|it| it["id"] == id.0).unwrap()
    };
    let (solid_at, first_at) = (position(solid), position(first));
    let impossible = |id: ObjectId| Err(FileError::ImpossibleObject { id: id.0 });

    let mut value = good.clone();
    value["objects"][first_at]["image"]["look"]["opacity"] = 7.into();
    assert_eq!(open(value), impossible(first));

    let mut value = good.clone();
    value["objects"][first_at]["image"]["image"] = 1.into();
    assert_eq!(open(value), Err(FileError::WrongId { id: 1 }));

    // Geometry that is no card, and a solid object with that of a card.
    let mut value = good.clone();
    value["objects"][first_at]["data"] = value["objects"][solid_at]["data"].clone();
    assert_eq!(open(value), impossible(first));
    let mut value = good.clone();
    value["objects"][solid_at]["data"] = value["objects"][first_at]["data"].clone();
    assert_eq!(open(value), impossible(solid));

    let data = good["data"].as_array().unwrap();
    let image_at = data.iter().position(|it| it["kind"] == "image").unwrap();
    for (field, wrong) in [
        (
            "content",
            serde_json::json!({"format": "png", "pixels": [10, 20]}),
        ),
        (
            "content",
            serde_json::json!({"format": "jpeg", "pixels": [20, 10]}),
        ),
        ("content", serde_json::json!({"format": "png"})),
        ("buffer", "AAAA".into()),
    ] {
        let mut value = good.clone();
        value["data"][image_at][field] = wrong;
        assert!(matches!(open(value), Err(FileError::Unreadable { .. })));
    }
}
