//! Everything through the tools, as another program would use them.

#![expect(clippy::unwrap_used, clippy::panic, reason = "tests")]

use std::fs;

use polyfinch_cli::tools::Tool;
use polyfinch_cli::{Language, Problem, Workshop};
use polyfinch_core::{Facing, ImageLook, NewImage, Session};
use polyfinch_files::testing::TempDir;
use serde_json::{Value, json};

struct Bench {
    workshop: Workshop,
    tools: Vec<Tool>,
    dir: TempDir,
}

impl Bench {
    fn new(name: &str) -> Self {
        let dir = TempDir::created(&format!("bench-{name}"));
        let workshop = Workshop::new(&dir.0, Language::English);
        Self {
            workshop: workshop.map_err(|it| it.problem).unwrap(),
            tools: Tool::all(),
            dir,
        }
    }

    fn call(&mut self, tool: &str, input: Value) -> Result<Value, Problem> {
        let tool = self.tools.iter().find(|it| it.name == tool).unwrap();
        tool.call(&mut self.workshop, input).map(|it| it.value)
    }

    fn done(&mut self, tool: &str, input: Value) -> Value {
        let answer = self.call(tool, input);
        answer.unwrap_or_else(|problem| panic!("{tool}: {problem:?}"))
    }

    fn refused(&mut self, tool: &str, input: Value) -> Problem {
        let before = self.workshop.document().clone();
        let Err(problem) = self.call(tool, input) else {
            panic!("{tool} was not refused");
        };
        assert!(before == *self.workshop.document(), "{tool} left traces");
        problem
    }

    fn run(&mut self, steps: Value) -> Value {
        self.done("run", json!({ "steps": steps }))
    }

    fn names(&mut self) -> Vec<String> {
        let scene = self.done("scene", json!({}));
        let objects = scene["objects"].as_array().unwrap().iter();
        let names = objects.map(|object| object["name"].as_str().unwrap().to_owned());
        names.collect()
    }
}

fn cube(name: &str, position: [f32; 3]) -> Value {
    json!({ "name": "object.add", "as": name,
        "params": { "shape": { "kind": "cube", "size": 1 }, "position": position } })
}

#[test]
fn one_bad_step_undoes_the_whole_run() {
    let mut bench = Bench::new("all-or-nothing");
    let steps = json!([
        cube("A", [0.0; 3]),
        { "name": "object.move", "params": { "objects": ["A"], "offset": [1, 0, 0] } },
        { "name": "object.setSize", "params": { "object": "A", "size": [1, 1, 0] } },
    ]);
    let problem = bench.refused("run", json!({ "steps": steps }));
    let place = problem.place.unwrap();
    assert_eq!((place.step, place.command.as_str()), (3, "object.setSize"));
    // Whoever made the mistake sees how it is done.
    assert_eq!(place.example["name"], "object.setSize");
    assert!(bench.names().is_empty());
    assert_eq!(bench.refused("undo", json!({})).code, "undo.nothing");
}

#[test]
fn a_dry_run_tells_the_same_and_changes_nothing() {
    let mut bench = Bench::new("dry-run");
    let steps = json!([cube("A", [0.0; 3])]);
    let mut tried = bench.done("run", json!({ "steps": steps, "dryRun": true }));
    assert!(tried.as_object_mut().unwrap().remove("dryRun").is_some());
    assert!(bench.names().is_empty());
    assert_eq!(bench.run(steps), tried);
}

