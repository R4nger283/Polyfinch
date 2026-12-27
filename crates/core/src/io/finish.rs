//! Materials on their way into a file and out of one: every format takes them from the same list,
//! and all of them mix colours in the same way.
//!
//! A colour here is what the screen shows (sRGB). glTF, and what Blender writes, count light
//! instead: there half the number is half the light, which looks much brighter than half grey.

use std::collections::{BTreeMap, BTreeSet};

use crate::document::Document;
use crate::error::CoreError;
use crate::material::{Color, MATERIAL_NAME, Material, MaterialId, MaterialLook, Palette};
use crate::mesh::MeshData;

/// The look of the viewer. Without a material, programs would show dark metal. Files with this
/// name do not lose anything when they are imported again.
pub(super) const PLAIN_MATERIAL: &str = "Polyfinch plain";

/// The colour that goes with it.
pub(super) const PLAIN_COLOR: Color = Color([200, 205, 214]);

/// What a surface in the file looks like.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Finish {
    /// No two in a file have the same one.
    pub name: String,
    /// `None` is plain.
    pub look: Option<MaterialLook>,
}

impl Finish {
    pub fn color(&self) -> Color {
        self.look.map_or(PLAIN_COLOR, |look| look.color)
    }

    pub fn transparency(&self) -> f32 {
        self.look.map_or(0.0, |look| look.transparency)
    }
}

/// All that an export needs, each once and in the order in which the objects show them.
#[derive(Default)]
pub(super) struct Finishes {
    pub list: Vec<Finish>,
    numbers: BTreeMap<Option<MaterialId>, usize>,
    names: BTreeSet<String>,
}

impl Finishes {
    /// Answers which one each slot of the mesh has. Slots without a face have the first.
    pub fn of(
        &mut self,
        document: &Document,
        palette: &Palette,
        mesh: &MeshData,
    ) -> Result<Vec<usize>, CoreError> {
        let mut is_used = vec![false; mesh.slot_count()];
        for face in 0..mesh.face_count() {
            if let Some(is_used) = is_used.get_mut(usize::from(mesh.slot(face))) {
                *is_used = true;
            }
        }
        let number = |(slot, is_used)| match is_used {
            true => self.number(document, palette.material(slot)),
            false => Ok(0),
        };
        (0..).zip(is_used).map(number).collect()
    }

    fn number(
        &mut self,
        document: &Document,
        material: Option<MaterialId>,
    ) -> Result<usize, CoreError> {
        if let Some(&known) = self.numbers.get(&material) {
            return Ok(known);
        }
        let found = material.map(|id| document.material(id)).transpose()?;
        let name = found.map_or(PLAIN_MATERIAL.to_owned(), |material| name_of(material));
        let name = self.free_name(name);
        self.list.push(Finish {
            name,
            look: found.map(|material| material.look),
        });
        self.numbers.insert(material, self.list.len() - 1);
        Ok(self.list.len() - 1)
    }

    fn free_name(&mut self, name: String) -> String {
        let mut free = name.clone();
        let mut number = 2;
        while !self.names.insert(free.clone()) {
            free = format!("{name} {number}");
            number += 1;
        }
        free
    }
}

/// One without a name is called after its colour: the default name depends on the language.
fn name_of(material: &Material) -> String {
    match &material.name.custom {
        Some(name) if material.name.number > 1 => format!("{name} {}", material.name.number),
        Some(name) => name.clone(),
        None => material.look.color.to_string(),
    }
}

/// Whether a name only says the colour, as [`name_of`] writes it: then it is no name. Programs may
/// have replaced the `#` or added a number.
pub(super) fn is_only_a_color(name: &str) -> bool {
    let Some(rest) = name.strip_prefix(['#', '_']) else {
        return false;
    };
    let digits = rest.bytes().take_while(u8::is_ascii_hexdigit).count();
    let number = |rest: &str| {
        let number = rest.strip_prefix([' ', '_', '.']);
        number.is_some_and(|it| !it.is_empty() && it.bytes().all(|byte| byte.is_ascii_digit()))
    };
    match rest.split_at_checked(6) {
        Some((_, rest)) if digits == 6 => rest.is_empty() || number(rest),
        _ => false,
    }
}

/// A material that did not come from a document.
pub(crate) fn new_material(name: Option<String>, look: MaterialLook) -> Material {
    Material {
        name: crate::document::ObjectName::new(MATERIAL_NAME, name),
        look,
    }
}

// ---------------------------------------------------------------------------------- colours

/// How much light a colour is, each part from 0 to 1.
pub(super) fn to_light(color: Color) -> [f64; 3] {
    color.0.map(|value| {
        let value = f64::from(value) / 255.0;
        let light = match value <= 0.04045 {
            true => value / 12.92,
            false => ((value + 0.055) / 1.055).powf(2.4),
        };
        // Enough to find the same colour again, and the last digits depend on the computer.
        (light * 1e6).round() / 1e6
    })
}

