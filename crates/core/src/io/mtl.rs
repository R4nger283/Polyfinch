//! MTL: the materials of an OBJ file, as a text of its own that lies next to it.
//!
//! Lines: `newmtl name` begins a material, `Kd r g b` is its colour, `d` how solid it is (`Tr` the
//! opposite), `Ns` how sharp a highlight is, `Ke` its glow. `Pr` and `Pm` are roughness and
//! metal; not every program knows these two.
//!
//! Nobody ever said what the numbers of a colour mean. Most programs show them as they are;
//! Blender counts light. So a file by Blender is read in its way and any other as it shows.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write};

use super::draft::{Draft, MAX_MATERIALS};
use super::finish::{Finish, from_light, from_shown, glow, sent_out, to_light, within};
use super::obj::safe_name;
use super::problem::Loss;
use super::{Companion, Model};
use crate::material::MaterialLook;

/// With the dot.
const ENDING: &str = ".mtl";

// ---------------------------------------------------------------------------------- writing

/// The file for a model with this name.
pub(super) fn write(model: &Model, name: &str) -> Companion {
    let mut text = String::from("# Made with Polyfinch\n");
    for (finish, name) in model.finishes.iter().zip(names_of(&model.finishes)) {
        // Writing into a `String` cannot fail.
        let _ = write_finish(&mut text, finish, &name);
    }
    Companion {
        name: file_name(name),
        text,
    }
}