#[test]
fn undo_takes_back_whole_runs() {
    let mut bench = Bench::new("undo");
    bench.run(json!([cube("A", [0.0; 3]), cube("B", [2.0, 0.0, 0.0])]));
    bench.run(json!([cube("C", [4.0, 0.0, 0.0])]));
    assert_eq!(bench.done("undo", json!({}))["removed"], json!(["C"]));
    assert_eq!(bench.names(), ["A", "B"]);
    assert_eq!(bench.done("undo", json!({}))["removed"], json!(["A", "B"]));
    assert_eq!(bench.refused("undo", json!({})).code, "undo.nothing");
    bench.done("redo", json!({ "runs": 2 }));
    assert_eq!(bench.names(), ["A", "B", "C"]);
    bench.done("undo", json!({ "runs": 9 }));
    assert!(bench.names().is_empty());
    bench.done("redo", json!({}));
    // Something new ends what could be redone.
    bench.run(json!([cube("D", [6.0, 0.0, 0.0])]));
    assert_eq!(bench.refused("redo", json!({})).code, "redo.nothing");
    assert_eq!(bench.names(), ["A", "B", "D"]);
}

#[test]
fn results_get_names_that_later_steps_can_use() {
    let mut bench = Bench::new("names");
    let copy = |from: &str, to: &str, x: f32| {
        json!({ "name": "object.duplicate", "as": to,
            "params": { "objects": [from], "offset": [x, 0, 0], "linked": true } })
    };
    let answer = bench.run(json!([
        cube("Seat", [0.0; 3]),
        cube("Back", [0.0, 0.0, 1.0]),
        { "name": "group.create", "as": "Chair",
            "params": { "objects": ["Seat", "Back"], "text": "" } },
        copy("Chair", "Second chair", 3.0),
        { "name": "object.rotate", "params": { "objects": ["Second chair"],
            "axis": [0, 0, 1], "angle": std::f32::consts::PI, "pivot": [3, 0, 0] } },
    ]));
    let groups = json!([
        { "name": "Chair", "members": ["Seat", "Back"] },
        { "name": "Second chair", "members": ["Seat 2", "Back 2"] },
    ]);
    assert_eq!(answer["groups"], groups);
    assert_eq!(answer["added"][2]["degrees"], json!([0.0, 0.0, 180.0]));

    let taken = bench.refused("run", json!({ "steps": [cube("Chair", [9.0; 3])] }));
    assert_eq!(taken.code, "name.taken");
    let step =
        json!({ "name": "object.dropToGround", "as": "X", "params": { "objects": ["Seat"] } });
    let nothing = bench.refused("run", json!({ "steps": [step] }));
    assert_eq!(nothing.code, "name.nothingNew");
}

#[test]
fn answers_have_real_measures_and_find_what_floats() {
    let mut bench = Bench::new("measures");
    let answer = bench.run(json!([
        cube("Top", [0.0, 0.0, 0.7]),
        { "name": "object.setSize", "params": { "object": "Top", "size": [1.2, 0.6, 0.05] } },
    ]));
    let top = &answer["added"][0];
    assert_eq!(top["size"], json!([1.2, 0.6, 0.05]));
    assert_eq!(
        (&top["min"], &top["max"]),
        (&json!([-0.6, -0.3, 0.7]), &json!([0.6, 0.3, 0.75]))
    );
    assert_eq!(answer["scene"]["floating"], json!(["Top"]));
    let answer = bench.run(json!([
        cube("Leg", [0.0; 3]),
        { "name": "object.setSize", "params": { "object": "Leg", "size": [0.1, 0.1, 0.7] } },
    ]));
    assert!(answer["scene"].get("floating").is_none(), "{answer}");
    let answer = bench.run(json!([
        { "name": "object.setPosition", "params": { "object": "Leg", "position": [0, 0, -0.2] } },
    ]));
    assert_eq!(answer["changed"][0]["name"], "Leg");
    assert_eq!(answer["scene"]["belowGround"], json!(["Leg"]));
    assert_eq!(answer["scene"]["floating"], json!(["Top"]));

    let only = bench.done("scene", json!({ "objects": ["Leg"] }));
    assert_eq!(only["objects"].as_array().unwrap().len(), 1);
}

