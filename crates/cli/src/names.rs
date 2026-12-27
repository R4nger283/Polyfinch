//! From names to ids. A name either means exactly one thing or gives an error that says what
//! else it could have been; nothing is guessed.

use std::collections::BTreeMap;

use polyfinch_core::{Document, GroupId, MaterialId, ObjectId};

use crate::problem::Problem;
use crate::texts::Texts;

/// How many names an error lists.
const SUGGESTIONS: usize = 8;

/// What everything in the scene is called at one moment.
#[derive(Default)]
pub struct Names {
    objects: BTreeMap<String, Vec<ObjectId>>,
    groups: BTreeMap<String, Vec<GroupId>>,
    /// Also those in groups inside the group.
    members: BTreeMap<GroupId, Vec<ObjectId>>,
    /// Never mistaken for the others: where a material is meant nothing else can be.
    materials: BTreeMap<String, Vec<MaterialId>>,
}

impl Names {
    pub fn of(document: &Document, texts: &Texts) -> Self {
        let mut names = Self::default();
        let mut parents = BTreeMap::new();
        for group in document.group_infos() {
            parents.insert(group.id, group.parent);
            let shown = texts.shown(&group.name);
            names.groups.entry(shown).or_default().push(group.id);
        }
        for (id, material) in document.materials() {
            let shown = texts.shown(&material.name);
            names.materials.entry(shown).or_default().push(id);
        }
        for id in document.object_ids() {
            let Ok(object) = document.object(id) else {
                continue;
            };
            let shown = texts.shown(&object.name);
            names.objects.entry(shown).or_default().push(id);
            let mut around = object.group;
            while let Some(group) = around {
                names.members.entry(group).or_default().push(id);
                around = parents.get(&group).copied().flatten();
            }
        }
        names
    }

    pub fn is_taken(&self, name: &str) -> bool {
        self.objects.contains_key(name) || self.groups.contains_key(name)
    }

    pub fn is_material(&self, name: &str) -> bool {
        self.materials.contains_key(name)
    }

    pub fn object(&self, name: &str) -> Result<ObjectId, Problem> {
        match self.objects.get(name).map(Vec::as_slice) {
            Some([id]) => Ok(*id),
            Some(ids) => Err(ambiguous(name, ids.iter().map(|id| id.0))),
            None if self.groups.contains_key(name) => {
                let text = format!("\"{name}\" is a group, but one single object is needed here.");
                Err(Problem {
                    did_you_mean: self.names_in(name),
                    ..Problem::new("name.isGroup", text)
                })
            }
            None => Err(unknown("object", name, self.in_scene())),
        }
    }

    pub fn group(&self, name: &str) -> Result<GroupId, Problem> {
        match self.groups.get(name).map(Vec::as_slice) {
            Some([id]) => Ok(*id),
            Some(ids) => Err(ambiguous(name, ids.iter().map(|id| id.0))),
            None => Err(unknown("group", name, self.in_scene())),
        }
    }

    pub fn material(&self, name: &str) -> Result<MaterialId, Problem> {
        match self.materials.get(name).map(Vec::as_slice) {
            Some([id]) => Ok(*id),
            Some(ids) => Err(ambiguous(name, ids.iter().map(|id| id.0))),
            None => Err(unknown("material", name, self.materials.keys())),
        }
    }

    /// One object, or everything in a group.
    pub fn objects(&self, name: &str) -> Result<Vec<ObjectId>, Problem> {
        match (self.objects.get(name), self.groups.get(name)) {
            (Some(objects), Some(groups)) => {
                let ids = objects.iter().map(|id| id.0);
                Err(ambiguous(name, ids.chain(groups.iter().map(|id| id.0))))
            }
            (None, Some(_)) => {
                let members = self.members.get(&self.group(name)?);
                Ok(members.cloned().unwrap_or_default())
            }
            (_, None) => Ok(vec![self.object(name)?]),
        }
    }

    /// The opposite direction, `None` for a name that could mean something else as well. Ids are
    /// unique over objects and groups.
    pub fn name_of(&self, id: u64) -> Option<&str> {
        let objects = self
            .objects
            .iter()
            .filter(|(name, ids)| ids[..] == [ObjectId(id)] && !self.groups.contains_key(*name));
        let groups = self
            .groups
            .iter()
            .filter(|(name, ids)| ids[..] == [GroupId(id)] && !self.objects.contains_key(*name));
        let names = objects
            .map(|(name, _)| name)
            .chain(groups.map(|(name, _)| name));
        names.map(String::as_str).next()
    }

    /// `None` if two materials show the same name.
    pub fn name_of_material(&self, id: u64) -> Option<&str> {
        let mut named = self.materials.iter();
        let found = named.find(|(_, ids)| ids[..] == [MaterialId(id)]);
        found.map(|(name, _)| name.as_str())
    }

    fn names_in(&self, group: &str) -> Vec<String> {
        let members = self.objects(group).unwrap_or_default();
        let named = self.objects.iter();
        named
            .filter(|(_, ids)| ids.iter().any(|id| members.contains(id)))
            .map(|(name, _)| name.clone())
            .take(SUGGESTIONS)
            .collect()
    }

