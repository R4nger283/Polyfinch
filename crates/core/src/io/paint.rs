//! Paint on its way into a file and out of one. Files know nothing of a coat that covers a part of
//! what is below: they only say which colour the surface has at every corner in the end.

use std::collections::BTreeMap;
use std::ops::Range;

use super::draft::MAX_MATERIALS;
use super::finish::{Finish, PLAIN_COLOR};
use super::{Model, Piece};
use crate::coat::{BARE, Coat, mixed, over};
use crate::material::Color;
use crate::mesh::MeshData;

// ---------------------------------------------------------------------------------- writing

/// What a point looks like where something of this colour is below the paint.
pub(super) fn color_at(mesh: &MeshData, point: u32, below: Color) -> Color {
    Color(over(below.0, mesh.coat(point as usize)))
}

impl Piece<'_> {
    pub(super) fn is_painted(&self) -> bool {
        !self.mesh.coats().is_empty()
    }

    /// For every slot what is below the paint.
    pub(super) fn colors(&self, finishes: &[Finish]) -> Vec<Color> {
        let color = |&finish: &usize| finishes.get(finish).map_or(PLAIN_COLOR, Finish::color);
        self.finishes.iter().map(color).collect()
    }

    /// One colour for every point, for files that know no more. Where faces of different colours
    /// meet it is the one in between.
    pub(super) fn point_colors(&self, finishes: &[Finish]) -> Vec<Color> {
        let mut meeting = Meeting::new(self.mesh.point_count());
        for (number, face) in self.mesh.faces().enumerate() {
            let below = finishes.get(self.finish(number));
            let below = below.map_or(PLAIN_COLOR, Finish::color);
            for &point in face {
                let [red, green, blue] = color_at(self.mesh, point, below).0;
                meeting.add(point, [red, green, blue, 255]);
            }
        }
        let color = |coat: Coat| match coat {
            // No face has this point.
            BARE => PLAIN_COLOR,
            [red, green, blue, _] => Color([red, green, blue]),
        };
        meeting.mixed().into_iter().map(color).collect()
    }
}

impl Model<'_> {
    pub(super) fn is_painted(&self) -> bool {
        self.pieces.iter().any(Piece::is_painted)
    }
}

/// The coats that meet at every point of a mesh, from the faces around it.
struct Meeting {
    first: Vec<Option<Coat>>,
    /// Those that are different from the first. Few points have any.
    others: BTreeMap<u32, Vec<Coat>>,
}

impl Meeting {
    fn new(point_count: usize) -> Self {
        Self {
            first: vec![None; point_count],
            others: BTreeMap::new(),
        }
    }

    fn add(&mut self, point: u32, coat: Coat) {
        match self.first.get_mut(point as usize) {
            Some(first @ None) => *first = Some(coat),
            Some(Some(first)) if *first != coat => {
                let others = self.others.entry(point).or_default();
                if !others.contains(&coat) {
                    others.push(coat);
                }
            }
            _ => {}
        }
    }

    fn mixed(self) -> Vec<Coat> {
        let mut coats: Vec<_> = self.first.iter().map(|it| it.unwrap_or(BARE)).collect();
        for (point, others) in self.others {
            if let Some(coat) = coats.get_mut(point as usize) {
                let all = std::iter::once(*coat).chain(others);
                *coat = mixed(all.map(|coat| (coat, 1.0)));
            }
        }
        coats
    }
}

// ---------------------------------------------------------------------------------- reading

/// The faces of a mesh as a file has them.
pub(super) struct Colored<'a> {
    /// Face `f` owns the corners `starts[f]..starts[f + 1]`.
    pub starts: &'a [u32],
    pub corners: &'a [u32],
    /// The one of every face.
    pub slots: &'a [u16],
    /// The colour of every corner; `None` if the file does not say it.
    pub colors: &'a [Option<Color>],
    pub point_count: usize,
}

/// What the colours of the corners have become.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Settled {
    /// The one of every face. These are new ones.
    pub slots: Vec<u16>,
    /// For every new slot the old one, and the colour of its material if the corners say it.
    pub palette: Vec<(u16, Option<Color>)>,
    /// For every point; empty if there is no paint.
    pub coats: Vec<Coat>,
}

