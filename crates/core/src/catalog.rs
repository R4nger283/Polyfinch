//! What a program needs to know to write commands: their JSON schema, made from the types and
//! the comments in the code, and an example of each. Nothing is written down a second time, so a
//! new command is in here by itself.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, generate::SchemaSettings, json_schema};
use serde_json::Value;

use crate::command::Command;
use crate::document::{Document, GroupId, ObjectId};
use crate::error::CoreError;
use crate::examples;
use crate::material::MaterialId;

/// JSON schema (2020-12) of a command. One entry of `oneOf` for each, with `name` and `params`.
/// Ids are references to `$defs/ObjectId`, `$defs/GroupId` and `$defs/MaterialId`, so that other ways to name an
/// object can be put there. Without `object.paste` and `object.addSaved`, whose content only the
/// core can make, and without reference pictures, which are for people to look at.
pub fn command_schema() -> Value {
    let generator = SchemaSettings::draft2020_12().into_generator();
    generator.into_root_schema_for::<Command>().to_value()
}

/// A command that works, in the scene that comes with it.
pub struct CommandExample {
    pub command: Command,
    /// What has to be done in the scene first. Mostly nothing.
    pub before: Vec<Command>,
}

/// The scene in which the examples work, and one example of every command.
pub fn command_examples() -> Result<(Document, Vec<CommandExample>), CoreError> {
    let (document, ids, group) = examples::scene()?;
    let examples = examples::commands(ids, group)?.into_iter();
    let examples = examples.map(|command| CommandExample {
        before: examples::before(&command, ids),
        command,
    });
    Ok((document, examples.collect()))
}

/// The derived schema of a transparent type would be a bare number wherever it is used.
macro_rules! id_schema {
    ($type:ident, $about:literal) => {
        impl JsonSchema for $type {
            fn schema_name() -> Cow<'static, str> {
                stringify!($type).into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({ "type": "integer", "minimum": 1, "description": $about })
            }
        }
    };
}
id_schema!(ObjectId, "Id of an object.");
id_schema!(GroupId, "Id of a group.");
id_schema!(MaterialId, "Id of a material.");

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// The name and the schema of the parameters of every command.
    fn entries(schema: &Value) -> Vec<(String, &Value)> {
        let entries = schema["oneOf"].as_array().unwrap().iter();
        entries
            .map(|entry| {
                let name = entry["properties"]["name"]["const"].as_str().unwrap();
                (name.to_owned(), entry)
            })
            .collect()
    }

    #[test]
    fn every_command_is_described_and_has_an_example() {
        let schema = command_schema();
        let described: BTreeSet<_> = entries(&schema).into_iter().map(|(name, _)| name).collect();
        let (_, examples) = command_examples().unwrap();
        let shown = examples.iter().map(|it| it.command.name().to_owned());
        let left_out = [
            "object.paste",
            "object.addSaved",
            "image.add",
            "image.setLook",
            "image.toPlane",
            "object.setTexture",
            "object.paint",
            "mesh.setTexture",
            "object.setSavedMaterial",
            "mesh.setSavedMaterial",
        ];
        let shown: BTreeSet<_> = shown.filter(|name| !left_out.contains(&&**name)).collect();
        assert_eq!(described, shown);
    }

    #[test]
    fn commands_and_their_parameters_say_what_they_mean() {
        let schema = command_schema();
        for (name, entry) in entries(&schema) {
            assert!(entry["description"].is_string(), "{name}");
            let params = &entry["properties"]["params"];
            assert_eq!(params["type"], "object", "{name}");
            // Commands like "mesh.fill" have none.
            for (field, about) in params["properties"].as_object().into_iter().flatten() {
                // A type of its own explains itself, and so does "visible".
                let is_clear = about["description"].is_string()
                    || about["$ref"].is_string()
                    || field == "visible";
                assert!(is_clear, "{name}: {field} has no comment");
            }
        }
    }

    #[test]
    fn ids_stay_references() {
        let schema = command_schema();
        let entry = |wanted| {
            let mut entries = entries(&schema).into_iter();
            let found = entries.rfind(|(name, _)| name == wanted);
            &found.unwrap().1["properties"]["params"]["properties"]
        };
        let object = "#/$defs/ObjectId";
        assert_eq!(entry("object.move")["objects"]["items"]["$ref"], object);
        assert_eq!(entry("object.setSize")["object"]["$ref"], object);
        assert_eq!(entry("group.rename")["group"]["$ref"], "#/$defs/GroupId");
    }
}