#[test]
fn effects_are_told_and_measured() {
    let mut bench = Bench::new("effects");
    let mirror = json!({ "kind": "mirror", "axis": "x", "offset": 1.0 });
    let answer = bench.run(json!([
        cube("Ear", [0.0; 3]),
        { "name": "modifier.add", "params": { "objects": ["Ear"], "modifier": mirror } },
    ]));
    let ear = &answer["added"][0];
    assert_eq!(ear["size"], json!([3.0, 1.0, 1.0]));
    assert_eq!(ear["effects"][0]["modifier"]["offset"], json!(1.0));
    assert_eq!(ear["effects"][0]["enabled"], json!(true));
    let answer = bench.run(json!([
        { "name": "modifier.setEnabled", "params": { "objects": ["Ear"], "index": 0, "enabled": false } },
    ]));
    assert_eq!(answer["changed"][0]["size"], json!([1.0, 1.0, 1.0]));

    let there_is_none = json!({ "objects": ["Ear"], "index": 1 });
    let steps = json!({ "steps": [{ "name": "modifier.remove", "params": there_is_none }] });
    let problem = bench.refused("run", steps);
    assert!(
        format!("{problem:?}").contains("modifier.notFound"),
        "{problem:?}"
    );
}

#[test]
fn holes_and_partners_go_by_name_and_are_told() {
    let mut bench = Bench::new("holes");
    let with = json!({ "kind": "combine", "with": "Knob", "how": "join" });
    bench.run(json!([
        cube("Box", [0.0; 3]),
        cube("Slot", [0.5, 0.0, 0.0]),
        cube("Knob", [-0.5, 0.0, 0.5]),
        { "name": "object.setHole", "params": { "objects": ["Slot"], "hole": true } },
        { "name": "modifier.add", "params": { "objects": ["Box"], "modifier": with } },
    ]));
    let scene = bench.done("scene", json!({}));
    let of = |scene: &Value, name: &str| {
        let objects = scene["objects"].as_array().unwrap().iter();
        let mut found = objects.filter(|object| object["name"] == name);
        found.next().unwrap().clone()
    };
    assert_eq!(of(&scene, "Box")["effects"][0]["partner"], "Knob");
    assert_eq!(of(&scene, "Box")["role"], Value::Null);
    assert_eq!(of(&scene, "Box")["max"], json!([0.5, 0.5, 1.5]));
    assert_eq!(of(&scene, "Slot")["role"], "hole");
    assert_eq!(of(&scene, "Knob")["role"], "tool");

    bench.run(json!([
        { "name": "group.create", "params": { "objects": ["Box", "Slot"], "text": "Part" } },
        { "name": "modifier.add", "params": { "objects": ["Slot"], "modifier": { "kind": "combine" } } },
    ]));
    let scene = bench.done("scene", json!({}));
    // Half of the box is gone, and only what is left counts as the model.
    assert_eq!(of(&scene, "Box")["max"], json!([0.0, 0.5, 1.5]));
    assert_eq!(of(&scene, "Slot")["role"], "tool");
    assert_eq!(of(&scene, "Slot")["problems"], json!(["noPartner"]));
    assert_eq!(scene["scene"]["objects"], 1);
    assert_eq!(scene["scene"]["max"], json!([0.0, 0.5, 1.5]));
}