impl Colored<'_> {
    /// Models of few faces have one colour on each of them. As paint it would run from one face
    /// into the next, for they share their points; so it belongs to the material there.
    pub fn settled(&self) -> Settled {
        self.as_materials().unwrap_or_else(|| self.as_paint())
    }

    /// The slots of the faces and where their corners are.
    fn faces(&self) -> impl Iterator<Item = (u16, Range<usize>)> {
        let ends = self.starts.windows(2).zip(self.slots);
        ends.filter_map(|(ends, &slot)| match *ends {
            [start, end] => Some((slot, start as usize..end as usize)),
            _ => None,
        })
    }

    /// `None` if a face has several colours, or if there are too many of them.
    fn as_materials(&self) -> Option<Settled> {
        let mut settled = Settled::default();
        let mut numbers = BTreeMap::new();
        for (slot, face) in self.faces() {
            let (&color, others) = self.colors.get(face)?.split_first()?;
            if others.iter().any(|&other| other != color) {
                return None;
            }
            let next = settled.palette.len();
            let number = *numbers.entry((slot, color)).or_insert(next as u16);
            if usize::from(number) == next {
                if next >= MAX_MATERIALS {
                    return None;
                }
                settled.palette.push((slot, color));
            }
            settled.slots.push(number);
        }
        Some(settled)
    }

    /// Whatever is not in the usual colour of its slot has been painted.
    fn as_paint(&self) -> Settled {
        let usual = self.usual_colors();
        let mut meeting = Meeting::new(self.point_count);
        for (slot, face) in self.faces() {
            let below = usual.get(usize::from(slot)).copied().flatten();
            let points = self.corners.get(face.clone()).unwrap_or_default();
            let colors = self.colors.get(face).unwrap_or_default();
            for (&point, &color) in points.iter().zip(colors) {
                let coat = match color {
                    Some(Color([red, green, blue])) if color != below => [red, green, blue, 255],
                    _ => BARE,
                };
                meeting.add(point, coat);
            }
        }
        Settled {
            slots: self.slots.to_vec(),
            palette: (0..).zip(usual).collect(),
            coats: meeting.mixed(),
        }
    }

    /// For every slot the colour that a good part of it has. A scan has none like that.
    fn usual_colors(&self) -> Vec<Option<Color>> {
        /// More would not tell more.
        const MAX_FACES: usize = 50_000;

        let slot_count = self.slots.iter().max().map_or(0, |&last| last + 1);
        let mut counts = vec![BTreeMap::new(); slot_count.into()];
        for (slot, face) in self.faces().step_by(self.slots.len() / MAX_FACES + 1) {
            if let Some(counts) = counts.get_mut(usize::from(slot)) {
                for &color in self.colors.get(face).unwrap_or_default() {
                    *counts.entry(color).or_insert(0_usize) += 1;
                }
            }
        }
        let usual = |counts: &BTreeMap<Option<Color>, usize>| {
            let all: usize = counts.values().sum();
            let known = counts.iter().filter(|(color, _)| color.is_some());
            let (&color, &count) = known.max_by_key(|&(_, count)| count)?;
            color.filter(|_| 4 * count >= all)
        };
        counts.iter().map(usual).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Option<Color> = Some(Color([200, 0, 0]));
    const BLUE: Option<Color> = Some(Color([0, 0, 200]));

    /// Two triangles with the corners 0 1 2 and 0 2 3.
    fn settled(slots: [u16; 2], colors: [Option<Color>; 6]) -> Settled {
        let colored = Colored {
            starts: &[0, 3, 6],
            corners: &[0, 1, 2, 0, 2, 3],
            slots: &slots,
            colors: &colors,
            point_count: 5,
        };
        colored.settled()
    }

    #[test]
    fn faces_of_one_colour_get_a_material() {
        let one = settled([0, 0], [RED; 6]);
        assert_eq!((one.slots, one.palette), (vec![0, 0], vec![(0, RED)]));
        assert!(one.coats.is_empty());

        let two = settled([0, 0], [RED, RED, RED, BLUE, BLUE, BLUE]);
        assert_eq!(two.slots, [0, 1]);
        assert_eq!(two.palette, [(0, RED), (0, BLUE)]);
        assert!(two.coats.is_empty());

        // The same colour on two materials is still two of them, and one may say nothing.
        assert_eq!(settled([0, 1], [RED; 6]).palette, [(0, RED), (1, RED)]);
        let half = settled([1, 0], [RED, RED, RED, None, None, None]);
        assert_eq!(
            (half.slots, half.palette),
            (vec![0, 1], vec![(1, RED), (0, None)])
        );
    }

    #[test]
    fn everything_else_is_paint_over_the_usual_colour() {
        let spot = settled([0, 0], [RED, RED, BLUE, RED, BLUE, RED]);
        assert_eq!((spot.slots, spot.palette), (vec![0, 0], vec![(0, RED)]));
        // The last point has no face.
        let blue = [0, 0, 200, 255];
        assert_eq!(spot.coats, [BARE, BARE, blue, BARE, BARE]);

        // Where the faces do not agree it is half of each.
        let seam = settled([0, 1], [RED, RED, RED, BLUE, RED, BLUE]);
        assert_eq!(seam.palette, [(0, RED), (1, BLUE)]);
        assert_eq!(seam.coats[0], BARE);
        assert_eq!(seam.coats[2], [200, 0, 0, 128]);
    }

    #[test]
    fn a_scan_has_no_usual_colour() {
        let gray = |part: u8| Some(Color([part * 40; 3]));
        // Two corners of six are a good part.
        let colors = [0, 1, 2, 0, 2, 3].map(gray);
        assert_eq!(settled([0, 0], colors).palette, [(0, gray(2))]);
        let scan = settled([0, 0], [0, 1, 2, 5, 6, 3].map(gray));
        assert_eq!(scan.palette, [(0, None)]);
        assert_eq!(scan.coats[1], [40, 40, 40, 255]);
        assert_eq!(scan.coats[4], BARE);
    }
}