    fn in_scene(&self) -> impl Iterator<Item = &String> {
        self.objects.keys().chain(self.groups.keys())
    }
}

fn unknown<'a>(kind: &str, name: &str, all: impl Iterator<Item = &'a String>) -> Problem {
    let text = format!("There is no {kind} called \"{name}\" in the scene.");
    Problem {
        did_you_mean: closest(name, all.map(String::as_str)),
        ..Problem::new("name.unknown", text)
    }
}

fn ambiguous(name: &str, ids: impl Iterator<Item = u64>) -> Problem {
    let ids: Vec<String> = ids.map(|id| id.to_string()).collect();
    let text = format!(
        "\"{name}\" means several things (ids {}). Use an id, or rename one of them.",
        ids.join(", ")
    );
    Problem::new("name.ambiguous", text)
}

/// The most similar names first. If none is similar, whatever there is.
pub fn closest<'a>(name: &str, all: impl Iterator<Item = &'a str>) -> Vec<String> {
    let wanted = name.to_lowercase();
    let mut rated: Vec<(usize, &str)> = all
        .map(|other| {
            let text = other.to_lowercase();
            let is_part = text.contains(&wanted) || wanted.contains(&text);
            let distance = if is_part { 1 } else { distance(&wanted, &text) };
            (distance, other)
        })
        .collect();
    rated.sort_unstable();
    let limit = (wanted.chars().count() / 3).max(2);
    let similar = rated.iter().take_while(|(rate, _)| *rate <= limit).count();
    let count = if similar > 0 {
        similar.min(3)
    } else {
        SUGGESTIONS
    };
    let best = rated.iter().take(count);
    best.map(|(_, name)| (*name).to_owned()).collect()
}

/// How many letters have to be changed, added or left out (Levenshtein).
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut corner = i;
        let mut left = i + 1;
        for (j, y) in b.iter().enumerate() {
            let above = row.get(j + 1).copied().unwrap_or(usize::MAX - 1);
            let best = (corner + usize::from(x != *y)).min(left + 1).min(above + 1);
            if let Some(cell) = row.get_mut(j) {
                *cell = left;
            }
            (corner, left) = (above, best);
        }
        if let Some(cell) = row.last_mut() {
            *cell = left;
        }
    }
    row.last().copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use polyfinch_core::{Session, command_examples};

    use super::*;
    use crate::texts::Language;

    fn names() -> Names {
        let (document, _) = command_examples().unwrap();
        Names::of(&document, &Texts::new(Language::English).unwrap())
    }

    #[test]
    fn distances_are_counted_in_letters() {
        for (a, b, expected) in [
            ("", "", 0),
            ("seat", "seat", 0),
            ("seat", "seats", 1),
            ("ayak", "yaka", 2),
            ("kitten", "sitting", 3),
            ("", "şey", 3),
        ] {
            assert_eq!(
                (distance(a, b), distance(b, a)),
                (expected, expected),
                "{a} {b}"
            );
        }
    }

    #[test]
    fn a_name_means_an_object_or_everything_in_a_group() {
        let names = names();
        let seat = names.object("Seat").unwrap();
        assert_eq!(names.objects("Seat").unwrap(), [seat]);
        let both = [seat, names.object("Back").unwrap()];
        assert_eq!(names.objects("Chair").unwrap(), both);
        assert!(names.group("Chair").is_ok());
        assert!(names.is_taken("Chair") && !names.is_taken("chair"));
    }

    #[test]
    fn wrong_names_lead_to_the_right_ones() {
        let names = names();
        let problem = names.object("seat ").unwrap_err();
        assert_eq!(
            (problem.code.as_str(), problem.did_you_mean),
            ("name.unknown", vec!["Seat".to_owned()])
        );
        let problem = names.object("Chair").unwrap_err();
        assert_eq!(
            (problem.code.as_str(), problem.did_you_mean.len()),
            ("name.isGroup", 2)
        );
        // Nothing similar: then everything there is.
        assert_eq!(names.objects("Zeppelin").unwrap_err().did_you_mean.len(), 6);
    }

    #[test]
    fn a_name_that_two_things_show_is_refused() {
        // The core cannot know that the default name is shown as "Cube" too.
        let mut document = Document::with_starting_cube().unwrap();
        let cube = document.object_ids().next().unwrap();
        let mut session = Session::new(document);
        let copy = serde_json::json!({ "name": "object.duplicate",
            "params": { "objects": [cube], "offset": [2, 0, 0], "linked": false } });
        session
            .execute(serde_json::from_value(copy).unwrap())
            .unwrap();
        let rename = serde_json::json!({ "name": "object.rename",
            "params": { "object": cube, "text": "Cube 2" } });
        session
            .execute(serde_json::from_value(rename).unwrap())
            .unwrap();
        document = session.document().clone();
        let names = Names::of(&document, &Texts::new(Language::English).unwrap());
        let problem = names.objects("Cube 2").unwrap_err();
        assert_eq!(problem.code, "name.ambiguous");
        assert!(problem.problem.contains(&cube.0.to_string()));
    }
}
