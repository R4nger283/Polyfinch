//! The catalogue: everything somebody needs to write commands without any other document. It is
//! made from what `polyfinch_core::command_schema` and `command_examples` say.
//!
//! It is handed out in parts, because all of it together is too long for one answer: first
//! [`Overview`], then [`Details`] of the subjects or commands that are asked for.

use std::collections::{BTreeMap, BTreeSet};

use polyfinch_core::{Command, Session, command_examples, command_schema};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::names::{Names, closest};
use crate::problem::Problem;
use crate::subjects::{SUBJECTS, Subject};
use crate::texts::Texts;

const OBJECT: &str = "#/$defs/ObjectId";
const GROUP: &str = "#/$defs/GroupId";
const MATERIAL: &str = "#/$defs/MaterialId";
const DEFS: &str = "#/$defs/";
/// Where a `$ref` points to after [`simplify`].
const TYPES: &str = "#/types/";

const RULES: [&str; 8] = [
    "Lengths are metres. X points right, Y to the back, Z up; the ground is z = 0. The front of a model faces -Y.",
    "The position of a shape is the middle of its base: a cube of 1 m at [0, 0, 0] stands on the ground and reaches z = 1.",
    "To make a box of any size add a cube, then use object.setSize with [width, depth, height]. Its base stays where it is.",
    "object.rotate takes radians, object.setRotation takes degrees.",
    "Objects are called by the name that the scene shows, or by their id. In a list the name of a group stands for everything in it.",
    "A run is a list of steps, each with the name of a command and its params. A step can have \"as\": the new object gets this name, and later steps can use it.",
    "To change parts of an object: edit.start, then ask for the scene, which lists its faces, edges or points with their numbers and places. Choose with edit.select, then use mesh.* commands: they work on what is selected, and what they make stays selected. The numbers change with every mesh.* command. edit.stop at the end.",
    "Commands only change the scene. Pictures, files, undo and the check for 3D printing are no commands but tools of their own, or options of the command line.",
];

const MORE: &str = "This is only the overview. Ask the catalog about one or more subjects or commands to get their parameters and working examples, best about everything you need at once.";

const EXAMPLE_SCENE: &str = "The examples use a scene with the objects Seat and Back (together the group Chair), Cushion (attached to Seat), Table and Lamp.";

pub struct Catalog {
    entries: Vec<Entry>,
    /// What `$ref` in the parameters points to.
    types: BTreeMap<String, Value>,
}

/// What somebody needs to know first, and enough to choose from.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview<'a> {
    example_run: Value,
    more: &'static str,
    rules: [&'static str; 8],
    subjects: BTreeMap<&'static str, Contents<'a>>,
}

#[derive(Serialize)]
struct Contents<'a> {
    about: &'static str,
    /// The first sentence about each.
    commands: BTreeMap<&'a str, &'a str>,
}

/// Everything about some of the commands.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Details<'a> {
    commands: Vec<&'a Entry>,
    /// Where the examples would work.
    example_scene: &'static str,
    /// Only those that these commands need.
    types: BTreeMap<&'a str, &'a Value>,
}

#[derive(Serialize)]
pub struct Entry {
    name: String,
    about: String,
    /// JSON schema.
    params: Value,
    /// Commands that have to come before the example in that scene.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<Value>,
    pub example: Value,
    /// Where in the parameters a name can stand for an id, as JSON pointers.
    #[serde(skip)]
    ids: Vec<(String, Meaning)>,
}

#[derive(Clone, Copy)]
enum Meaning {
    Object,
    Objects,
    Group,
    Material,
}

