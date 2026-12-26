//! Boxes around boxes around things, so that a line or a place only has to be compared with the
//! few that are near it.

use std::ops::Range;

use glam::DVec3;

use crate::picking::Line;

/// The lowest and the highest corner.
pub(crate) type Cuboid = (DVec3, DVec3);

/// The box around some places; turned inside out if there is none.
pub(crate) fn around(places: impl IntoIterator<Item = DVec3>) -> Cuboid {
    let nothing = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    let grow = |(min, max): Cuboid, place| (min.min(place), max.max(place));
    places.into_iter().fold(nothing, grow)
}

/// Knows things only by their numbers and does not keep them.
pub(crate) struct BoxTree {
    nodes: Vec<Node>,
    items: Vec<u32>,
}

struct Node {
    /// A little larger than what is inside, so that rounding loses nothing.
    min: DVec3,
    max: DVec3,
    /// Of a leaf: its items. Of others: `count` is 0 and the second child is at `start`; the first
    /// one is the next node.
    start: u32,
    count: u32,
}

const LEAF: usize = 4;

impl BoxTree {
    pub fn of(boxes: &[Cuboid]) -> Self {
        let mut tree = Self {
            nodes: Vec::with_capacity(boxes.len()),
            items: (0..boxes.len() as u32).collect(),
        };
        if !boxes.is_empty() {
            tree.divide(boxes, 0, boxes.len());
        }
        tree
    }

    fn divide(&mut self, boxes: &[Cuboid], start: usize, end: usize) {
        let items = &mut self.items[start..end];
        let around = items.iter().map(|&item| boxes[item as usize]);
        let around = around.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        let (min, max) = around.unwrap_or_default();
        let slack = (max - min).max_element() * 1e-9 + 1e-12;
        let number = self.nodes.len();
        self.nodes.push(Node {
            min: min - slack,
            max: max + slack,
            start: start as u32,
            count: (end - start) as u32,
        });
        if end - start <= LEAF {
            return;
        }
        let axis = (max - min).max_position();
        let middle = |item: &u32| {
            let (min, max) = boxes[*item as usize];
            min[axis] + max[axis]
        };
        let half = items.len() / 2;
        items.select_nth_unstable_by(half, |a, b| middle(a).total_cmp(&middle(b)));
        self.divide(boxes, start, start + half);
        self.nodes[number].start = self.nodes.len() as u32;
        self.nodes[number].count = 0;
        self.divide(boxes, start + half, end);
    }

    /// Whether one of the things is meant, out of those whose boxes a line may meet within the
    /// range. Asks for no more of them after that.
    pub fn any_along(
        &self,
        line: &Line,
        range: &Range<f64>,
        mut is_meant: impl FnMut(u32) -> bool,
    ) -> bool {
        // Infinite along an axis on which it does not move.
        let inverse = line.direction.recip();
        let is_met = |node: &Node| {
            let (mut start, mut end) = (range.start, range.end);
            for axis in 0..3 {
                let a = (node.min[axis] - line.origin[axis]) * inverse[axis];
                let b = (node.max[axis] - line.origin[axis]) * inverse[axis];
                start = start.max(a.min(b));
                end = end.min(a.max(b));
            }
            start <= end
        };
        self.any(is_met, &mut is_meant)
    }

    /// Asks for all things whose boxes touch this one.
    pub fn for_each_near(&self, (min, max): Cuboid, mut visit: impl FnMut(u32)) {
        let is_met = |node: &Node| node.min.cmple(max).all() && node.max.cmpge(min).all();
        self.any(is_met, &mut |item| {
            visit(item);
            false
        });
    }

    fn any(&self, is_met: impl Fn(&Node) -> bool, is_meant: &mut dyn FnMut(u32) -> bool) -> bool {
        // Twice as deep as a tree with four thousand million things.
        let mut waiting = [0_u32; 64];
        let mut count = usize::from(!self.nodes.is_empty());
        while count > 0 {
            count -= 1;
            let number = waiting[count];
            let node = &self.nodes[number as usize];
            if !is_met(node) {
                continue;
            }
            if node.count == 0 {
                waiting[count] = node.start;
                waiting[count + 1] = number + 1;
                count += 2;
                continue;
            }
            let items = node.start as usize..(node.start + node.count) as usize;
            if self.items[items].iter().any(|&item| is_meant(item)) {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Boxes in rows, some of them flat, and one that is far away.
    fn boxes() -> Vec<Cuboid> {
        let place = |number: u32| {
            let [x, y, z] = [number % 7, number / 7 % 5, number / 35].map(f64::from);
            DVec3::new(x, y, z) * 2.0
        };
        let size = |number: u32| DVec3::new(1.0, 1.0, f64::from(number % 2));
        let near = (0..200).map(|it| (place(it), place(it) + size(it)));
        let far = DVec3::splat(1e5);
        near.chain([(far, far + 1.0)]).collect()
    }

    #[test]
    fn a_line_finds_what_a_search_through_everything_finds() {
        let boxes = boxes();
        let tree = BoxTree::of(&boxes);
        let from = DVec3::new(-3.0, 0.5, 0.5);
        for (origin, to) in [
            (from, DVec3::new(9.0, 0.5, 0.5)),
            (from, DVec3::new(9.0, 7.0, 9.0)),
            (DVec3::new(4.5, 4.5, -2.0), DVec3::new(4.5, 4.5, 3.0)),
            (DVec3::splat(20.0), DVec3::ZERO),
            (from, from),
        ] {
            let line = Line {
                origin,
                direction: to - origin,
            };
            let mut found = vec![];
            let stopped = tree.any_along(&line, &(0.0..1.0), |item| {
                found.push(item);
                false
            });
            assert!(!stopped);
            // Whatever it really passes through has to be among them.
            for (item, (min, max)) in (0..).zip(&boxes) {
                let is_inside = |part: u32| {
                    let place = origin.lerp(to, f64::from(part) / 1000.0);
                    place.cmpge(*min).all() && place.cmple(*max).all()
                };
                if (0..=1000).any(is_inside) {
                    assert!(found.contains(&item), "{item}");
                }
            }
            assert!(found.len() < 40, "{}", found.len());
        }
    }

    #[test]
    fn it_asks_no_more_after_the_first_one() {
        let tree = BoxTree::of(&boxes());
        let line = Line {
            origin: DVec3::new(-1.0, 0.5, 0.0),
            direction: DVec3::X,
        };
        let mut asked = 0;
        let is_first = |_| {
            asked += 1;
            true
        };
        assert!(tree.any_along(&line, &(0.0..f64::INFINITY), is_first));
        assert_eq!(asked, 1);
        let nothing = BoxTree::of(&[]);
        assert!(!nothing.any_along(&line, &(0.0..1.0), |_| true));
    }

    #[test]
    fn neighbours_are_those_that_touch() {
        let boxes = boxes();
        let tree = BoxTree::of(&boxes);
        for meant in [boxes[0], boxes[37], (DVec3::splat(1.5), DVec3::splat(4.5))] {
            let mut found = vec![];
            tree.for_each_near(meant, |item| found.push(item));
            for (item, (min, max)) in (0..).zip(&boxes) {
                if min.cmple(meant.1).all() && max.cmpge(meant.0).all() {
                    assert!(found.contains(&item), "{item}");
                }
            }
            assert!(found.len() < 60, "{}", found.len());
        }
    }
}
