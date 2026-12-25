//! Why something was refused, in a form from which a program can correct itself.

use polyfinch_core::CoreError;
use polyfinch_files::error::FileError;
use serde::Serialize;
use serde_json::{Map, Value};

/// Whatever it was about has not changed.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    /// Stable, e.g. `shape.sizeOutOfRange`.
    pub code: String,
    /// What is wrong and, where that is not obvious, what to do.
    pub problem: String,
    /// The numbers behind it, such as `min` and `max`.
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub values: Map<String, Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub did_you_mean: Vec<String>,
    #[serde(flatten)]
    pub place: Option<Box<Place>>,
}

/// Where in a list of steps it happened.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Place {
    /// Counted from 1.
    pub step: usize,
    pub command: String,
    /// A correct use of the same command, in a scene of its own.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub example: Value,
}

impl Problem {
    pub fn new(code: &str, problem: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            problem: problem.into(),
            values: Map::new(),
            did_you_mean: vec![],
            place: None,
        }
    }

    #[must_use]
    pub fn at(self, step: usize, command: &str, example: Value) -> Self {
        let command = command.to_owned();
        Self {
            place: Some(Box::new(Place {
                step,
                command,
                example,
            })),
            ..self
        }
    }
}

impl From<CoreError> for Problem {
    fn from(error: CoreError) -> Self {
        let report = error.report();
        let values = report.params.iter().filter_map(|(name, value)| {
            let value = serde_json::to_value(value).ok()?;
            Some(((*name).to_owned(), value))
        });
        Self {
            values: values.collect(),
            ..Self::new(report.code, error.to_string())
        }
    }
}

impl From<FileError> for Problem {
    fn from(error: FileError) -> Self {
        let code = serde_json::to_value(error.code).ok();
        let code = code.as_ref().and_then(Value::as_str);
        Self::new(code.unwrap_or("file.failed"), error.detail)
    }
}

impl From<serde_json::Error> for Problem {
    fn from(error: serde_json::Error) -> Self {
        Self::new("input.invalid", error.to_string())
    }
}
