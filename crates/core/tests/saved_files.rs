//! Files and journals of every format version so far must open for ever. The samples in
//! `fixtures/` were written when their version was new and are never written again. (Once, before
//! anything was published, the program's new name was put into them.)

// `clippy.toml` allows these in tests, but does not count the helper functions of this file.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;

use polyfinch_core::{
    Command, Document, FORMAT_VERSION, JOURNAL_VERSION, Look, ObjectId, Session, thumbnail,
};

/// One grey pixel.
const THUMBNAIL: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x00\x00\x00\x00:~\x9bU\x00\x00\x00\nIDATx\x9cch\x00\x00\x00\x82\x00\x81w\xcdr\xb6\x00\x00\x00\x00IEND\xaeB`\x82";

fn sample(name: &str) -> PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "tests", "fixtures", name]
        .iter()
        .collect()
}

fn read(name: &str) -> Vec<u8> {
    fs::read(sample(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn command(json: &str) -> Command {
    serde_json::from_str(json).unwrap()
}

/// Everything version 1 can store. Without sines, whose last digit depends on the computer.
fn session_1() -> Session {
    let mut session = Session::new(Document::with_starting_cube().unwrap());
    for json in [
        r#"{"name":"object.setTransform","params":{"object":2,"transform":{"position":[0.1,-2,1e-3],"rotation":[1,2,3,4],"scale":[1,0.5,2]}}}"#,
        r#"{"name":"object.rename","params":{"object":2,"text":"Masa ayağı"}}"#,
        r#"{"name":"object.duplicate","params":{"objects":[2],"offset":[1.5,0,0],"linked":true}}"#,
        r#"{"name":"object.duplicate","params":{"objects":[2],"offset":[3,0,0],"linked":false}}"#,
        r#"{"name":"object.add","params":{"shape":{"kind":"plane","size":2,"segments":3},"position":[0,5,0]}}"#,
        r#"{"name":"object.add","params":{"shape":{"kind":"icosphere","radius":0.3,"subdivisions":1},"position":[0,0,2]}}"#,
        r#"{"name":"object.attach","params":{"objects":[9],"to":3}}"#,
        r#"{"name":"group.create","params":{"objects":[2,3],"text":"Ayaklar"}}"#,
        r#"{"name":"group.create","params":{"objects":[2,3,5],"text":""}}"#,
        r#"{"name":"object.setVisible","params":{"objects":[7],"visible":false}}"#,
        r#"{"name":"selection.set","params":{"objects":[3,9]}}"#,
    ] {
        session.execute(command(json)).unwrap();
    }
    session
}

/// What came to version 1 with editing: wires, single points, smooth faces, and an object that is
/// being edited.
fn session_1_edited() -> Session {
    let mut session = Session::default();
    for json in [
        r#"{"name":"object.import","params":{"meshes":[{"points":[[0,0,0],[1,0,0],[1,1,0],[0,1,0],[2,0,0],[3,0,0.5],[9,9,9]],"faces":[[0,1,2],[0,2,3]],"edges":[[4,5],[1,4]],"smooth":[1]}],"objects":[{"name":"Tel","mesh":0,"transform":{"position":[0,0,0],"rotation":[0,0,0,1],"scale":[1,1,1]}}]}}"#,
        r#"{"name":"edit.start","params":{"object":2,"kind":"edges"}}"#,
        r#"{"name":"edit.select","params":{"elements":{"edges":[[1,4],[0,1]]}}}"#,
    ] {
        session.execute(command(json)).unwrap();
    }
    session
}

/// What came to version 1 with reference pictures: two cards of one picture, one of them with
/// another look, and a card that lies flat.
fn session_1_images() -> Session {
    let mut session = Session::default();
    let picture = |params: &str| {
        let data = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNoAAAAggCBd81ytgAAAABJRU5ErkJggg==";
        let start = r#"{"name":"image.add","params":{"data":""#;
        command(&format!(r#"{start}{data}",{params}}}}}"#))
    };
    for command in [
        picture(r#""text":"Araba","position":[0,1,0.5],"width":2.5"#),
        command(
            r#"{"name":"object.duplicate","params":{"objects":[3],"offset":[3,0,0],"linked":false}}"#,
        ),
        command(
            r#"{"name":"image.setLook","params":{"objects":[5],"opacity":0.5,"depth":"behind","mirrored":true,"locked":true}}"#,
        ),
        picture(
            r#""text":"","pixels":[1,1],"position":[0,0,0],"width":1,"facing":"top","look":{"depth":"front"}"#,
        ),
    ] {
        session.execute(command).unwrap();
    }
    session
}

/// What came to version 1 with sharp edges: a bent roof that is smooth, with a crease along its
/// ridge, and a wall around whose upper edge the roof goes on.
fn session_1_sharp() -> Session {
    let mut session = Session::default();
    for json in [
        r#"{"name":"object.import","params":{"meshes":[{"points":[[0,0,1],[1,0,1.25],[2,0,1],[0,1,1],[1,1,1.25],[2,1,1],[2,0,0],[2,1,0]],"faces":[[0,1,4,3],[1,2,5,4],[2,6,7,5]],"smooth":[0,1,2],"sharp":[[1,4]],"soft":[[2,5]]}],"objects":[{"name":"Çatı","mesh":0,"transform":{"position":[0,0,0],"rotation":[0,0,0,1],"scale":[1,1,1]}}]}}"#,
        r#"{"name":"edit.start","params":{"object":2,"kind":"edges"}}"#,
        r#"{"name":"edit.select","params":{"elements":{"edges":[[0,1],[1,2]]}}}"#,
        r#"{"name":"mesh.markSharp","params":{"sharp":true}}"#,
    ] {
        session.execute(command(json)).unwrap();
    }
    session
}

/// What came with version 2: effects. Two linked copies with the same ones, one of them switched
/// off, and an object that is being edited below its effect.
fn session_2() -> Session {
    let mut session = Session::new(Document::with_starting_cube().unwrap());
    for json in [
        r#"{"name":"object.duplicate","params":{"objects":[2],"offset":[0,3,0],"linked":true}}"#,
        r#"{"name":"modifier.add","params":{"objects":[2,3],"modifier":{"kind":"mirror","offset":1.5}}}"#,
        r#"{"name":"modifier.add","params":{"objects":[2,3],"modifier":{"kind":"mirror","axis":"z","keep":"negative","offset":0.25}}}"#,
        r#"{"name":"modifier.setEnabled","params":{"objects":[2,3],"index":1,"enabled":false}}"#,
        r#"{"name":"edit.start","params":{"object":3,"kind":"faces"}}"#,
        r#"{"name":"edit.select","params":{"elements":{"faces":[1]}}}"#,
        r#"{"name":"mesh.move","params":{"offset":[0,0,0.5]}}"#,
    ] {
        session.execute(command(json)).unwrap();
    }
    session
}

/// What came with version 3: materials. One with a name on two linked copies, one of which has a
/// face of its own that glows; and one that nothing has.
fn session_3() -> Session {
    let mut session = Session::new(Document::with_starting_cube().unwrap());
    for json in [
        r##"{"name":"material.add","params":{"text":"Gold","look":{"color":"#ffc356","metallic":1,"roughness":0.25}}}"##,
        r#"{"name":"object.duplicate","params":{"objects":[2],"offset":[0,3,0],"linked":true}}"#,
        r#"{"name":"object.setMaterial","params":{"objects":[2,4],"paint":{"material":3}}}"#,
        r#"{"name":"object.makeUnique","params":{"objects":[4]}}"#,
        r#"{"name":"edit.start","params":{"object":4,"kind":"faces"}}"#,
        r#"{"name":"edit.select","params":{"elements":{"faces":[1]}}}"#,
        r##"{"name":"mesh.setMaterial","params":{"paint":{"look":{"color":"#202020","glow":2.5,"glowColor":"#00ffee"}}}}"##,
        r##"{"name":"material.add","params":{"text":"Glass","look":{"color":"#eeffff","roughness":0,"transparency":0.75}}}"##,
    ] {
        session.execute(command(json)).unwrap();
    }
    session
}

/// What came with version 4: where the corners of a mesh lie in a picture. One mesh that came with
/// such places, of which a tool then made more.
fn session_4() -> Session {
    let mut session = Session::new(Document::with_starting_cube().unwrap());
    for json in [
        r#"{"name":"object.import","params":{"meshes":[{"points":[[0,0,0],[2,0,0],[2,1,0],[0,1,0],[0,0,1]],"faces":[[0,1,2,3],[0,4,1]],"uvs":[[0,0],[1,0],[1,0.5],[0,0.5],[0.25,-0.5],[0.25,1.75],[2.5,-0.5]]}],"objects":[{"name":"Sail","mesh":0,"transform":{"position":[0,3,0],"rotation":[0,0,0,1],"scale":[1,1,1]}}]}}"#,
        r#"{"name":"edit.start","params":{"object":4,"kind":"faces"}}"#,
        r#"{"name":"edit.select","params":{"elements":{"faces":[0]}}}"#,
        r#"{"name":"mesh.subdivide","params":{"cuts":1}}"#,
    ] {
        session.execute(command(json)).unwrap();
    }
    session
}

/// What came with version 5: paint. A sheet that came with some, one point of it only half covered,
/// and then a dab on a corner that had none. Also a material with a picture that the user has kept
/// for all projects, on a whole object and on one face.
fn session_5() -> Session {
    let mut session = Session::new(Document::with_starting_cube().unwrap());
    for json in [
        r##"{"name":"object.import","params":{"meshes":[{"points":[[0,0,0],[2,0,0],[2,0,1],[0,0,1]],"faces":[[0,1,2,3]],"paint":[[208,52,44,255],[0,0,0,0],[20,90,200,128],[0,0,0,0]]}],"objects":[{"name":"Sign","mesh":0,"transform":{"position":[0,3,0],"rotation":[0,0,0,1],"scale":[1,1,1]}}]}}"##,
        r##"{"name":"object.paint","params":{"object":4,"view":{"corners":[{"origin":[0,-9,1],"direction":[0,1,0]},{"origin":[2,-9,1],"direction":[0,1,0]},{"origin":[2,-9,0],"direction":[0,1,0]},{"origin":[0,-9,0],"direction":[0,1,0]}],"size":[200,100],"sight":{"eye":null,"direction":[0,1,0],"through":true}},"path":[[0,0]],"radius":20,"strength":1,"color":"#ffc356"}}"##,
        r##"{"name":"object.setTexture","params":{"objects":[2],"data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNoAAAAggCBd81ytgAAAABJRU5ErkJggg=="}}"##,
    ] {
        session.execute(command(json)).unwrap();
    }
    let (material, _) = session.document().materials().last().unwrap();
    let kept = session.saved_material(material, None).unwrap();
    let clip = session.material_in(&kept).unwrap();
    let saved = [
        Command::PaintObjectsSaved {
            objects: vec![ObjectId(4)],
            clip: clip.clone(),
            name: "Rust".into(),
        },
        command(r#"{"name":"edit.start","params":{"object":2,"kind":"faces"}}"#),
        Command::PaintFacesSaved {
            clip,
            name: "Moss".into(),
            faces: Some(vec![0]),
        },
        command(r#"{"name":"edit.stop","params":{}}"#),
    ];
    for command in saved {
        session.execute(command).unwrap();
    }
    session
}

/// Every kind of line that version 1 of the journal has.
fn go_on_1(session: &mut Session) {
    // Takes back the outer group and the hidden plane that were there when the file was saved.
    for _ in 0..3 {
        session.undo().unwrap().unwrap();
    }
    session.redo().unwrap().unwrap();
    let add = |size: f32| {
        command(&format!(
            r#"{{"name":"object.add","params":{{"shape":{{"kind":"cube","size":{size}}},"position":[4,4,0]}}}}"#
        ))
    };
    session.execute(add(1.0)).unwrap();
    session.adjust_last(add(2.0)).unwrap();
    session.execute(add(0.5)).unwrap();
    session.undo().unwrap().unwrap();
    session.redo().unwrap().unwrap();
    session.undo().unwrap().unwrap();
}

/// What came with version 6: seams, and moving the flat pieces. A cube cut open at three edges, one
/// face of it larger in the picture, and all pieces put beside each other; the seams stay. A second
/// cube is in a square that nobody has touched, which its places do not show.
fn session_6() -> Session {
    let mut session = Session::new(Document::with_starting_cube().unwrap());
    for json in [
        r#"{"name":"edit.start","params":{"object":2,"kind":"edges"}}"#,
        r#"{"name":"edit.select","params":{"elements":{"edges":[[0,1],[1,2],[2,3]]}}}"#,
        r#"{"name":"mesh.setSeam","params":{"isSeam":true}}"#,
        r#"{"name":"edit.selectKind","params":{"kind":"faces"}}"#,
        r#"{"name":"edit.select","params":{"elements":{"faces":[0]}}}"#,
        r#"{"name":"mesh.transformPlaces","params":{"offset":[0.25,0],"factor":[2,2]}}"#,
        r#"{"name":"edit.stop","params":{}}"#,
        r#"{"name":"object.packPlaces","params":{"objects":[2]}}"#,
        r#"{"name":"object.add","params":{"shape":{"kind":"cube","size":1},"position":[4,0,0]}}"#,
    ] {
        session.execute(command(json)).unwrap();
    }
    let second = session.document().object_ids().max().unwrap().0;
    let unwrap = format!(
        r#"{{"name":"object.unwrap","params":{{"objects":[{second}],"layout":"square"}}}}"#
    );
    session.execute(command(&unwrap)).unwrap();
    session
}

#[test]
fn a_file_of_version_1_opens() {
    let file = read("v1.polyfinch");
    let mut session = Session::default();
    session.open(&file).unwrap();
    assert_eq!(session.document(), session_1().document());
    assert_eq!(thumbnail(&file).unwrap().as_deref(), Some(THUMBNAIL));
}

#[test]
fn a_file_of_version_1_opens_in_the_middle_of_editing() {
    let mut session = Session::default();
    session.open(&read("v1-edited.polyfinch")).unwrap();
    assert_eq!(session.document(), session_1_edited().document());
    assert!(session.document().edit().is_some());
    let extrude = r#"{"name":"mesh.extrude","params":{"distance":0.5}}"#;
    session.execute(command(extrude)).unwrap();
}

#[test]
fn a_file_of_version_1_opens_with_its_pictures() {
    let mut session = Session::default();
    session.open(&read("v1-images.polyfinch")).unwrap();
    assert_eq!(session.document(), session_1_images().document());
    let [picture] = &session.document().image_infos()[..] else {
        panic!("one picture, shown three times");
    };
    let picture = session.document().image(picture.id).unwrap();
    assert_eq!(picture.bytes(), THUMBNAIL);
}

#[test]
fn a_file_of_version_1_opens_with_its_sharp_edges() {
    let mut session = Session::default();
    session.open(&read("v1-sharp.polyfinch")).unwrap();
    assert_eq!(session.document(), session_1_sharp().document());
    let object = session.document().object_ids().next().unwrap();
    let mesh = session.document().mesh_of(object).unwrap();
    let sharp = mesh.edge_looks().filter(|(_, look)| *look == Look::Sharp);
    assert_eq!((sharp.count(), mesh.edge_looks().count()), (3, 4));
    // The journal carries them on.
    let undo = session.execute(command(
        r#"{"name":"mesh.markSharp","params":{"sharp":false}}"#,
    ));
    undo.unwrap();
    let journal = session.take_journal();
    let mut recovered = Session::default();
    let file = read("v1-sharp.polyfinch");
    assert_eq!(recovered.recover(Some(&file), &journal).unwrap().lost, 0);
    assert_eq!(recovered.document(), session.document());
}

#[test]
fn a_file_of_version_2_opens_with_its_effects() {
    let file = read("v2.polyfinch");
    let mut session = Session::default();
    session.open(&file).unwrap();
    assert_eq!(session.document(), session_2().document());
    let infos = session.document().object_infos().unwrap();
    let [a, b] = &infos[..] else {
        panic!("two objects");
    };
    assert_eq!((a.mesh_id, a.modifiers.len()), (b.mesh_id, 2));
    assert_eq!((a.size, a.face_count), ([4.0, 1.0, 1.5], 12));

    // The journal goes on from there.
    let on = r#"{"name":"modifier.setEnabled","params":{"objects":[2],"index":1,"enabled":true}}"#;
    session.execute(command(on)).unwrap();
    let journal = session.take_journal();
    let mut recovered = Session::default();
    assert_eq!(recovered.recover(Some(&file), &journal).unwrap().lost, 0);
    assert_eq!(recovered.document(), session.document());
}

#[test]
fn a_file_of_version_3_opens_with_its_materials() {
    let file = read("v3.polyfinch");
    let mut session = Session::default();
    session.open(&file).unwrap();
    let document = session.document();
    assert_eq!(document, session_3().document());
    let infos = document.material_infos();
    let names = infos.iter().map(|info| info.name.custom.as_deref());
    let names: Vec<_> = names.collect();
    assert_eq!(names, [Some("Gold"), None, Some("Glass")]);
    let users: Vec<_> = infos.iter().map(|info| info.objects).collect();
    assert_eq!(users, [2, 1, 0]);

    // The journal goes on from there.
    let on = r#"{"name":"mesh.setMaterial","params":{"paint":"plain"}}"#;
    session.execute(command(on)).unwrap();
    let journal = session.take_journal();
    let mut recovered = Session::default();
    assert_eq!(recovered.recover(Some(&file), &journal).unwrap().lost, 0);
    assert_eq!(recovered.document(), session.document());
}

#[test]
fn a_file_of_version_4_opens_with_its_places_in_a_picture() {
    let file = read("v4.polyfinch");
    let mut session = Session::default();
    session.open(&file).unwrap();
    assert_eq!(session.document(), session_4().document());
    let document = session.document();
    let mut meshes = document.object_ids().map(|id| {
        let object = document.object(id).unwrap();
        document.mesh(object.mesh).unwrap()
    });
    let mesh = meshes.find(|mesh| !mesh.uvs().is_empty()).unwrap();
    assert_eq!(mesh.uvs().len(), mesh.corner_count());
    assert!(mesh.uvs().contains(&[0.5, 0.25]));
}

#[test]
fn a_file_of_version_5_opens_with_its_paint() {
    let file = read("v5.polyfinch");
    let mut session = Session::default();
    session.open(&file).unwrap();
    assert_eq!(session.document(), session_5().document());
    let document = session.document();
    let mut meshes = document.object_ids().map(|id| {
        let object = document.object(id).unwrap();
        document.mesh(object.mesh).unwrap()
    });
    let mesh = meshes.find(|mesh| !mesh.coats().is_empty()).unwrap();
    let expected = [
        [208, 52, 44, 255],
        [0; 4],
        [20, 90, 200, 128],
        [255, 195, 86, 255],
    ];
    assert_eq!(mesh.coats(), expected);
}

#[test]
fn a_file_of_version_6_opens_with_its_seams() {
    let file = read("v6.polyfinch");
    let mut session = Session::default();
    session.open(&file).unwrap();
    assert_eq!(session.document(), session_6().document());
    let cube = session.document().mesh_of(ObjectId(2)).unwrap();
    assert_eq!(cube.seams().count(), 3);
    assert_eq!(cube.uvs().len(), cube.corner_count());
}

/// Program version 0.1.0 wrote this one: joining two objects had tied 2 and 4 to each other. It
/// could not open the file again, and moving 8, which hangs on 4, never came to an end.
#[test]
fn a_file_whose_objects_hang_on_each_other_opens() {
    let mut session = Session::default();
    session.open(&read("v1-tied.polyfinch")).unwrap();
    let document = session.document();
    let leaders = document.object_ids().map(|id| {
        let object = document.object(id).unwrap();
        (id.0, object.follows.map(|leader| leader.0))
    });
    let expected = [(2, None), (4, Some(2)), (8, Some(4))];
    assert_eq!(leaders.collect::<Vec<_>>(), expected);
    let drop = r#"{"name":"object.dropToGround","params":{"objects":[8]}}"#;
    session.execute(command(drop)).unwrap();
    let file = session.save(None).unwrap();
    assert_eq!(&Document::from_file(&file).unwrap(), session.document());
}

/// The same parts, packed by Python's `zipfile` in another order and with more details.
#[test]
fn a_file_that_another_program_packed_again_opens() {
    let document = Document::from_file(&read("v1-repacked.polyfinch")).unwrap();
    assert_eq!(&document, session_1().document());
}

#[test]
fn a_journal_of_version_2_is_replayed() {
    let journal = String::from_utf8(read("v2.journal.jsonl")).unwrap();
    for file in [None, Some(read("v2.polyfinch"))] {
        let mut session = Session::default();
        let recovery = session.recover(file.as_deref(), &journal).unwrap();
        assert_eq!(recovery.lost, 0);
        assert_eq!(session.document(), session_2().document());
    }
}

#[test]
fn a_journal_of_version_3_is_replayed() {
    let journal = String::from_utf8(read("v3.journal.jsonl")).unwrap();
    for file in [None, Some(read("v3.polyfinch"))] {
        let mut session = Session::default();
        let recovery = session.recover(file.as_deref(), &journal).unwrap();
        assert_eq!(recovery.lost, 0);
        assert_eq!(session.document(), session_3().document());
    }
}

#[test]
fn a_journal_of_version_4_is_replayed() {
    let journal = String::from_utf8(read("v4.journal.jsonl")).unwrap();
    for file in [None, Some(read("v4.polyfinch"))] {
        let mut session = Session::default();
        let recovery = session.recover(file.as_deref(), &journal).unwrap();
        assert_eq!(recovery.lost, 0);
        assert_eq!(session.document(), session_4().document());
    }
}

#[test]
fn a_journal_of_version_5_is_replayed() {
    let journal = String::from_utf8(read("v5.journal.jsonl")).unwrap();
    for file in [None, Some(read("v5.polyfinch"))] {
        let mut session = Session::default();
        let recovery = session.recover(file.as_deref(), &journal).unwrap();
        assert_eq!(recovery.lost, 0);
        assert_eq!(session.document(), session_5().document());
    }
}

#[test]
fn a_journal_of_version_6_is_replayed() {
    let journal = String::from_utf8(read("v6.journal.jsonl")).unwrap();
    for file in [None, Some(read("v6.polyfinch"))] {
        let mut session = Session::default();
        let recovery = session.recover(file.as_deref(), &journal).unwrap();
        assert_eq!(recovery.lost, 0);
        assert_eq!(session.document(), session_6().document());
    }
}

#[test]
fn a_journal_of_version_1_is_replayed() {
    let journal = String::from_utf8(read("v1.journal.jsonl")).unwrap();
    for kind in ["new", "saved", "execute", "adjust", "undo", "redo", "patch"] {
        assert!(journal.contains(&format!(r#""do":"{kind}""#)), "{kind}");
    }
    let mut expected = session_1();
    go_on_1(&mut expected);
    for file in [None, Some(read("v1.polyfinch"))] {
        let mut session = Session::default();
        let recovery = session.recover(file.as_deref(), &journal).unwrap();
        assert_eq!(recovery.lost, 0);
        assert_eq!(session.document(), expected.document());
    }
}

/// For the next version: adjust the functions above, then run
/// `cargo test -p polyfinch-core --test saved_files -- --ignored`. Never replaces a sample.
#[test]
#[ignore = "only for a new format version"]
fn write_the_samples_of_a_new_version() {
    use std::io::Write;
    let write = |name: String, bytes: &[u8]| {
        let path = sample(&name);
        match fs::File::create_new(&path) {
            Ok(mut file) => file.write_all(bytes).unwrap(),
            Err(error) => println!("{name} stays as it is: {error}"),
        }
    };
    let mut session = session_6();
    let file = session.save(Some(THUMBNAIL)).unwrap();
    write(format!("v{FORMAT_VERSION}.polyfinch"), &file);
    let journal = session.take_journal();
    write(
        format!("v{JOURNAL_VERSION}.journal.jsonl"),
        journal.as_bytes(),
    );
}
