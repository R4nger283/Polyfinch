//! The subjects of the catalogue. All commands together are longer than what an AI program reads
//! at once, so it first gets an overview and then asks for the subjects that its work needs.
//!
//! This table is the only place that knows them. A new command belongs to the subject that has
//! the beginning of its name, such as `mesh.`; it only has to be added here if it fits better
//! into another one.

pub struct Subject {
    /// One word, by which it is asked for.
    pub name: &'static str,
    /// What it is good for. It has to be enough to decide whether to ask for it.
    pub about: &'static str,
    /// Names of commands. One that ends in a dot stands for all commands that begin like this and
    /// are not listed anywhere.
    commands: &'static [&'static str],
}

pub const SUBJECTS: [Subject; 9] = [
    Subject {
        name: "objects",
        about: "Whole objects: add ready-made shapes, words in thick letters and bodies out of a drawn outline (a star, a gable, a vase), give them exact sizes, places and turns, copy, name, hide and delete them. Enough for models out of simple shapes, such as furniture.",
        commands: &["object.", "text.", "outline.", "selection."],
    },
    Subject {
        name: "arranging",
        about: "Several objects together: put them on the ground or on a face of another object, line them up, space them evenly, group them, attach one to another.",
        commands: &[
            "object.dropToGround",
            "object.placeOn",
            "object.align",
            "object.distribute",
            "object.attach",
            "object.detach",
            "group.",
        ],
    },
    Subject {
        name: "geometry",
        about: "What an object is made of, as a whole: build it from points and faces, join several into one, cut holes with other objects, move its origin, make its surface look smooth or flat.",
        commands: &[
            "object.import",
            "object.join",
            "object.combine",
            "object.setHole",
            "object.setOrigin",
            "object.applyTransform",
            "object.makeUnique",
            "object.setSmooth",
            "object.smoothByAngle",
            "object.refine",
            "object.repair",
        ],
    },
    Subject {
        name: "materials",
        about: "Colours and materials: paint whole objects or the selected faces, in any colour, as metal, glass or a lamp, or with a ready pattern like brick or wood; lay a surface out flat for a picture; give materials names and change them everywhere at once.",
        commands: &[
            "material.",
            "object.setMaterial",
            "mesh.setMaterial",
            "object.unwrap",
            "object.packPlaces",
            "mesh.setSeam",
            "mesh.transformPlaces",
        ],
    },
    Subject {
        name: "effects",
        about: "Effects on whole objects that never change their geometry and can be adjusted or removed at any time: a mirror image of one side. Better than doing the same by hand.",
        commands: &["modifier."],
    },
    Subject {
        name: "selecting",
        about: "Begin and end editing one object, and choose its points, edges or faces. Every command that begins with mesh. needs this first.",
        commands: &["edit."],
    },
    Subject {
        name: "shaping",
        about: "Change the form with the selected parts: pull faces out, make hollows, move, turn, stretch, round off edges, make both sides equal.",
        commands: &["mesh."],
    },
    Subject {
        name: "cutting",
        about: "Divide faces and edges: cuts all around, along a plane or a path, finer grids, and parts that come loose or become an object of their own.",
        commands: &[
            "mesh.subdivide",
            "mesh.cutLoop",
            "mesh.bisect",
            "mesh.knife",
            "mesh.split",
            "mesh.separate",
        ],
    },
    Subject {
        name: "cleaning",
        about: "Remove selected parts, merge points, close gaps and holes, repair faces that are inside out, simplify, smooth or flat look of single faces, sharp and round edges.",
        commands: &[
            "mesh.delete",
            "mesh.dissolve",
            "mesh.dissolveFlat",
            "mesh.deleteLoose",
            "mesh.merge",
            "mesh.mergeNear",
            "mesh.fill",
            "mesh.closeHoles",
            "mesh.triangulate",
            "mesh.joinTriangles",
            "mesh.flip",
            "mesh.fixFacing",
            "mesh.setSmooth",
            "mesh.markSharp",
        ],
    },
];

impl Subject {
    pub fn named(name: &str) -> Option<&'static Self> {
        SUBJECTS.iter().find(|subject| subject.name == name)
    }

    /// `None` only if a new kind of command was forgotten; a test sees to that.
    pub fn of(command: &str) -> Option<&'static Self> {
        let with = |name: &str| SUBJECTS.iter().find(|it| it.commands.contains(&name));
        with(command).or_else(|| with(command.split_inclusive('.').next()?))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use polyfinch_core::command_schema;

    use super::*;

    fn commands() -> Vec<String> {
        let schema = command_schema();
        let entries = schema["oneOf"].as_array().unwrap().iter();
        let names = entries.map(|entry| entry["properties"]["name"]["const"].as_str().unwrap());
        names.map(str::to_owned).collect()
    }

    #[test]
    fn every_command_has_a_subject() {
        for command in commands() {
            assert!(
                Subject::of(&command).is_some(),
                "{command} has no subject, so the overview of the catalogue does not show it. \
                 Add its name, or the beginning of it up to the dot, to the subject where it \
                 belongs in SUBJECTS (crates/cli/src/subjects.rs)."
            );
        }
    }

    #[test]
    fn the_table_has_nothing_twice_and_nothing_that_is_gone() {
        let commands = commands();
        let mut seen = BTreeSet::new();
        for subject in &SUBJECTS {
            assert!(!subject.name.contains('.') && seen.insert(subject.name));
            for listed in subject.commands {
                assert!(seen.insert(listed), "{listed} is in the table twice");
                let is_there = match listed.ends_with('.') {
                    true => commands.iter().any(|command| command.starts_with(listed)),
                    false => commands.iter().any(|command| command == listed),
                };
                assert!(
                    is_there,
                    "{listed} is in SUBJECTS, but there is no such command"
                );
            }
            let mut of_all = commands.iter().filter_map(|command| Subject::of(command));
            assert!(of_all.any(|it| it.name == subject.name), "{}", subject.name);
        }
    }

    #[test]
    fn a_listed_name_goes_before_the_beginning_of_the_name() {
        let subject = |command| Subject::of(command).map(|subject| subject.name);
        assert_eq!(subject("mesh.extrude"), Some("shaping"));
        assert_eq!(subject("mesh.knife"), Some("cutting"));
        assert_eq!(subject("mesh.somethingNew"), Some("shaping"));
        assert_eq!(subject("group.create"), Some("arranging"));
        assert_eq!(subject("somethingNew.add"), None);
    }
}