#[test]
fn colours_go_by_name_and_are_told() {
    let mut bench = Bench::new("colours");
    let red = json!({ "look": { "color": "#d0342c", "roughness": 0.3 } });
    let answer = bench.run(json!([
        cube("Seat", [0.0; 3]),
        cube("Back", [3.0, 0.0, 0.0]),
        // The first one that looks like this gets the name.
        { "name": "object.setMaterial", "as": "Red",
            "params": { "objects": ["Seat"], "paint": red } },
        { "name": "object.setMaterial",
            "params": { "objects": ["Back"], "paint": { "material": "Red" } } },
        { "name": "material.add", "as": "Lamp",
            "params": { "text": "", "look": { "color": "#ffffff", "glow": 4 } } },
        { "name": "edit.start", "params": { "object": "Back", "kind": "faces" } },
        { "name": "edit.select", "params": { "elements": { "faces": [1] } } },
        { "name": "mesh.setMaterial", "params": { "paint": { "material": "Lamp" } } },
    ]));
    let look = json!({ "color": "#d0342c", "roughness": 0.3 });
    assert_eq!(answer["materials"][0]["name"], "Red");
    assert_eq!(answer["materials"][0]["look"], look);
    assert_eq!(answer["materials"][0]["objects"], 2);
    let scene = bench.done("scene", json!({}));
    assert_eq!(scene["objects"][0]["materials"], json!(["Red"]));
    assert_eq!(scene["objects"][1]["materials"], json!(["Red", "Lamp"]));
    assert_eq!(scene["materials"][1]["look"]["glow"], 4.0);
    // The selected face is listed first.
    let parts = scene["editing"]["parts"].as_array().unwrap();
    let materials: Vec<_> = parts.iter().map(|part| &part["material"]).collect();
    assert_eq!(
        (materials[0], materials[1]),
        (&json!("Lamp"), &json!("Red"))
    );

    let blue = json!({ "name": "material.set",
        "params": { "material": "Red", "look": { "color": "#0000ff" } } });
    let answer = bench.run(json!([blue]));
    assert_eq!(answer["materials"][0]["look"]["color"], "#0000ff");
    assert!(
        answer["changed"].is_null(),
        "the objects themselves are the same"
    );

    let paint = |material: &str| {
        json!({ "steps": [{ "name": "object.setMaterial",
            "params": { "objects": ["Seat"], "paint": { "material": material } } }] })
    };
    let problem = bench.refused("run", paint("Rad"));
    assert_eq!(problem.code, "name.unknown");
    assert_eq!(problem.did_you_mean, ["Red"]);
    let again = json!({ "steps": [{ "name": "material.add", "as": "Red",
        "params": { "text": "", "look": {} } }] });
    assert_eq!(bench.refused("run", again).code, "name.taken");
    let wrong = json!({ "steps": [{ "name": "material.add",
        "params": { "text": "", "look": { "color": "red" } } }] });
    let problem = bench.refused("run", wrong);
    assert!(problem.problem.contains("#d0342c"), "{}", problem.problem);
}

#[test]
fn materials_lie_beside_an_obj() {
    let mut bench = Bench::new("beside");
    let red = json!({ "look": { "color": "#d0342c", "roughness": 0.3 } });
    bench.run(json!([
        cube("Seat", [0.0; 3]),
        { "name": "object.setMaterial", "as": "Red",
            "params": { "objects": ["Seat"], "paint": red } },
    ]));
    let answer = bench.done("export", json!({ "file": "seat.obj" }));
    assert_eq!(answer["materialsIn"], "seat.mtl");
    // One that has its own list needs no second file.
    let answer = bench.done("export", json!({ "file": "seat.glb" }));
    assert!(answer["materialsIn"].is_null());
    bench.done("new", json!({ "discardChanges": true }));
    for file in ["seat.obj", "seat.glb"] {
        let answer = bench.done("import", json!({ "file": file }));
        assert!(answer["leftOut"].is_null(), "{answer}");
    }
    let scene = bench.done("scene", json!({}));
    assert_eq!(scene["materials"].as_array().unwrap().len(), 1);
    assert_eq!(scene["materials"][0]["name"], "Red");
    assert_eq!(scene["materials"][0]["objects"], 2);

    // Somebody else's file stays, and then the model is not written either.
    fs::write(bench.dir.0.join("chair.mtl"), "mine").unwrap();
    let problem = bench.refused("export", json!({ "file": "chair.obj" }));
    assert_eq!(problem.code, "file.exists");
    assert!(!bench.dir.0.join("chair.obj").exists());
    fs::remove_file(bench.dir.0.join("seat.mtl")).unwrap();
    let answer = bench.done("import", json!({ "file": "seat.obj" }));
    assert!(
        answer["leftOut"].to_string().contains("plain color"),
        "{answer}"
    );
}

