//! The tools of the MCP server. Their descriptions and schemas are the comments and types in
//! `workshop.rs`; here they only get a name.

use schemars::{JsonSchema, generate::SchemaSettings};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::catalog::simplify;
use crate::problem::Problem;
use crate::workshop::{Answer, Workshop};

type Call = Box<dyn Fn(&mut Workshop, Value) -> Result<Answer, Problem>>;

pub struct Tool {
    pub name: &'static str,
    /// As the protocol wants it.
    pub described: Value,
    call: Call,
}

/// What a tool may do to files and to the scene; clients use it to decide when to ask the user.
#[derive(Clone, Copy, PartialEq)]
enum Effect {
    Reads,
    /// Can be taken back, or refuses to replace what is not its own.
    Writes,
    /// Can lose something, though only if it is told to.
    Discards,
}

impl Tool {
    fn new<T: DeserializeOwned + JsonSchema + 'static>(
        name: &'static str,
        effect: Effect,
        call: fn(&mut Workshop, T) -> Result<Answer, Problem>,
    ) -> Self {
        let generator = SchemaSettings::draft2020_12()
            .with(|settings| settings.inline_subschemas = true)
            .into_generator();
        let mut schema = generator.into_root_schema_for::<T>().to_value();
        simplify(&mut schema);
        let mut about = Value::Null;
        if let Some(schema) = schema.as_object_mut() {
            about = schema.remove("description").unwrap_or_default();
            schema.remove("title");
            schema.remove("$schema");
        }
        Self {
            name,
            described: json!({
                "name": name,
                "description": about,
                "inputSchema": schema,
                "annotations": {
                    "readOnlyHint": effect == Effect::Reads,
                    "destructiveHint": effect == Effect::Discards,
                    "openWorldHint": false,
                },
            }),
            call: Box::new(move |workshop, input| call(workshop, serde_json::from_value(input)?)),
        }
    }

    pub fn call(&self, workshop: &mut Workshop, input: Value) -> Result<Answer, Problem> {
        (self.call)(workshop, input)
    }

    pub fn all() -> Vec<Self> {
        use Effect::{Discards, Reads, Writes};
        vec![
            Self::new("catalog", Reads, Workshop::catalog),
            Self::new("run", Writes, Workshop::run),
            Self::new("scene", Reads, Workshop::scene),
            Self::new("picture", Reads, Workshop::picture),
            Self::new("check", Reads, Workshop::check),
            Self::new("undo", Writes, Workshop::undo),
            Self::new("redo", Writes, Workshop::redo),
            Self::new("files", Reads, Workshop::files),
            Self::new("save", Discards, Workshop::save),
            Self::new("export", Discards, Workshop::export),
            Self::new("open", Discards, Workshop::open),
            Self::new("import", Writes, Workshop::import),
            Self::new("new", Discards, Workshop::begin_new),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_and_every_input_is_explained() {
        for tool in Tool::all() {
            let about = tool.described["description"].as_str().unwrap();
            assert!(about.len() > 20 && !about.contains('\n'), "{}", tool.name);
            let schema = &tool.described["inputSchema"];
            assert_eq!(schema["type"], "object", "{}", tool.name);
            assert_eq!(schema["additionalProperties"], false, "{}", tool.name);
            for (field, about) in schema["properties"].as_object().into_iter().flatten() {
                assert!(about["description"].is_string(), "{}: {field}", tool.name);
            }
            // Nothing in it may point to a place that is not there.
            assert!(!schema.to_string().contains("$ref"), "{}", tool.name);
        }
    }
}
