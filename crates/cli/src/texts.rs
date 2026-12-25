//! Default names, such as "Cube". They come from the texts of the window, so that a program and
//! a person who look at the same scene read the same names.

use polyfinch_core::ObjectName;
use serde_json::Value;

use crate::problem::Problem;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    English,
    Turkish,
}

impl Language {
    pub fn named(code: &str) -> Option<Self> {
        match code {
            "en" => Some(Self::English),
            "tr" => Some(Self::Turkish),
            _ => None,
        }
    }

    fn texts(self) -> &'static str {
        match self {
            Self::English => include_str!("../../../src/ui/i18n/locales/en.json"),
            Self::Turkish => include_str!("../../../src/ui/i18n/locales/tr.json"),
        }
    }
}

pub struct Texts(Value);

impl Texts {
    pub fn new(language: Language) -> Result<Self, Problem> {
        Ok(Self(serde_json::from_str(language.texts())?))
    }

    /// `key` is like `shape.cube`.
    pub fn get(&self, key: &str) -> Option<&str> {
        let text = key
            .split('.')
            .try_fold(&self.0, |texts, part| texts.get(part));
        text?.as_str()
    }

    /// The same rule as in `src/ui/scene/objectName.ts`.
    pub fn shown(&self, name: &ObjectName) -> String {
        let text = match &name.custom {
            Some(custom) => custom,
            None => self.get(&name.key).unwrap_or(&name.key),
        };
        match name.number {
            0 | 1 => text.to_owned(),
            number => format!("{text} {number}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_names_are_those_of_the_window() {
        let name = |number| ObjectName {
            key: "shape.cube".into(),
            custom: None,
            number,
        };
        for (code, expected) in [("en", ["Cube", "Cube 2"]), ("tr", ["Küp", "Küp 2"])] {
            let texts = Texts::new(Language::named(code).unwrap()).unwrap();
            assert_eq!([texts.shown(&name(1)), texts.shown(&name(2))], expected);
            for key in ["object.unnamed", "object.group", "shape.torus"] {
                assert!(texts.get(key).is_some(), "{code}: {key}");
            }
        }
        assert_eq!(Language::named("de"), None);
    }
}
