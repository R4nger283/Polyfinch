//! Draws outlines with straight lines only, for whatever is described with curves.

use glam::DVec2;

use crate::edit::Outlines;

pub(crate) struct Pen {
    /// How far a curve may be away from its straight pieces.
    roughness: f64,
    outlines: Outlines,
}

impl Pen {
    pub fn new(roughness: f64) -> Self {
        Self {
            roughness,
            outlines: vec![],
        }
    }

    fn here(&self) -> DVec2 {
        let outline = self.outlines.last();
        outline
            .and_then(|it| it.last())
            .copied()
            .unwrap_or_default()
    }

    /// Begins the next outline.
    pub fn move_to(&mut self, to: DVec2) {
        self.outlines.push(vec![to]);
    }

    pub fn line_to(&mut self, to: DVec2) {
        if self.here() != to
            && let Some(outline) = self.outlines.last_mut()
        {
            outline.push(to);
        }
    }

    pub fn quad_to(&mut self, by: DVec2, to: DVec2) {
        let from = self.here();
        // The middle of a piece is away from it by this divided by the square of their number.
        let count = self.pieces((from - 2.0 * by + to).length() / 4.0);
        for step in 1..count {
            let at = f64::from(step) / f64::from(count);
            self.line_to(from.lerp(by, at).lerp(by.lerp(to, at), at));
        }
        self.line_to(to);
    }

    pub fn curve_to(&mut self, one: DVec2, two: DVec2, to: DVec2) {
        let from = self.here();
        let bends = [from - 2.0 * one + two, one - 2.0 * two + to];
        let count = self.pieces(bends[0].length().max(bends[1].length()) * 0.75);
        for step in 1..count {
            let at = f64::from(step) / f64::from(count);
            let [a, b, c] = [from.lerp(one, at), one.lerp(two, at), two.lerp(to, at)];
            self.line_to(a.lerp(b, at).lerp(b.lerp(c, at), at));
        }
        self.line_to(to);
    }

    fn pieces(&self, bend: f64) -> u32 {
        (bend / self.roughness).sqrt().ceil().max(1.0) as u32
    }

    /// All of them are closed. What has no area is left out.
    pub fn outlines(mut self) -> Outlines {
        for outline in &mut self.outlines {
            if outline.len() > 1 && outline.first() == outline.last() {
                outline.pop();
            }
        }
        self.outlines.retain(|outline| outline.len() > 2);
        self.outlines
    }
}

/// Twice as large as it is, positive if it runs counter-clockwise.
pub(crate) fn area(outline: &[DVec2]) -> f64 {
    let next = outline.iter().cycle().skip(1);
    outline.iter().zip(next).map(|(a, b)| a.perp_dot(*b)).sum()
}
