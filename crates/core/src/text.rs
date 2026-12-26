//! Words as a solid body. The mesh remembers what it was written from ([`MeshData::text`]), so the
//! words can be changed later; whatever else changes the mesh makes it a shape like any other.

use std::sync::Arc;

use glam::DVec2;
use serde::{Deserialize, Serialize};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

use crate::document::{Document, ObjectId};
use crate::edit::{Outlines, check_range, prism};
use crate::error::CoreError;
use crate::mesh::MeshData;
use crate::shapes::{SIZE_RANGE, ShapeError};

/// Inter, bold, with Latin, Greek and Cyrillic letters: see `fonts/README.md`.
const LETTERS: &[u8] = include_bytes!("../fonts/letters.ttf");

/// How the object is called, as a key of the texts of the window.
pub(crate) const NAME: &str = "shape.text";

/// So many letters in one text: the window writes them anew with every key, in less than 50 ms.
pub(crate) const MAX_LETTERS: usize = 250;

/// From line to line, as a part of the height of a capital letter.
const LINE: f64 = 1.65;

/// A curve may be so far away from its straight pieces, as a part of the height of a capital
/// letter: about 50 pieces around an O.
const ROUGHNESS: f64 = 0.002;

/// Words that lie on the ground as a solid body, to be read from above.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Text {
    /// 1 to 250 letters. A line break begins a new line.
    pub words: String,
    /// How high a capital letter is, in metres.
    pub size: f32,
    /// How thick the letters are, in metres.
    pub depth: f32,
    /// How several lines stand to each other.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<TextAlign>"))]
    pub align: TextAlign,
}

/// Where the lines of a text are flush.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

/// Other values for a text; what is not said stays as it is. Lengths are what is measured in the
/// scene, whatever the object was stretched to.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct TextChange<'a> {
    pub words: Option<&'a str>,
    pub size: Option<f32>,
    pub depth: Option<f32>,
    pub align: Option<TextAlign>,
}

impl Text {
    /// Refuses what could not be written; so every text that is stored can be.
    pub(crate) fn checked(self) -> Result<Self, CoreError> {
        let (min, max) = (*SIZE_RANGE.start(), *SIZE_RANGE.end());
        for size in [self.size, self.depth] {
            if !SIZE_RANGE.contains(&size) {
                return Err(ShapeError::SizeOutOfRange { size, min, max }.into());
            }
        }
        if self.words.chars().count() > MAX_LETTERS {
            return Err(CoreError::TextTooLong { max: MAX_LETTERS });
        }
        if self.words.trim().is_empty() {
            return Err(CoreError::TextEmpty);
        }
        Ok(self)
    }

    /// Its middle lies above the origin. From top to bottom that is the middle between the feet of
    /// the last line and the heads of the first, whichever letters there are: so a text keeps its
    /// place while someone writes.
    pub(crate) fn mesh(&self) -> Result<MeshData, CoreError> {
        let text = self.clone().checked()?;
        let face = Face::parse(LETTERS, 0).map_err(|_| CoreError::TextEmpty)?;
        let capital = f64::from(face.capital_height().unwrap_or(face.ascender()));
        let mut lines = vec![];
        for line in text.words.lines() {
            lines.push(Line::write(&face, line, capital * ROUGHNESS)?);
        }
        let step = capital * LINE;
        let down = step * (lines.len() - 1) as f64;
        let mut parts: Vec<Outlines> = vec![];
        for (number, line) in lines.into_iter().enumerate() {
            let left = match text.align {
                TextAlign::Left => 0.0,
                TextAlign::Center => -line.width / 2.0,
                TextAlign::Right => -line.width,
            };
            let up = (down - capital) / 2.0 - step * number as f64;
            let shift = DVec2::new(left, up);
            parts.extend(line.letters.into_iter().map(|letter| {
                let moved = |outline: Vec<DVec2>| outline.iter().map(|at| at + shift).collect();
                letter.into_iter().map(moved).collect()
            }));
        }
        let across = || parts.iter().flatten().flatten().map(|at| at.x);
        let (min, max) = (across().reduce(f64::min), across().reduce(f64::max));
        let (Some(min), Some(max)) = (min, max) else {
            return Err(CoreError::TextEmpty);
        };
        let scale = f64::from(text.size) / capital;
        for at in parts.iter_mut().flatten().flatten() {
            *at = (*at - DVec2::new(min.midpoint(max), 0.0)) * scale;
        }
        let mesh = prism(&parts, text.depth.into())?;
        check_range(&mesh)?;
        Ok(mesh.with_text(Some(Arc::new(text))))
    }
}

/// A line that has been written, in the units of the font. It begins at 0 and stands on 0.
struct Line {
    letters: Vec<Outlines>,
    width: f64,
}

impl Line {
    fn write(face: &Face, line: &str, roughness: f64) -> Result<Self, CoreError> {
        let mut letters = vec![];
        let mut width = 0.0;
        let mut before = None;
        for letter in line.chars() {
            let letter = if letter == '\t' { ' ' } else { letter };
            let glyph = face.glyph_index(letter);
            let glyph = glyph.ok_or(CoreError::LetterUnknown { letter })?;
            width += before.map_or(0.0, |before| nearer(face, before, glyph));
            let mut pen = Pen::new(roughness, DVec2::new(width, 0.0));
            face.outline_glyph(glyph, &mut pen);
            letters.extend(pen.letter());
            width += f64::from(face.glyph_hor_advance(glyph).unwrap_or(0));
            before = Some(glyph);
        }
        Ok(Self { letters, width })
    }
}