/// Whatever is no number counts as none, and too much as white.
pub(super) fn from_light(light: [f64; 3]) -> Color {
    Color(light.map(|light| {
        let light = within(light, 1.0);
        let value = match light <= 0.003_130_8 {
            true => light * 12.92,
            false => 1.055 * light.powf(1.0 / 2.4) - 0.055,
        };
        (value * 255.0).round() as u8
    }))
}

/// From numbers between 0 and 1 that stand for what the screen shows.
pub(super) fn from_shown(parts: [f64; 3]) -> Color {
    Color(parts.map(|part| (within(part, 1.0) * 255.0).round() as u8))
}

/// Between 0 and `most`; 0 for what is no number.
pub(super) fn within(value: f64, most: f64) -> f64 {
    // `max` passes over NaN.
    value.max(0.0).min(most)
}

/// The brightest that a material can shine.
const MAX_GLOW: f64 = 100.0;

/// Splits the light that a surface sends out into how bright it is and in which colour, if that is
/// not its own.
pub(super) fn glow(light: [f64; 3], own: Color) -> (f32, Option<Color>) {
    let light = light.map(|part| within(part, MAX_GLOW));
    let most = |light: [f64; 3]| light.into_iter().fold(0.0, f64::max);
    if most(light) < 1e-4 {
        return (0.0, None);
    }
    let own = to_light(own);
    if most(own) > 0.0 {
        let strength = most(light) / most(own);
        let is_own = |(sent, own): (f64, f64)| (sent - own * strength).abs() <= 0.004 * most(light);
        // A little more comes from rounding.
        if strength <= 1.001 * MAX_GLOW && light.into_iter().zip(own).all(is_own) {
            return (strength.min(MAX_GLOW) as f32, None);
        }
    }
    let strength = most(light);
    let color = from_light(light.map(|part| part / strength));
    (strength as f32, Some(color))
}

/// The other way round.
pub(super) fn sent_out(look: &MaterialLook) -> [f64; 3] {
    let light = to_light(look.glow_color.unwrap_or(look.color));
    light.map(|part| part * f64::from(look.glow))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_is_found_again() {
        for value in 0..=255 {
            let color = Color([value, 255 - value, value / 2]);
            assert_eq!(from_light(to_light(color)), color);
            let shown = color.0.map(|part| f64::from(part) / 255.0);
            assert_eq!(from_shown(shown), color);
        }
        // Grey in the middle of the screen's numbers is a fifth of the light.
        assert!((to_light(Color([128; 3]))[0] - 0.2159).abs() < 1e-4);
        assert_eq!(PLAIN_COLOR, from_light([0.58, 0.61, 0.67]));
        assert_eq!(
            from_light([f64::NAN, f64::INFINITY, -3.0]),
            Color([0, 255, 0])
        );
    }

    #[test]
    fn a_glow_keeps_its_light() {
        let look = |color: [u8; 3], glow: f32, glow_color: Option<[u8; 3]>| MaterialLook {
            color: Color(color),
            glow,
            glow_color: glow_color.map(Color),
            ..MaterialLook::default()
        };
        for look in [
            look([200, 40, 10], 1.0, None),
            look([200, 40, 10], 0.25, None),
            look([12, 12, 12], 100.0, None),
            look([0, 0, 0], 3.0, Some([90, 200, 255])),
            look([255, 0, 0], 40.0, Some([10, 200, 10])),
        ] {
            let light = sent_out(&look);
            let (strength, color) = glow(light, look.color);
            let again = MaterialLook {
                glow: strength,
                glow_color: color,
                ..look
            };
            assert_eq!(color.is_none(), look.glow_color.is_none(), "{look:?}");
            let most = light.into_iter().fold(0.0, f64::max);
            for (light, again) in light.into_iter().zip(sent_out(&again)) {
                assert!((light - again).abs() < 0.01 * most, "{look:?} {again}");
            }
        }
        assert_eq!(glow([0.0; 3], Color([255; 3])), (0.0, None));
        assert_eq!(glow([f64::NAN; 3], Color([0; 3])), (0.0, None));
        let (strength, color) = glow([1e300, 0.0, 0.0], Color([0; 3]));
        assert_eq!((strength, color), (100.0, Some(Color([255, 0, 0]))));
    }

    #[test]
    fn a_name_that_only_says_the_colour_is_no_name() {
        for name in [
            "#4f8fd9",
            "_4f8fd9",
            "#4F8FD9 2",
            "_4f8fd9_12",
            "#4f8fd9.001",
        ] {
            assert!(is_only_a_color(name), "{name}");
        }
        for name in [
            "",
            "#",
            "#4f8fd",
            "#4f8fd90",
            "4f8fd9",
            "#4f8fd9 ",
            "#4f8fd9 a",
            "#4f8fdğ",
            "Kırmızı",
        ] {
            assert!(!is_only_a_color(name), "{name}");
        }
    }
}