impl Catalog {
    pub fn new(texts: &Texts) -> Result<Self, Problem> {
        let mut schema = command_schema();
        let (document, examples) = command_examples()?;
        let examples: BTreeMap<_, _> = examples
            .iter()
            .map(|example| (example.command.name(), example))
            .collect();
        let mut fields = BTreeMap::new();
        for described in schema["oneOf"].as_array().into_iter().flatten() {
            let name = described["properties"]["name"]["const"].as_str();
            let ids = id_fields(&described["properties"]["params"], &schema["$defs"]);
            fields.insert(name.unwrap_or_default().to_owned(), ids);
        }
        let printed = |command: &Command, names: &Names| {
            let ids = fields.get(command.name()).map_or(&[][..], Vec::as_slice);
            with_names(command, ids, names)
        };
        let start = Session::new(document);

        let mut entries = Vec::new();
        for described in schema["oneOf"].as_array_mut().into_iter().flatten() {
            let name = described["properties"]["name"]["const"].as_str();
            let name = name.unwrap_or_default().to_owned();
            let mut params = described["properties"]["params"].take();
            simplify(&mut params);
            share_vectors(&mut params);
            let (mut before, mut shown) = (vec![], Value::Null);
            if let Some(example) = examples.get(name.as_str()) {
                let mut session = start.clone();
                let names = |session: &Session| Names::of(session.document(), texts);
                for first in &example.before {
                    before.push(printed(first, &names(&session))?);
                    session.execute(first.clone())?;
                }
                shown = printed(&example.command, &names(&session))?;
            }
            let ids = fields.get(&name).cloned().unwrap_or_default();
            entries.push(Entry {
                about: one_line(described["description"].as_str().unwrap_or_default()),
                name,
                params,
                before,
                example: shown,
                ids,
            });
        }

        let mut types = BTreeMap::from([(
            "Vector".to_owned(),
            json!({ "description": "[x, y, z]", "type": "array", "items": { "type": "number" } }),
        )]);
        for (name, described) in schema["$defs"].as_object_mut().into_iter().flatten() {
            let described = match name.as_str() {
                "ObjectId" => {
                    json!({ "description": "An object: its name as the scene shows it, or its id. In a list the name of a group stands for everything in it." })
                }
                "GroupId" => json!({ "description": "A group: its name or its id." }),
                "MaterialId" => json!({ "description": "A material: its name or its id." }),
                _ => {
                    simplify(described);
                    share_vectors(described);
                    described.take()
                }
            };
            types.insert(name.clone(), described);
        }
        Ok(Self { entries, types })
    }

    pub fn overview(&self) -> Overview<'_> {
        let contents = SUBJECTS.iter().map(|subject| {
            let commands = self.of_subject(subject);
            let commands =
                commands.map(|entry| (entry.name.as_str(), first_sentence(&entry.about)));
            let contents = Contents {
                about: subject.about,
                commands: commands.collect(),
            };
            (subject.name, contents)
        });
        Overview {
            example_run: example_run(),
            more: MORE,
            rules: RULES,
            subjects: contents.collect(),
        }
    }

    /// `wanted` are names of subjects and of commands. What is meant twice is there once.
    pub fn details(&self, wanted: &[String]) -> Result<Details<'_>, Problem> {
        let mut chosen = BTreeSet::new();
        for name in wanted {
            if let Some(subject) = Subject::named(name) {
                chosen.extend(self.of_subject(subject).map(|entry| entry.name.as_str()));
            } else if let Ok(entry) = self.entry(name) {
                chosen.insert(entry.name.as_str());
            } else {
                return Err(self.unknown(name));
            }
        }
        let entries = self.entries.iter();
        Ok(self.explain(entries.filter(|entry| chosen.contains(entry.name.as_str()))))
    }

    /// All of it, for a file. Nobody reads that much at once.
    pub fn everything(&self) -> Result<Value, Problem> {
        let mut all = serde_json::to_value(self.explain(self.entries.iter()))?;
        let overview = serde_json::to_value(self.overview())?;
        if let (Value::Object(all), Value::Object(overview)) = (&mut all, overview) {
            all.extend(overview);
            all.remove("more");
        }
        Ok(all)
    }

    fn explain<'a>(&'a self, commands: impl Iterator<Item = &'a Entry>) -> Details<'a> {
        let commands: Vec<_> = commands.collect();
        Details {
            types: self.types_in(&commands),
            commands,
            example_scene: EXAMPLE_SCENE,
        }
    }

    fn of_subject(&self, subject: &Subject) -> impl Iterator<Item = &Entry> {
        let is_in = |entry: &&Entry| {
            let of_entry = Subject::of(&entry.name);
            of_entry.is_some_and(|it| it.name == subject.name)
        };
        self.entries.iter().filter(is_in)
    }

    /// Also those that a type itself refers to.
    fn types_in<'a>(&'a self, commands: &[&'a Entry]) -> BTreeMap<&'a str, &'a Value> {
        let mut found = BTreeMap::new();
        let mut open: Vec<&Value> = commands.iter().map(|entry| &entry.params).collect();
        while let Some(schema) = open.pop() {
            match schema {
                Value::Object(map) => {
                    let target = map.get("$ref").and_then(Value::as_str);
                    let name = target.and_then(|target| target.strip_prefix(TYPES));
                    if let Some((name, described)) =
                        name.and_then(|name| self.types.get_key_value(name))
                        && found.insert(name.as_str(), described).is_none()
                    {
                        open.push(described);
                    }
                    open.extend(map.values());
                }
                Value::Array(list) => open.extend(list),
                _ => {}
            }
        }
        found
    }

    fn unknown(&self, name: &str) -> Problem {
        let subjects = SUBJECTS.iter().map(|subject| subject.name);
        let subjects: Vec<_> = subjects.collect();
        let text = format!("The catalog has no subject and no command called \"{name}\".");
        Problem {
            did_you_mean: closest(name, subjects.iter().copied().chain(self.names())),
            values: Map::from_iter([
                ("subjects".to_owned(), subjects.into()),
                ("commands".to_owned(), self.names().collect()),
            ]),
            ..Problem::new("catalog.unknown", text)
        }
    }

    pub fn entry(&self, name: &str) -> Result<&Entry, Problem> {
        let found = self.entries.iter().find(|entry| entry.name == name);
        found.ok_or_else(|| {
            let text = format!("There is no command called \"{name}\".");
            Problem {
                did_you_mean: closest(name, self.names()),
                ..Problem::new("command.unknown", text)
            }
        })
    }

    /// The way in which `run` wants a command, with names where it is clear what they mean.
    pub fn step(&self, command: &Command, names: &Names) -> Result<Value, Problem> {
        with_names(command, &self.entry(command.name())?.ids, names)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| entry.name.as_str())
    }
}

