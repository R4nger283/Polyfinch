//! The real program: its arguments, its exit codes and the server on its standard input.

#![expect(clippy::unwrap_used, reason = "tests")]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};

use polyfinch_files::testing::TempDir;
use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_polyfinch-cli");

fn start(folder: &Path, arguments: &[&str]) -> Output {
    let mut command = Command::new(PROGRAM);
    command.args(arguments).current_dir(folder);
    command.output().unwrap()
}

fn cube(size: f32) -> String {
    let shape = json!({ "kind": "cube", "size": size });
    let params = json!({ "shape": shape, "position": [0, 0, 0] });
    json!([{ "name": "object.add", "params": params, "as": "Box" }]).to_string()
}

#[test]
fn steps_become_files() {
    let dir = TempDir::created("program-run");
    // With the mark that Windows PowerShell writes.
    fs::write(dir.0.join("steps.json"), format!("\u{feff}{}", cube(1.0))).unwrap();
    let files = [
        "--save",
        "a.polyfinch",
        "--export",
        "a.glb",
        "--export",
        "a.stl",
    ];
    let run = ["run", "steps.json", "--folder", ".", "--picture", "front"];
    let output = start(&dir.0, &[&run[..], &files[..]].concat());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let answers: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(answers[0]["added"][0]["name"], "Box");
    let expected = ["a.glb", "a.polyfinch", "a.stl", "front.png", "steps.json"];
    assert_eq!(dir.files(), expected);

    // The files are there now, and this run did not make them.
    let output = start(
        &dir.0,
        &["run", "steps.json", "--folder", ".", "--export", "a.glb"],
    );
    assert_eq!(output.status.code(), Some(1));
    let problem: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(problem["code"], "file.exists");
    let again = [
        "run",
        "steps.json",
        "--folder",
        ".",
        "--export",
        "a.glb",
        "--replace",
    ];
    assert!(start(&dir.0, &again).status.success());
}

#[test]
fn a_dry_run_says_what_it_leaves_out() {
    let dir = TempDir::created("program-dry-run");
    fs::write(dir.0.join("steps.json"), cube(1.0)).unwrap();
    let answers = |more: &[&str]| -> Value {
        let run = ["run", "steps.json", "--folder", ".", "--dry-run"];
        let output = start(&dir.0, &[&run[..], more].concat());
        assert!(output.status.success(), "{more:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    };
    let asked = answers(&["--check", "--save", "a.polyfinch"]);
    assert_eq!(asked[1]["notDone"], json!(["--check", "--save"]));
    assert_eq!(answers(&[]).as_array().unwrap().len(), 1);
    assert_eq!(dir.files(), ["steps.json"]);
}

#[test]
fn mistakes_have_exit_codes() {
    let dir = TempDir::created("program-mistakes");
    fs::write(dir.0.join("bad.json"), cube(0.0)).unwrap();
    let code = |arguments: &[&str]| start(&dir.0, arguments).status.code();
    assert_eq!(code(&["run", "bad.json", "--folder", "."]), Some(1));
    assert_eq!(code(&["run", "gone.json", "--folder", "."]), Some(1));
    assert_eq!(code(&["mcp", "--folder", "gone"]), Some(1));
    assert_eq!(code(&["mcp"]), Some(2));
    assert_eq!(
        code(&["run", "bad.json", "--folder", ".", "--verbose"]),
        Some(2)
    );
    assert_eq!(code(&["--help"]), Some(0));
}

#[test]
fn the_catalog_comes_in_parts_or_as_a_file() {
    let dir = TempDir::created("program-catalog");
    let answer = |arguments: &[&str]| -> Value {
        let output = start(&dir.0, &[&["catalog"], arguments].concat());
        assert!(output.status.success(), "{arguments:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    };
    let count = |value: &Value| value["commands"].as_array().unwrap().len();
    let overview = answer(&[]);
    assert!(overview["subjects"]["objects"]["commands"]["object.add"].is_string());
    let objects = count(&answer(&["objects"]));
    assert_eq!(count(&answer(&["objects", "mesh.bevel"])), objects + 1);

    let write = ["--all", "all.json", "--folder", "."];
    assert_eq!(answer(&write)["saved"], "all.json");
    let all = fs::read(dir.0.join("all.json")).unwrap();
    let all: Value = serde_json::from_slice(&all).unwrap();
    assert!(count(&all) > objects + 1);

    let refused = |arguments: &[&str]| start(&dir.0, &[&["catalog"], arguments].concat());
    // It is there now, and this run did not make it.
    assert_eq!(refused(&write).status.code(), Some(1));
    answer(&[&write[..], &["--replace"]].concat());
    assert_eq!(refused(&["--all", "b.json"]).status.code(), Some(2));
    let both = [&["objects"], &write[..]].concat();
    assert_eq!(refused(&both).status.code(), Some(2));
    let output = refused(&["furniture"]);
    assert_eq!(output.status.code(), Some(1));
    let problem: Value = serde_json::from_slice(&output.stderr).unwrap();
    let subjects = problem["values"]["subjects"].as_array().unwrap();
    assert!(subjects.contains(&json!("objects")), "{problem}");
}

#[test]
fn the_server_answers_until_its_input_ends() {
    let dir = TempDir::created("program-mcp");
    let mut server = Command::new(PROGRAM)
        .args(["mcp", "--folder"])
        .arg(&dir.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    let mut output = BufReader::new(server.stdout.take().unwrap()).lines();
    let mut ask = |method: &str, params: Value| -> Value {
        let message = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        writeln!(input, "{message}").unwrap();
        // Each answer has to come at once and not only when the program ends.
        serde_json::from_str(&output.next().unwrap().unwrap()).unwrap()
    };
    let greeting = ask("initialize", json!({ "protocolVersion": "2025-11-25" }));
    assert_eq!(greeting["result"]["serverInfo"]["name"], "polyfinch");
    let steps: Value = serde_json::from_str(&cube(1.0)).unwrap();
    let call = |name: &str, input: Value| json!({ "name": name, "arguments": input });
    ask("tools/call", call("run", json!({ "steps": steps })));
    let saved = ask("tools/call", call("export", json!({ "file": "a.glb" })));
    assert!(saved["result"].get("isError").is_none(), "{saved}");
    drop(input);
    assert!(server.wait().unwrap().success());
    assert_eq!(dir.files(), ["a.glb"]);
}