#[test]
fn a_name_plate_is_written_and_corrected() {
    let mut bench = Bench::new("text");
    let text = json!({ "words": "Ayse", "size": 0.01, "depth": 0.002 });
    bench.run(json!([
        cube("Plate", [0.0; 3]),
        { "name": "object.setSize", "params": { "object": "Plate", "size": [0.08, 0.02, 0.003] } },
        { "name": "text.add", "params": { "text": text, "position": [0.0, 0.0, 0.003] }, "as": "Name" },
        { "name": "text.set", "params": { "object": "Name", "words": "Ay\u{15f}e" } },
    ]));
    let scene = bench.done("scene", json!({}));
    let name = scene["objects"].as_array().unwrap().iter();
    let mut name = name.filter(|object| object["name"] == "Name");
    let name = name.next().unwrap();
    assert_eq!(name["words"], "Ay\u{15f}e");
    assert_eq!(name["size"][2], json!(0.002));
    assert_eq!(scene["objects"][0]["words"], Value::Null);
}

#[test]
fn files_go_out_and_come_back() {
    let mut bench = Bench::new("files");
    bench.run(json!([cube("Box", [0.0; 3])]));
    assert_eq!(bench.refused("save", json!({})).code, "file.noName");
    assert_eq!(bench.refused("new", json!({})).code, "scene.notSaved");
    assert_eq!(
        bench.done("save", json!({ "file": "a" }))["saved"],
        "a.polyfinch"
    );
    // Its picture is for the window's list of files.
    let file = fs::read(bench.dir.0.join("a.polyfinch")).unwrap();
    assert!(polyfinch_core::thumbnail(&file).unwrap().is_some());

    let exported = bench.done("export", json!({ "file": "box.stl" }));
    assert_eq!(exported["sizeInMetres"], json!([1.0, 1.0, 1.0]));
    assert_eq!(exported["triangles"], 12);
    bench.done("export", json!({ "file": "box.glb", "objects": ["Box"] }));
    bench.done("export", json!({ "file": "box.ply" }));
    let plate = json!({ "file": "box.3mf", "separate": true, "plate": [2.0, 2.0, 2.0] });
    assert_eq!(bench.done("export", plate)["triangles"], 12);
    let plate = json!({ "file": "none.3mf", "plate": [0.0, 2.0, 2.0] });
    assert_eq!(bench.refused("export", plate).code, "edit.valueOutOfRange");
    assert_eq!(
        bench.refused("export", json!({ "file": "box.fbx" })).code,
        "file.wrongFormat"
    );

    bench.done("new", json!({}));
    let answer = bench.done("import", json!({ "file": "box.stl" }));
    assert_eq!(answer["added"][0]["size"], json!([1.0, 1.0, 1.0]));
    assert_eq!(bench.names(), ["box"]);
    bench.done("undo", json!({}));
    // It says what can be read instead.
    let refused = bench.refused("import", json!({ "file": "box.3mf" }));
    assert_eq!(refused.code, "file.wrongFormat");
    let answer = bench.done("import", json!({ "file": "box.ply" }));
    assert_eq!(answer["added"][0]["size"], json!([1.0, 1.0, 1.0]));
    bench.done("undo", json!({}));
    let opened = bench.done("open", json!({ "file": "a.polyfinch" }));
    assert_eq!(
        (&opened["file"], &opened["isSaved"]),
        (&json!("a.polyfinch"), &json!(true))
    );
    assert_eq!(bench.names(), ["Box"]);
    // Now it is the open file and needs neither a name nor permission.
    bench.run(json!([cube("Lid", [0.0, 0.0, 1.0])]));
    bench.done("save", json!({}));

    let files = bench.done("files", json!({}))["files"].clone();
    let files: Vec<_> = files
        .as_array()
        .unwrap()
        .iter()
        .map(|it| &it["file"])
        .cloned()
        .collect();
    assert_eq!(files, ["a.polyfinch", "box.glb", "box.ply", "box.stl"]);
}