/// Many programs stop at the first space of a name.
pub(super) fn file_name(name: &str) -> String {
    let is_unsafe =
        |letter: char| matches!(letter, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|');
    format!("{}{ENDING}", safe_name(name).replace(is_unsafe, "_"))
}

/// What the materials are called in both files.
pub(super) fn names_of(finishes: &[Finish]) -> Vec<String> {
    let mut taken = BTreeSet::new();
    let name = |finish: &Finish| {
        let name = safe_name(&finish.name);
        let mut free = name.clone();
        let mut number = 2;
        while !taken.insert(free.clone()) {
            free = format!("{name}_{number}");
            number += 1;
        }
        free
    };
    finishes.iter().map(name).collect()
}

fn write_finish(text: &mut String, finish: &Finish, name: &str) -> fmt::Result {
    let look = finish.look.unwrap_or(MaterialLook {
        color: finish.color(),
        roughness: 0.9,
        ..MaterialLook::default()
    });
    writeln!(text, "newmtl {name}")?;
    let [red, green, blue] = look.color.0.map(|value| short(f64::from(value) / 255.0));
    writeln!(text, "Kd {red} {green} {blue}")?;
    // Light that is brighter than the screen has no place in these numbers, but its hue has.
    if look.glow > 0.0 {
        let light = sent_out(&look);
        let most = light.into_iter().fold(1.0, f64::max);
        let light = light.map(|part| part / most);
        let [red, green, blue] = from_light(light).0;
        let [red, green, blue] = [red, green, blue].map(|value| short(f64::from(value) / 255.0));
        writeln!(text, "Ke {red} {green} {blue}")?;
    }
    writeln!(text, "Ns {}", short(sharpness(look.roughness)))?;
    writeln!(text, "d {}", short(1.0 - f64::from(look.transparency)))?;
    writeln!(text, "Pr {}", short(look.roughness.into()))?;
    writeln!(text, "Pm {}", short(look.metallic.into()))
}

/// Four digits are finer than any screen.
fn short(value: f64) -> f64 {
    (value * 1e4).round() / 1e4
}

/// The largest that programs expect.
const SHARPEST: f64 = 1000.0;

/// The exponent of a highlight as wide as roughness makes it. Walter and others, "Microfacet
/// Models for Refraction through Rough Surfaces", 2007.
fn sharpness(roughness: f32) -> f64 {
    let spread = f64::from(roughness).powi(4);
    within(2.0 / spread - 2.0, SHARPEST)
}

fn roughness(sharpness: f64) -> f64 {
    (2.0 / (within(sharpness, SHARPEST) + 2.0)).powf(0.25)
}

// ---------------------------------------------------------------------------------- reading

/// Files with more of them are not made for people.
const MOST_FILES: usize = 20;

/// The files that an OBJ mentions, each once. One line may name several.
pub(super) fn names(bytes: &[u8]) -> Vec<String> {
    let mut names: Vec<String> = vec![];
    for line in bytes.split(|&byte| byte == b'\n') {
        let Some(rest) = line.trim_ascii_start().strip_prefix(b"mtllib") else {
            continue;
        };
        let mut name = String::new();
        for word in String::from_utf8_lossy(rest).split_ascii_whitespace() {
            if !name.is_empty() {
                name.push(' ');
            }
            name.push_str(word);
            if !has_ending(word) {
                continue;
            }
            // Only the last part of a path: the file is looked for next to the model and nowhere
            // else.
            let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
            let is_possible = last.len() > ENDING.len()
                && !last.contains(|it: char| it == ':' || it.is_control());
            if is_possible && !names.iter().any(|known| known == last) {
                names.push(last.to_owned());
            }
            name.clear();
            if names.len() == MOST_FILES {
                return names;
            }
        }
    }
    names
}

fn has_ending(word: &str) -> bool {
    let start = word.len().checked_sub(ENDING.len());
    let ending = start.and_then(|start| word.get(start..));
    ending.is_some_and(|ending| ending.eq_ignore_ascii_case(ENDING))
}

/// A material as the lines give it.
struct Entry {
    look: MaterialLook,
    /// How much light it sends out.
    light: [f64; 3],
    /// What an unlit place looks like. Blender puts there how much of a metal it is.
    unlit: f64,
    /// Whether the file says the roughness itself, which counts more than the highlight.
    has_roughness: bool,
    has_picture: bool,
}

impl Default for Entry {
    fn default() -> Self {
        Self {
            look: MaterialLook::default(),
            light: [0.0; 3],
            unlit: 0.0,
            has_roughness: false,
            has_picture: false,
        }
    }
}

impl Entry {
    fn into_look(self) -> MaterialLook {
        let (glow, glow_color) = glow(self.light, self.look.color);
        MaterialLook {
            glow,
            glow_color,
            ..self.look
        }
    }
}

/// The materials in these texts by their names. Lines that make no sense are passed over: the
/// shape is what matters, and it is in the other file.
pub(super) struct Library {
    looks: BTreeMap<String, Entry>,
}

impl Library {
    pub fn read(texts: &[String]) -> Self {
        let mut looks = BTreeMap::new();
        for text in texts {
            read_text(text, &mut looks);
        }
        Self { looks }
    }

    /// The number that a material gets in the draft, the first time that a face has it. `None` if
    /// it is plain or there is none with this name.
    pub fn take(&mut self, name: &str, draft: &mut Draft) -> Option<u32> {
        if name == safe_name(super::finish::PLAIN_MATERIAL) {
            return None;
        }
        let Some(entry) = self.looks.remove(name) else {
            draft.lose(Loss::Materials, 1);
            return None;
        };
        draft.lose(Loss::Textures, entry.has_picture.into());
        draft.add_material(name, entry.into_look())
    }
}

fn read_text(text: &str, looks: &mut BTreeMap<String, Entry>) {
    // Both of its exporters begin like this.
    let text = text.trim_start_matches('\u{feff}');
    let is_blender = text.trim_start().starts_with("# Blender");
    let mut entry: Option<&mut Entry> = None;
    for line in text.lines() {
        let mut words = line
            .split_whitespace()
            .take_while(|word| !word.starts_with('#'));
        let keyword = words.next().unwrap_or_default();
        if keyword == "newmtl" {
            let name = line.trim_start().strip_prefix(keyword).unwrap_or_default();
            // More than can be used would only fill the memory.
            entry = match looks.len() < 10 * MAX_MATERIALS {
                true => Some(looks.entry(name.trim().to_owned()).or_default()),
                false => None,
            };
            continue;
        }
        let Some(entry) = entry.as_deref_mut() else {
            continue;
        };
        let number = |word: &str| word.parse().ok().filter(|number: &f64| number.is_finite());
        let mut numbers = words.map_while(number);
        let first = numbers.next();
        // One number alone stands for all three.
        let mut color = || {
            let red = first?;
            let green = numbers.next().unwrap_or(red);
            Some([red, green, numbers.next().unwrap_or(red)])
        };
        match (keyword, first) {
            ("Kd", _) => {
                if let Some(color) = color() {
                    entry.look.color = match is_blender {
                        true => from_light(color),
                        false => from_shown(color),
                    };
                }
            }
            ("Ke", _) => {
                if let Some(color) = color() {
                    entry.light = match is_blender {
                        true => color,
                        false => to_light(from_shown(color)),
                    };
                }
            }
            ("d", Some(value)) => entry.look.transparency = 1.0 - within(value, 1.0) as f32,
            ("Tr", Some(value)) => entry.look.transparency = within(value, 1.0) as f32,
            ("Ns", Some(value)) if !entry.has_roughness => {
                entry.look.roughness = match is_blender {
                    // As it writes them.
                    true => 1.0 - (within(value, SHARPEST) / SHARPEST).sqrt(),
                    false => roughness(value),
                } as f32;
            }
            ("Pr", Some(value)) => {
                entry.has_roughness = true;
                entry.look.roughness = within(value, 1.0) as f32;
            }
            ("Pm", Some(value)) => entry.look.metallic = within(value, 1.0) as f32,
            // Of Blender only: others write these three for everything.
            ("Tf", Some(value)) if is_blender => {
                entry.look.transparency = within(value, 1.0) as f32;
            }
            ("Ka", Some(value)) => entry.unlit = value,
            ("illum", Some(3.0)) if is_blender => {
                entry.look.metallic = within(entry.unlit, 1.0) as f32;
            }
            _ if keyword.starts_with("map_") => entry.has_picture = true,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::Color;

    fn look(text: &str) -> MaterialLook {
        let mut looks = BTreeMap::new();
        read_text(text, &mut looks);
        looks.remove("a").unwrap().into_look()
    }

    #[test]
    fn only_names_of_files_next_to_it_come_out() {
        let names = |text: &str| names(text.as_bytes());
        assert_eq!(names("# a\nmtllib Masa.mtl\nv 0 0 0\r\n"), ["Masa.mtl"]);
        assert_eq!(
            names("mtllib Ay\u{15f}e masa 2.mtl b.MTL\r\n  mtllib b.MTL"),
            ["Ay\u{15f}e masa 2.mtl", "b.MTL"]
        );
        assert_eq!(
            names("mtllib ../../gizli/x.mtl\nmtllib C:\\a\\y.mtl"),
            ["x.mtl", "y.mtl"]
        );
        for text in [
            "",
            "mtllib",
            "mtllib a.txt",
            "mtllib .mtl",
            "mtllib c:x.mtl",
            "mtllib a/.mtl",
        ] {
            assert!(names(text).is_empty(), "{text}");
        }
        let many: String = (0..100).map(|n| format!("mtllib {n}.mtl\n")).collect();
        assert_eq!(names(&many).len(), MOST_FILES);
    }

    #[test]
    fn numbers_mean_what_the_program_meant() {
        let grey = "newmtl a\nKd 0.5 0.5 0.5\nNs 250\nKe 0 0 0\nd 0.25\n";
        let shown = look(grey);
        assert_eq!(shown.color, Color([128; 3]));
        assert_eq!((shown.transparency, shown.glow), (0.75, 0.0));
        assert!((shown.roughness - 0.2985).abs() < 1e-3);
        // The same light is much brighter on the screen.
        let blender = look(&format!("# Blender 4.5.0 MTL File: 'None'\n{grey}"));
        assert_eq!(blender.color, Color([188; 3]));
        assert!((blender.roughness - 0.5).abs() < 1e-6);
        // What says the roughness itself wins, wherever it stands.
        for text in ["newmtl a\nPr 0.7\nNs 900", "newmtl a\nNs 900\nPr 0.7"] {
            assert_eq!(look(text).roughness, 0.7);
        }
        assert_eq!(look("newmtl a\nTr 0.4").transparency, 0.4);
        assert_eq!(look("newmtl a\nKd 1").color, Color([255; 3]));
    }

    #[test]
    fn blender_says_metal_and_glass_in_its_own_way() {
        let lines = "newmtl a\nKa 0.3 0.3 0.3\nd 1\nillum 3\nTf 0.8 0.8 0.8";
        let blender = look(&format!("# Blender 4.5.0\n{lines}"));
        assert_eq!((blender.metallic, blender.transparency), (0.3, 0.8));
        // Elsewhere these lines are there for every material.
        let other = look(lines);
        assert_eq!((other.metallic, other.transparency), (0.0, 0.0));
    }

    #[test]
    fn a_bright_glow_keeps_its_hue() {
        let finish = Finish {
            name: "a".into(),
            look: Some(MaterialLook {
                color: Color([255, 224, 138]),
                glow: 4.0,
                ..MaterialLook::default()
            }),
        };
        let mut text = String::new();
        write_finish(&mut text, &finish, "a").unwrap();
        let back = look(&text);
        assert_eq!((back.glow, back.glow_color), (1.0, None));
        assert_eq!(back.color, Color([255, 224, 138]));
    }

    #[test]
    fn nonsense_leaves_the_usual_look() {
        for text in [
            "newmtl a",
            "Kd 1 0 0\nnewmtl a\nKd\nKd x y z\nNs\nd ?\nillum 2\nmap_Kd",
        ] {
            assert_eq!(look(text), MaterialLook::default(), "{text}");
        }
        for value in ["nan", "inf", "-inf", "1e300", "-5"] {
            let lines = ["Kd", "Ke", "Ns", "d", "Tr", "Pr", "Pm"];
            let lines = lines.map(|word| format!("{word} {value} {value} {value}\n"));
            let look = look(&format!("newmtl a\n{}", lines.concat()));
            look.checked().unwrap();
        }
    }

    #[test]
    fn highlights_are_as_sharp_again() {
        for part in 3..=10 {
            let rough = part as f32 / 10.0;
            let again = roughness(sharpness(rough));
            assert!((again - f64::from(rough)).abs() < 1e-6, "{rough} {again}");
        }
        assert_eq!(sharpness(0.0), SHARPEST);
        assert_eq!(sharpness(1.0), 0.0);
    }
}