impl Entry {
    /// Makes the command. `names` is only asked for if a name has to be looked up.
    pub fn command(
        &self,
        mut params: Value,
        names: impl FnOnce() -> Names,
    ) -> Result<Command, Problem> {
        let has_name = |(place, _): &(String, Meaning)| match params.pointer(place) {
            Some(Value::Array(list)) => list.iter().any(Value::is_string),
            Some(value) => value.is_string(),
            None => false,
        };
        if self.ids.iter().any(has_name) {
            let names = names();
            for (place, meaning) in &self.ids {
                if let Some(value) = params.pointer_mut(place) {
                    look_up(value, *meaning, &names)?;
                }
            }
        }
        let command = json!({ "name": self.name, "params": params });
        serde_json::from_value(command)
            .map_err(|error| Problem::new("command.invalid", error.to_string()))
    }
}

/// Ids are found by their type and not by the name of the parameter. All of them are direct
/// parameters, or fields of one that is an object of a type of its own; a test sees to that.
fn id_fields(params: &Value, types: &Value) -> Vec<(String, Meaning)> {
    let direct = ids_among(params);
    let inner = fields_of(params).flat_map(|(field, schema)| {
        let name = schema["$ref"].as_str();
        let of_type = &types[name
            .and_then(|it| it.strip_prefix(DEFS))
            .unwrap_or_default()];
        let variants = of_type["oneOf"].as_array().into_iter().flatten();
        let ids = variants.chain([of_type]).flat_map(ids_among);
        ids.map(move |(place, meaning)| (format!("/{field}{place}"), meaning))
    });
    direct.chain(inner).collect()
}

fn fields_of(schema: &Value) -> impl Iterator<Item = (&String, &Value)> {
    schema["properties"].as_object().into_iter().flatten()
}

fn ids_among(schema: &Value) -> impl Iterator<Item = (String, Meaning)> {
    let meaning = |schema: &Value| match schema["$ref"].as_str() {
        Some(OBJECT) => Some(Meaning::Object),
        Some(GROUP) => Some(Meaning::Group),
        Some(MATERIAL) => Some(Meaning::Material),
        _ if schema["items"]["$ref"] == OBJECT => Some(Meaning::Objects),
        _ => None,
    };
    fields_of(schema)
        .filter_map(move |(field, schema)| Some((format!("/{field}"), meaning(schema)?)))
}