/// A scene from the window with a plan on the wall, five times as large as the model.
#[test]
fn somebody_who_cannot_see_it_makes_it_printable() {
    let mut bench = Bench::new("print");
    assert_eq!(bench.refused("check", json!({})).code, "export.empty");
    // A box without a lid, and a second object that shares its name with a group.
    bench.run(json!([
        cube("Box", [0.0; 3]),
        { "name": "edit.start", "params": { "object": "Box", "kind": "faces" } },
        { "name": "edit.select", "params": { "elements": { "faces": [5] } } },
        { "name": "mesh.delete", "params": {} },
        { "name": "edit.stop", "params": {} },
    ]));
    let found = bench.done("check", json!({ "thinnest": 0.002 }));
    assert_eq!(found["canBePrinted"], false);
    assert_eq!(found["size"], json!([1.0, 1.0, 1.0]));
    assert_eq!(found["notMeasured"], json!(["Box"]));
    let flaws = |found: &Value| -> Vec<String> {
        let findings = found["findings"].as_array().unwrap().iter();
        let names = findings.map(|finding| finding["flaw"].as_str().unwrap().to_owned());
        names.collect()
    };
    assert_eq!(flaws(&found), ["tooLarge", "open"]);
    let open = &found["findings"][1];
    assert_eq!(
        (&open["count"], &open["mustBeRepaired"]),
        (&json!(1), &json!(true))
    );
    let place = &open["places"][0];
    assert_eq!(place["object"], "Box");
    let sides = place["size"].as_array().unwrap().iter();
    assert_eq!(sides.filter(|side| **side == json!(1.0)).count(), 2);

    // It is enough to hand back the first repair until nothing is left to repair.
    for _ in 0..5 {
        let found = bench.done("check", json!({}));
        let findings = found["findings"].as_array().unwrap().iter();
        let mut repairs = findings.filter_map(|finding| finding["repairs"].get(0));
        let Some(repair) = repairs.next() else {
            assert_eq!(found["canBePrinted"], true);
            assert!(found["thinnest"].as_f64().unwrap() >= 0.001);
            assert!(found.get("notMeasured").is_none());
            assert!(flaws(&found).iter().all(|flaw| flaw == "hanging"));
            return;
        };
        assert_eq!(repair["params"]["objects"], json!(["Box"]));
        bench.run(json!([repair]));
    }
    panic!("five repairs were not enough");
}

#[test]
fn a_reference_picture_is_no_part_of_the_model() {
    let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    png.extend([0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0]);
    // The checksum of these.
    png.extend([0x3a, 0x7e, 0x9b, 0x55]);
    let plan = NewImage {
        text: "Plan".into(),
        pixels: None,
        position: [0.0, 2.0, 1.0],
        width: 5.0,
        facing: Facing::Front,
        look: ImageLook::default(),
    };
    let mut window = Session::default();
    window.execute(plan.into_command(&png)).unwrap();
    let file = window.save(None).unwrap();

    let mut bench = Bench::new("reference");
    fs::write(bench.dir.0.join("plan.polyfinch"), file).unwrap();
    let opened = bench.done("open", json!({ "file": "plan.polyfinch" }));
    assert_eq!(opened["scene"], json!({ "objects": 0 }));
    // It hangs partly below the ground, and does not carry what touches it.
    let answer = bench.run(json!([cube("Box", [0.0, 1.5, 1.0])]));
    assert_eq!(answer["scene"]["size"], json!([1.0, 1.0, 1.0]));
    assert_eq!(answer["scene"]["floating"], json!(["Box"]));
    assert!(answer["scene"].get("belowGround").is_none(), "{answer}");

    let scene = bench.done("scene", json!({}));
    assert_eq!(bench.names(), ["Plan", "Box"]);
    assert_eq!(scene["objects"][0]["referencePicture"], true);
    assert!(scene["objects"][1].get("referencePicture").is_none());
}

