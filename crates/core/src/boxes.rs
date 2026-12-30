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

/// Into so many cells along each axis the room around the things is divided.
const CELLS: u64 = 1 << 21;

impl BoxTree {
    /// Sorts the things only once, along a path through all cells that seldom leaves a
    /// neighbourhood: with a million of them that is several times as fast as looking for the best
    /// way to divide them again and again.
    pub fn of(boxes: &[Cuboid]) -> Self {
        let middle = |(min, max): &Cuboid| (*min + *max) / 2.0;
        let (low, high) = around(boxes.iter().map(middle));
        let cells = (CELLS - 1) as f64 / (high - low).max_element().max(f64::MIN_POSITIVE);
        let cell = |(item, thing): (u32, &Cuboid)| {
            let [x, y, z] = ((middle(thing) - low) * cells).to_array();
            let along = spread(x as u64) << 2 | spread(y as u64) << 1 | spread(z as u64);
            (along, item)
        };
        let mut path: Vec<_> = (0..).zip(boxes).map(cell).collect();
        path.sort_unstable();
        let mut tree = Self {
            nodes: Vec::with_capacity(boxes.len()),
            items: path.iter().map(|(_, item)| *item).collect(),
        };
        if !path.is_empty() {
            tree.divide(boxes, &path, 0);
        }
        tree
    }

    /// `start` is the number of the first item on this part of the path. Tells how large the box
    /// around them is.
    fn divide(&mut self, boxes: &[Cuboid], path: &[(u64, u32)], start: usize) -> Cuboid {
        let number = self.nodes.len();
        self.nodes.push(Node {
            min: DVec3::ZERO,
            max: DVec3::ZERO,
            start: start as u32,
            count: path.len() as u32,
        });
        let grow = |a: Cuboid, b: Cuboid| (a.0.min(b.0), a.1.max(b.1));
        let (min, max) = if path.len() <= LEAF {
            let around = path.iter().map(|(_, item)| boxes[*item as usize]);
            around.reduce(grow).unwrap_or_default()
        } else {
            let half = middle_of(path);
            let first = self.divide(boxes, &path[..half], start);
            self.nodes[number].start = self.nodes.len() as u32;
            self.nodes[number].count = 0;
            grow(first, self.divide(boxes, &path[half..], start + half))
        };
        let slack = (max - min).max_element() * 1e-9 + 1e-12;
        self.nodes[number].min = min - slack;
        self.nodes[number].max = max + slack;
        (min, max)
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
        // One for each time the room can be halved, and then for as many things in one cell as there
        // can be.
        let mut waiting = [0_u32; 96];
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

/// Where a part of the path leaves the first half of the room in which it lies.
fn middle_of(path: &[(u64, u32)]) -> usize {
    let (first, last) = (path[0].0, path[path.len() - 1].0);
    match (first ^ last).checked_ilog2() {
        Some(bit) => path.partition_point(|(along, _)| along >> bit & 1 == 0),
        // All in one cell.
        None => path.len() / 2,
    }
}

/// Puts two empty bits before each one of a number below [`CELLS`].
fn spread(number: u64) -> u64 {
    let mut bits = number.min(CELLS - 1);
    bits = (bits | bits << 32) & 0x001f_0000_0000_ffff;
    bits = (bits | bits << 16) & 0x001f_0000_ff00_00ff;
    bits = (bits | bits << 8) & 0x100f_00f0_0f00_f00f;
    bits = (bits | bits << 4) & 0x10c3_0c30_c30c_30c3;
    (bits | bits << 2) & 0x1249_2492_4924_9249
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

    #[test]
    fn the_bits_of_a_number_are_spread() {
        for number in [0, 1, 2, 5, 0x0015_5555, CELLS - 1] {
            let wanted = (0..21).fold(0, |all, bit| all | (number >> bit & 1) << (3 * bit));
            assert_eq!(spread(number), wanted, "{number}");
        }
        assert_eq!(spread(CELLS + 7), spread(CELLS - 1));
    }

    #[test]
    fn everything_is_found_where_much_lies_in_one_place() {
        // Next to something that is so far away, all of these are in one cell.
        let near = |number: u32| {
            let place = DVec3::new(f64::from(number), 0.0, 0.0);
            (place, place + 0.5)
        };
        let far = (DVec3::splat(1e12), DVec3::splat(1e12));
        let boxes: Vec<_> = (0..1000).map(near).chain([far; 1000]).collect();
        let tree = BoxTree::of(&boxes);
        for (item, meant) in (0..).zip(&boxes) {
            let mut found = vec![];
            tree.for_each_near(*meant, |item| found.push(item));
            assert!(found.contains(&item), "{item}");
        }
        assert!(tree.any(|_| true, &mut |item| item == 1999));
    }
}