/// How much the second letter is moved after the first, as in "AV".
fn nearer(face: &Face, first: GlyphId, second: GlyphId) -> f64 {
    let tables = face.tables().kern.into_iter();
    let mut tables = tables.flat_map(|table| table.subtables);
    let found = tables.find_map(|table| table.glyphs_kerning(first, second));
    f64::from(found.unwrap_or(0))
}

/// Draws a letter with straight lines.
struct Pen {
    roughness: f64,
    origin: DVec2,
    outlines: Outlines,
}

impl Pen {
    fn new(roughness: f64, origin: DVec2) -> Self {
        Self {
            roughness,
            origin,
            outlines: vec![],
        }
    }

    fn place(&self, x: f32, y: f32) -> DVec2 {
        self.origin + DVec2::new(x.into(), y.into())
    }

    fn here(&self) -> DVec2 {
        let outline = self.outlines.last();
        *outline.and_then(|it| it.last()).unwrap_or(&self.origin)
    }

    fn go(&mut self, to: DVec2) {
        if self.here() != to
            && let Some(outline) = self.outlines.last_mut()
        {
            outline.push(to);
        }
    }

    /// `None` for a space.
    fn letter(mut self) -> Option<Outlines> {
        for outline in &mut self.outlines {
            if outline.len() > 1 && outline.first() == outline.last() {
                outline.pop();
            }
        }
        self.outlines.retain(|outline| outline.len() > 2);
        // Fonts go around letters the other way. The holes are smaller than what they are in.
        if self.outlines.iter().map(|it| area(it)).sum::<f64>() < 0.0 {
            self.outlines.iter_mut().for_each(|it| it.reverse());
        }
        (!self.outlines.is_empty()).then_some(self.outlines)
    }
}

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.outlines.push(vec![self.place(x, y)]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.go(self.place(x, y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let [from, by, to] = [self.here(), self.place(x1, y1), self.place(x, y)];
        // The middle of a piece is away from it by this divided by the square of their number.
        let bend = (from - 2.0 * by + to).length() / 4.0;
        let count = (bend / self.roughness).sqrt().ceil().max(1.0) as u32;
        for step in 1..=count {
            let at = f64::from(step) / f64::from(count);
            self.go(match step == count {
                true => to,
                false => from.lerp(by, at).lerp(by.lerp(to, at), at),
            });
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let from = self.here();
        let [one, two, to] = [(x1, y1), (x2, y2), (x, y)].map(|(x, y)| self.place(x, y));
        let bends = [from - 2.0 * one + two, one - 2.0 * two + to];
        let bend = bends[0].length().max(bends[1].length()) * 0.75;
        let count = (bend / self.roughness).sqrt().ceil().max(1.0) as u32;
        for step in 1..=count {
            let at = f64::from(step) / f64::from(count);
            let [a, b, c] = [from.lerp(one, at), one.lerp(two, at), two.lerp(to, at)];
            self.go(match step == count {
                true => to,
                false => a.lerp(b, at).lerp(b.lerp(c, at), at),
            });
        }
    }

    fn close(&mut self) {}
}

/// Twice as large as it is, positive if it runs counter-clockwise.
fn area(outline: &[DVec2]) -> f64 {
    let next = outline.iter().cycle().skip(1);
    outline.iter().zip(next).map(|(a, b)| a.perp_dot(*b)).sum()
}

/// Writes other words, or the same in another size. Everything that shares the shape changes too.
pub(crate) fn set_text(
    document: &mut Document,
    id: ObjectId,
    change: &TextChange,
) -> Result<(), CoreError> {
    let object = document.object(id)?;
    let (source, [_, high, deep]) = (object.mesh, object.transform.scale);
    let old = document.mesh(source)?.text().ok_or(CoreError::NotText)?;
    let own = |length: f32, scale: f32| length / scale.abs();
    let new = Text {
        words: change
            .words
            .map_or_else(|| old.words.clone(), str::to_owned),
        size: change.size.map_or(old.size, |size| own(size, high)),
        depth: change.depth.map_or(old.depth, |depth| own(depth, deep)),
        align: change.align.unwrap_or(old.align),
    };
    if new == **old {
        return Err(CoreError::NothingChanges);
    }
    let mesh = Arc::new(new.mesh()?);
    document.replace_mesh(source, mesh);
    // Perhaps a linked copy is open.
    if let Some(edited) = document.edit().map(|edit| edit.object)
        && document.object(edited)?.mesh == source
    {
        document.forget_elements(edited);
    }
    Ok(())
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;

/// The text of an object as it is measured in the scene.
pub(crate) fn text_of(document: &Document, id: ObjectId) -> Option<Text> {
    let object = document.object(id).ok()?;
    let [_, high, deep] = object.transform.scale;
    let text = document.mesh(object.mesh).ok()?.text()?;
    Some(Text {
        size: text.size * high.abs(),
        depth: text.depth * deep.abs(),
        ..Text::clone(text)
    })
}