fn look_up(value: &mut Value, meaning: Meaning, names: &Names) -> Result<(), Problem> {
    match (meaning, &*value) {
        (Meaning::Object, Value::String(name)) => *value = names.object(name)?.0.into(),
        (Meaning::Group, Value::String(name)) => *value = names.group(name)?.0.into(),
        (Meaning::Material, Value::String(name)) => *value = names.material(name)?.0.into(),
        (Meaning::Objects, Value::Array(list)) => {
            let mut ids = Vec::with_capacity(list.len());
            for item in list {
                match item {
                    Value::String(name) => {
                        ids.extend(names.objects(name)?.into_iter().map(|id| id.0.into()));
                    }
                    other => ids.push(other.clone()),
                }
            }
            *value = Value::Array(ids);
        }
        _ => {}
    }
    Ok(())
}

/// The other way round.
fn with_names(
    command: &Command,
    ids: &[(String, Meaning)],
    names: &Names,
) -> Result<Value, Problem> {
    let mut value = serde_json::to_value(command)?;
    let name_of = |id: &Value| id.as_u64().and_then(|id| names.name_of(id));
    let material = |id: &Value| id.as_u64().and_then(|id| names.name_of_material(id));
    for (place, meaning) in ids {
        let Some(value) = value["params"].pointer_mut(place) else {
            continue;
        };
        if let (Meaning::Objects, Value::Array(list)) = (meaning, &mut *value) {
            for item in list {
                if let Some(name) = name_of(item) {
                    *item = name.into();
                }
            }
        } else if let Some(name) = match meaning {
            Meaning::Material => material(value),
            _ => name_of(value),
        } {
            *value = name.into();
        }
    }
    shorten_numbers(&mut value);
    Ok(value)
}

/// An `f32` like 0.45 would be shown with all the digits of an `f64`.
fn shorten_numbers(value: &mut Value) {
    match value {
        Value::Number(number) if number.is_f64() => {
            let short = number
                .as_f64()
                .map(|number| crate::summary::tidy(number as f32));
            *value = short.map_or(Value::Null, Value::from);
        }
        Value::Array(list) => list.iter_mut().for_each(shorten_numbers),
        Value::Object(map) => map.values_mut().for_each(shorten_numbers),
        _ => {}
    }
}

/// Leaves out what only repeats something, because whoever reads this pays for every word.
pub fn simplify(schema: &mut Value) {
    match schema {
        Value::Object(map) => {
            map.remove("format");
            tidy_texts(map);
            map.values_mut().for_each(simplify);
        }
        Value::Array(list) => list.iter_mut().for_each(simplify),
        _ => {}
    }
}

/// Lists of three numbers are nearly everywhere, so they only name the type that explains them.
fn share_vectors(schema: &mut Value) {
    let is_vector = schema["maxItems"] == 3 && schema["items"]["type"] == "number";
    match schema {
        Value::Object(map) if is_vector => {
            let about = map.remove("description");
            map.clear();
            map.insert("$ref".into(), format!("{TYPES}Vector").into());
            map.extend(about.map(|about| ("description".to_owned(), about)));
        }
        Value::Object(map) => map.values_mut().for_each(share_vectors),
        Value::Array(list) => list.iter_mut().for_each(share_vectors),
        _ => {}
    }
}