#[test]
fn nothing_leads_out_of_the_folder() {
    let mut bench = Bench::new("outside");
    let outside = bench.dir.0.with_file_name("polyfinch-outside.glb");
    bench.run(json!([cube("Box", [0.0; 3])]));
    for name in ["../polyfinch-outside.glb", outside.to_str().unwrap()] {
        assert_eq!(
            bench.refused("export", json!({ "file": name })).code,
            "file.badName"
        );
        assert_eq!(
            bench.refused("import", json!({ "file": name })).code,
            "file.badName"
        );
    }
    let save = bench.refused("save", json!({ "file": "../a.polyfinch" }));
    assert_eq!(save.code, "file.badName");
    assert!(!outside.exists() && bench.dir.files().is_empty());
}

#[test]
fn bad_input_is_explained() {
    let mut bench = Bench::new("bad-input");
    for (steps, part) in [
        (json!([]), "1 to 1000"),
        (
            json!([{ "name": "object.add", "shape": {} }]),
            "unknown field `shape`",
        ),
        (
            json!([{ "name": "object.add", "params": { "shape": { "kind": "box" } } }]),
            "`cube`",
        ),
        (
            json!([{ "name": "object.move", "params": { "objects": ["Leg"] } }]),
            "\"Leg\"",
        ),
        (
            json!([{ "name": "object.paste", "params": {} }]),
            "object.paste",
        ),
    ] {
        let problem = bench.refused("run", json!({ "steps": steps }));
        assert!(problem.problem.contains(part), "{problem:?}");
    }
    let size = json!({ "name": "object.add",
        "params": { "shape": { "kind": "cube", "size": 0 }, "position": [0, 0, 0] } });
    let problem = bench.refused("run", json!({ "steps": [size] }));
    // Between which values it would have worked.
    assert!(problem.values["min"].is_number() && problem.values["max"].is_number());
}

#[test]
fn a_cup_is_made_by_somebody_who_cannot_see_it() {
    let mut bench = Bench::new("cup");
    bench.run(json!([
        { "name": "object.add", "as": "Cup", "params":
            { "shape": { "kind": "cylinder", "radius": 0.04, "height": 0.1, "segments": 32 },
              "position": [0, 0, 0] } },
        { "name": "edit.start", "params": { "object": "Cup", "kind": "faces" } },
    ]));
    let scene = bench.done("scene", json!({}));
    let editing = &scene["editing"];
    assert_eq!(
        (
            &editing["object"],
            &editing["selected"],
            &editing["openEdges"]
        ),
        (&json!("Cup"), &json!(0), &json!(0))
    );
    let parts = editing["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 34);
    let top = parts
        .iter()
        .find(|it| it["facing"] == json!([0.0, 0.0, 1.0]));
    let top = top.unwrap();
    assert_eq!(top["middle"], json!([0.0, 0.0, 0.1]));

    let report = bench.run(json!([
        { "name": "edit.select", "params": { "elements": { "faces": [top["part"]] } } },
        { "name": "mesh.inset", "params": { "thickness": 0.005 } },
        { "name": "mesh.extrude", "params": { "distance": -0.095 } },
    ]));
    let editing = &report["editing"];
    assert_eq!(editing["middle"], json!([0.0, 0.0, 0.005]));
    assert_eq!(
        (&editing["selected"], &editing["openEdges"]),
        (&json!(1), &json!(0))
    );
    assert!(editing.get("parts").is_none());

    let report = bench.run(json!([{ "name": "edit.stop", "params": {} }]));
    assert!(report.get("editing").is_none());
}

#[test]
fn the_catalog_is_asked_twice_and_not_for_everything() {
    let mut bench = Bench::new("catalog");
    let overview = bench.done("catalog", json!({}));
    assert_eq!(bench.done("catalog", json!({ "about": [] })), overview);
    let subjects = overview["subjects"].as_object().unwrap();
    let all: Vec<_> = subjects.keys().collect();
    let problem = bench.refused("catalog", json!({ "about": all }));
    assert_eq!(problem.code, "catalog.tooMuch");
    let problem = bench.refused("catalog", json!({ "about": ["objects", "furniture"] }));
    assert_eq!(problem.code, "catalog.unknown");
    assert!(problem.problem.contains("\"furniture\""));

    // The run that the overview shows really works, and makes something sensible.
    let answer = bench.run(overview["exampleRun"].clone());
    assert_eq!(answer["scene"]["size"], json!([0.4, 0.4, 0.45]));
    assert!(answer["scene"].get("floating").is_none(), "{answer}");
    let scene = bench.done("scene", json!({}));
    assert_eq!(scene["groups"].as_array().unwrap().len(), 1);
}

/// What a newcomer is expected to manage after reading the overview and two subjects.
#[test]
fn a_table_and_four_chairs_need_only_two_subjects() {
    let mut bench = Bench::new("furniture");
    let known = bench.done("catalog", json!({ "about": ["objects", "arranging"] }));
    let known = known["commands"].as_array().unwrap().iter();
    let known: Vec<_> = known.map(|it| it["name"].clone()).collect();

    let mut steps = vec![];
    let add = |steps: &mut Vec<Value>, name: &str, size: [f32; 3], position: [f32; 3]| {
        steps.push(cube(name, position));
        steps.push(json!({ "name": "object.setSize",
            "params": { "object": name, "size": size } }));
    };
    let group = |steps: &mut Vec<Value>, name: &str, first: &str, last: &[&str]| {
        let legs = (1..=4).map(|leg| format!("{first} {leg}"));
        let parts: Vec<_> = legs.chain(last.iter().map(|&it| it.to_owned())).collect();
        steps.push(json!({ "name": "group.create", "params": { "objects": parts, "text": name } }));
    };
    let corners = [
        (1, 1.0, 1.0),
        (2, -1.0, 1.0),
        (3, 1.0, -1.0),
        (4, -1.0, -1.0),
    ];
    for (leg, x, y) in corners {
        let name = format!("Table leg {leg}");
        add(
            &mut steps,
            &name,
            [0.05, 0.05, 0.7],
            [0.55 * x, 0.35 * y, 0.0],
        );
    }
    add(&mut steps, "Table top", [1.2, 0.8, 0.04], [0.0, 0.0, 0.7]);
    group(&mut steps, "Table", "Table leg", &["Table top"]);
    for (leg, x, y) in corners {
        let name = format!("Chair leg {leg}");
        let place = [0.18 * x, 0.18 * y - 0.75, 0.0];
        add(&mut steps, &name, [0.04, 0.04, 0.42], place);
    }
    add(&mut steps, "Seat", [0.42, 0.42, 0.04], [0.0, -0.75, 0.42]);
    add(&mut steps, "Back", [0.42, 0.04, 0.4], [0.0, -0.94, 0.46]);
    group(&mut steps, "Chair", "Chair leg", &["Seat", "Back"]);
    for turn in 1_u8..=3 {
        let name = format!("Chair {}", turn + 1);
        steps.push(json!({ "name": "object.duplicate", "as": name,
            "params": { "objects": ["Chair"], "offset": [0, 0, 0], "linked": true } }));
        let angle = f32::from(turn) * std::f32::consts::FRAC_PI_2;
        steps.push(
            json!({ "name": "object.rotate", "params": { "objects": [name],
            "axis": [0, 0, 1], "angle": angle, "pivot": [0, 0, 0] } }),
        );
    }
    assert!(steps.iter().all(|step| known.contains(&step["name"])));

    let scene = bench.run(Value::Array(steps))["scene"].clone();
    assert_eq!(scene["objects"], 5 + 4 * 6);
    assert_eq!(scene["size"], json!([1.92, 1.92, 0.86]));
    for mistake in ["floating", "belowGround"] {
        assert!(scene.get(mistake).is_none(), "{scene}");
    }
    let groups = bench.done("scene", json!({}))["groups"].clone();
    assert_eq!(groups.as_array().unwrap().len(), 5);
}