fn tidy_texts(map: &mut Map<String, Value>) {
    if let Some(Value::String(about)) = map.get_mut("description") {
        *about = one_line(about);
    }
    if let Some(Value::String(target)) = map.get_mut("$ref") {
        *target = target.replace("#/$defs/", TYPES);
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The comments of commands are written so that this one says what the command is for.
fn first_sentence(text: &str) -> &str {
    let end = text.find(". ").map_or(text.len(), |dot| dot + 1);
    text.get(..end).unwrap_or(text)
}

/// A stool, to show how a run looks.
fn example_run() -> Value {
    json!([
        { "name": "object.add", "as": "Top", "params":
            { "shape": { "kind": "cube", "size": 1 }, "position": [0, 0, 0.42] } },
        { "name": "object.setSize", "params": { "object": "Top", "size": [0.4, 0.4, 0.03] } },
        { "name": "object.add", "as": "Post", "params":
            { "shape": { "kind": "cylinder", "radius": 0.04, "height": 0.42, "segments": 32 },
              "position": [0, 0, 0] } },
        { "name": "group.create", "params": { "objects": ["Top", "Post"], "text": "Stool" } },
    ])
}

#[cfg(test)]
mod tests {
    use polyfinch_core::Session;

    use super::*;
    use crate::texts::Language;

    fn texts() -> Texts {
        Texts::new(Language::English).unwrap()
    }

    #[test]
    fn every_example_works_as_it_is_printed() {
        let texts = texts();
        let catalog = Catalog::new(&texts).unwrap();
        assert!(catalog.entries.len() > 20);
        for entry in &catalog.entries {
            let mut session = Session::new(command_examples().unwrap().0);
            for before in &entry.before {
                let name = before["name"].as_str().unwrap();
                let names = || Names::of(session.document(), &texts);
                let first = catalog.entry(name).unwrap();
                let command = first.command(before["params"].clone(), names).unwrap();
                session.execute(command).unwrap();
            }
            let params = entry.example["params"].clone();
            let names = || Names::of(session.document(), &texts);
            let command = entry.command(params, names).unwrap();
            let change = session.execute(command).unwrap();
            assert!(
                !change.changed_objects.is_empty()
                    || entry.name == "group.rename"
                    || entry.name.starts_with("material."),
                "{}",
                entry.name
            );
        }
    }

    #[test]
    fn examples_use_names() {
        let catalog = Catalog::new(&texts()).unwrap();
        let example = &catalog.entry("group.rename").unwrap().example;
        assert_eq!(example["params"]["group"], "Chair");
        let example = &catalog.entry("object.attach").unwrap().example;
        assert_eq!(
            example["params"],
            json!({ "objects": ["Back"], "to": "Cushion" })
        );
        let example = &catalog.entry("object.setSize").unwrap().example;
        assert_eq!(example["params"]["size"].to_string(), "[0.45,0.45,0.04]");
    }

    #[test]
    fn ids_are_nowhere_but_where_names_are_looked_up() {
        // An id deeper inside would silently not accept names.
        let schema = command_schema();
        let found = schema.to_string().matches("Id\"").count();
        let entries = schema["oneOf"].as_array().unwrap().iter();
        let looked_up: usize = entries
            .map(|entry| id_fields(&entry["properties"]["params"], &json!({})).len())
            .sum();
        // The others are the three definitions themselves, and one each in the types of the effects
        // and of what is painted with.
        assert_eq!(found, looked_up + 5);
        let catalog = Catalog::new(&texts()).unwrap();
        for name in ["modifier.add", "modifier.set"] {
            let ids = &catalog.entry(name).unwrap().ids;
            assert!(ids.iter().any(|(place, _)| place == "/modifier/with"));
        }
        for name in ["object.setMaterial", "mesh.setMaterial"] {
            let ids = &catalog.entry(name).unwrap().ids;
            assert!(ids.iter().any(|(place, _)| place == "/paint/material"));
        }
        let example = &catalog.entry("object.setMaterial").unwrap().example;
        assert_eq!(example["params"]["paint"], json!({ "material": "Red" }));
        let example = &catalog.entry("modifier.add").unwrap().example;
        assert_eq!(example["params"]["modifier"]["with"], "Back");
    }

    fn asked(catalog: &Catalog, wanted: &[&str]) -> Value {
        let wanted: Vec<_> = wanted.iter().map(|&name| name.to_owned()).collect();
        serde_json::to_value(catalog.details(&wanted).unwrap()).unwrap()
    }

    fn names(details: &Value) -> Vec<&str> {
        let commands = details["commands"].as_array().unwrap().iter();
        commands.map(|it| it["name"].as_str().unwrap()).collect()
    }

    #[test]
    fn the_overview_names_every_command_and_stays_short() {
        let catalog = Catalog::new(&texts()).unwrap();
        let overview = serde_json::to_value(catalog.overview()).unwrap();
        let subjects = overview["subjects"].as_object().unwrap();
        assert_eq!(subjects.len(), SUBJECTS.len());
        let mut listed = BTreeMap::new();
        for subject in subjects.values() {
            for (name, about) in subject["commands"].as_object().unwrap() {
                let about = about.as_str().unwrap();
                assert!(listed.insert(name.as_str(), about).is_none(), "{name}");
            }
        }
        for entry in &catalog.entries {
            let about = listed.get(entry.name.as_str()).unwrap();
            // More than the short form of a word was cut off, and a comment is not one long
            // sentence.
            assert!(about.ends_with('.') && !about.ends_with(".g."), "{about}");
            assert!((10..=220).contains(&about.len()), "{}: {about}", entry.name);
        }
        assert_eq!(listed.len(), catalog.entries.len());
        // About 5,000 tokens. Everybody pays for this one, whatever the work is.
        let text = overview.to_string();
        assert!(text.len() < 15_000, "{} bytes", text.len());
    }

    #[test]
    fn a_subject_stays_small_enough_to_be_read_at_once() {
        let catalog = Catalog::new(&texts()).unwrap();
        for subject in &SUBJECTS {
            let details = asked(&catalog, &[subject.name]);
            assert!(!names(&details).is_empty(), "{}", subject.name);
            let text = details.to_string();
            // An AI assistant reads about 25,000 tokens of one answer, and a token is about 3 bytes of
            // this. Two subjects at once should be possible too.
            assert!(
                text.len() < 40_000,
                "\"{}\" has {} bytes. Make two subjects out of it in SUBJECTS \
                 (crates/cli/src/subjects.rs).",
                subject.name,
                text.len()
            );
        }
    }

    #[test]
    fn answers_are_complete_and_have_nothing_else() {
        let catalog = Catalog::new(&texts()).unwrap();
        let wanted = SUBJECTS.iter().map(|subject| subject.name);
        for wanted in wanted.chain(catalog.names()) {
            let details = asked(&catalog, &[wanted]);
            let text = details.to_string();
            let types = details["types"].as_object().unwrap();
            for part in text.split("\"#/types/").skip(1) {
                let name = part.split('"').next().unwrap();
                assert!(types.contains_key(name), "{wanted}: {name}");
            }
            for name in types.keys() {
                assert!(
                    text.contains(&format!("\"{TYPES}{name}\"")),
                    "{wanted}: {name}"
                );
            }
            for unwanted in ["$defs", "\\n", "\"format\"", "object.paste\","] {
                assert!(!text.contains(unwanted), "{wanted}: {unwanted}");
            }
        }
        let details = asked(&catalog, &["mesh.bevel", "object.move", "mesh.bevel"]);
        assert_eq!(names(&details), ["object.move", "mesh.bevel"]);
        let details = asked(&catalog, &["cutting", "mesh.knife"]);
        let all = names(&details);
        assert_eq!(all.iter().filter(|name| **name == "mesh.knife").count(), 1);
    }

    #[test]
    fn everything_is_there_for_a_file() {
        let catalog = Catalog::new(&texts()).unwrap();
        let all = catalog.everything().unwrap();
        let expected: Vec<_> = catalog.names().collect();
        assert_eq!(names(&all), expected);
        for part in ["rules", "exampleRun", "exampleScene", "subjects"] {
            assert!(!all[part].is_null(), "{part}");
        }
        // Every type is needed by some command.
        assert_eq!(all["types"].as_object().unwrap().len(), catalog.types.len());
    }

    #[test]
    fn a_wrong_question_is_answered_with_what_there_is() {
        let catalog = Catalog::new(&texts()).unwrap();
        for wrong in ["shapes", "mesh.bevels", "", "mesh."] {
            let wanted = ["objects".to_owned(), wrong.to_owned()];
            let Err(problem) = catalog.details(&wanted) else {
                panic!("{wrong} was found");
            };
            assert_eq!(problem.code, "catalog.unknown");
            let count = |list: &str| problem.values[list].as_array().unwrap().len();
            assert_eq!(count("subjects"), SUBJECTS.len());
            assert_eq!(count("commands"), catalog.entries.len());
            assert!(!problem.did_you_mean.is_empty());
        }
        let problem = catalog.details(&["mesh.bevels".to_owned()]).err().unwrap();
        assert_eq!(problem.did_you_mean, ["mesh.bevel"]);
    }

    #[test]
    fn an_unknown_command_gets_a_suggestion() {
        let catalog = Catalog::new(&texts()).unwrap();
        let Err(problem) = catalog.entry("object.scale") else {
            panic!("found");
        };
        assert_eq!(problem.code, "command.unknown");
        assert!(!problem.did_you_mean.is_empty());
    }
}
