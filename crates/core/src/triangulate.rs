//! Splits one face into triangles, also when its outline bends inwards.
//!
//! Ear clipping, after D. Eberly, "Triangulation by Ear Clipping" (2002, geometrictools.com).

/// Calls `emit` with the corner numbers of each triangle, always `corners - 2` times and with the
/// winding of the face. `normal` need not have unit length.
///
/// Outlines that cross themselves or have no area cannot be covered properly; they still give
/// the promised number of triangles, so that buffers never come up short.
pub fn triangulate(positions: &[[f32; 3]], normal: [f64; 3], mut emit: impl FnMut([u32; 3])) {
    let count = positions.len() as u32;
    if count < 3 {
        return;
    }
    let outline = flatten(positions, normal);
    if count == 3 || is_convex(&outline) {
        for corner in 2..count {
            emit([0, corner - 1, corner]);
        }
        return;
    }

    let mut clipper = Clipper::new(&outline);
    for _ in 3..count {
        let [before, at, after] = clipper.clip();
        emit([before as u32, at as u32, after as u32]);
    }
    let last = clipper.first;
    emit([clipper.before[last], last, clipper.after[last]].map(|corner| corner as u32));
}

type Point = [f64; 2];

/// Above every real rating: cut off before anything else.
const AT_ONCE: f64 = 1.0;
/// Sine of the angle below which a corner counts as turning straight back.
const FOLDED: f64 = 1e-5;

/// Drops the axis along which the face is seen best. Of the two axes that stay, the order is
/// chosen so that a counter-clockwise face stays counter-clockwise.
fn flatten(positions: &[[f32; 3]], normal: [f64; 3]) -> Vec<Point> {
    let [x, y, z] = normal.map(f64::abs);
    let dropped = if x > y && x > z {
        0
    } else if y > z {
        1
    } else {
        2
    };
    let (mut u, mut v) = ((dropped + 1) % 3, (dropped + 2) % 3);
    if normal[dropped] < 0.0 {
        std::mem::swap(&mut u, &mut v);
    }
    let point = |position: &[f32; 3]| [f64::from(position[u]), f64::from(position[v])];
    positions.iter().map(point).collect()
}

/// Twice the signed area: positive when a, b, c run counter-clockwise.
fn turn(a: Point, b: Point, c: Point) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Whether a fan around corner 0 covers the outline. Checking the fan itself, not only the corner
/// angles, also refuses star shapes that wind around more than once.
fn is_convex(outline: &[Point]) -> bool {
    let next = outline.iter().cycle().skip(1);
    let after_next = outline.iter().cycle().skip(2);
    let turns_left = |((a, b), c): ((&Point, &Point), &Point)| turn(*a, *b, *c) >= 0.0;
    outline.iter().zip(next).zip(after_next).all(turns_left)
        && outline
            .windows(2)
            .all(|side| turn(outline[0], side[0], side[1]) >= 0.0)
}

/// What is left of the outline, as a ring of corners.
struct Clipper<'a> {
    outline: &'a [Point],
    before: Vec<usize>,
    after: Vec<usize>,
    /// How well-shaped the triangle at each corner is; `None` when it is no ear. Kept between
    /// clips, because clipping changes only the two neighbours: that makes the whole run
    /// quadratic instead of cubic, which matters for outlines with thousands of corners.
    ears: Vec<Option<f64>>,
    /// Some corner that is still there.
    first: usize,
}

impl<'a> Clipper<'a> {
    fn new(outline: &'a [Point]) -> Self {
        let len = outline.len();
        let mut clipper = Self {
            outline,
            before: (0..len).map(|at| (at + len - 1) % len).collect(),
            after: (0..len).map(|at| (at + 1) % len).collect(),
            ears: vec![None; len],
            first: 0,
        };
        clipper.rate_all();
        clipper
    }

    /// Cuts off the best-shaped ear and returns its corners. Needle-thin ones go last.
    fn clip(&mut self) -> [usize; 3] {
        let at = self.best_ear().unwrap_or_else(|| {
            // Rounding, or an outline that crosses itself. Look again at everything; if there is
            // still no ear, any corner at least keeps the number of triangles right.
            self.rate_all();
            self.best_ear().unwrap_or(self.first)
        });
        let [before, after] = [self.before[at], self.after[at]];
        self.after[before] = after;
        self.before[after] = before;
        self.first = after;
        self.ears[before] = self.rate(before);
        self.ears[after] = self.rate(after);
        [before, at, after]
    }

    fn corners(&self) -> impl Iterator<Item = usize> {
        let next = |&at: &usize| Some(self.after[at]).filter(|&at| at != self.first);
        std::iter::successors(Some(self.first), next)
    }

    fn rate_all(&mut self) {
        let ratings: Vec<_> = self.corners().map(|at| (at, self.rate(at))).collect();
        for (at, rating) in ratings {
            self.ears[at] = rating;
        }
    }

    fn best_ear(&self) -> Option<usize> {
        let rated = self.corners().filter_map(|at| Some((at, self.ears[at]?)));
        // `min_by` on the negated order keeps the first of equals, so results never depend on luck.
        let best = rated.min_by(|(_, a), (_, b)| b.total_cmp(a))?;
        Some(best.0)
    }

    /// 0 for a needle up to about 0.29 for equal sides; `None` when cutting here would leave
    /// the outline. [`AT_ONCE`] where the outline turns straight back.
    fn rate(&self, at: usize) -> Option<f64> {
        let [before, after] = [self.before[at], self.after[at]];
        let [a, b, c] = [before, at, after].map(|corner| self.outline[corner]);
        let area = turn(a, b, c);
        let square = |p: Point, q: Point| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
        // Nothing lies in such a tip. Later its sides would be taken for those of a real corner.
        let ahead = (a[0] - b[0]) * (c[0] - b[0]) + (a[1] - b[1]) * (c[1] - b[1]);
        let is_tip = ahead > 0.0 && area * area <= FOLDED * FOLDED * square(a, b) * square(b, c);
        if is_tip || a == b || b == c {
            return Some(AT_ONCE);
        }
        if area < 0.0 {
            return None;
        }
        let mut is_shared = false;
        let blocks = |other: usize| {
            if [before, at, after].contains(&other) {
                return false;
            }
            let p = self.outline[other];
            // A corner on the same spot as one of ours does not block: outlines with a hole are
            // cut open along a line and visit two spots twice.
            if [a, b, c].contains(&p) {
                is_shared = true;
                return false;
            }
            turn(a, b, p) >= 0.0 && turn(b, c, p) >= 0.0 && turn(c, a, p) >= 0.0
                // Only corners that bend inwards can be the first to enter an ear.
                && turn(self.outline[self.before[other]], p, self.outline[self.after[other]]) < 0.0
        };
        if self.corners().any(blocks) {
            return None;
        }
        // Two parts of such an outline can run along each other with nothing between them. That
        // looks like a corner from here; only the whole outline tells what is inside.
        let middle = [0, 1].map(|axis| (a[axis] + b[axis] + c[axis]) / 3.0);
        if is_shared && area > 0.0 && !self.surrounds(middle) {
            return None;
        }
        let sides = square(a, b) + square(b, c) + square(c, a);
        Some(if sides > 0.0 { area / sides } else { 0.0 })
    }

    fn surrounds(&self, place: Point) -> bool {
        let crossed = self.corners().filter(|&at| {
            let [p, q] = [at, self.after[at]].map(|corner| self.outline[corner]);
            // Of the sides that pass the height of the place, those to the right of it.
            (p[1] > place[1]) != (q[1] > place[1]) && (turn(place, p, q) > 0.0) == (q[1] > p[1])
        });
        crossed.count() % 2 == 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: [f64; 3] = [0.0, 0.0, 1.0];

    fn flat(outline: &[[f32; 2]]) -> Vec<[f32; 3]> {
        outline.iter().map(|&[x, y]| [x, y, 0.0]).collect()
    }

    fn triangles(positions: &[[f32; 3]], normal: [f64; 3]) -> Vec<[u32; 3]> {
        let mut found = Vec::new();
        triangulate(positions, normal, |triangle| found.push(triangle));
        found
    }

    fn area(outline: &[Point]) -> f64 {
        let next = outline.iter().cycle().skip(1);
        let sum: f64 = outline
            .iter()
            .zip(next)
            .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
            .sum();
        sum / 2.0
    }

    /// No triangle is turned over and their areas add up to the outline: with both true they
    /// neither overlap nor stick out.
    fn assert_covers(positions: &[[f32; 3]], normal: [f64; 3]) {
        let outline = flatten(positions, normal);
        let found = triangles(positions, normal);
        assert_eq!(found.len(), positions.len() - 2);
        let mut total = 0.0;
        for triangle in &found {
            let [a, b, c] = triangle.map(|corner| outline[corner as usize]);
            assert!(turn(a, b, c) >= 0.0, "{triangle:?} is turned over");
            total += turn(a, b, c) / 2.0;
        }
        let expected = area(&outline);
        assert!(expected > 0.0);
        assert!(
            (total - expected).abs() < 1e-6 * expected,
            "{total} for {expected}"
        );
    }

    #[test]
    fn convex_faces_become_a_fan() {
        let square = flat(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        assert_eq!(triangles(&square, UP), [[0, 1, 2], [0, 2, 3]]);
    }

    #[test]
    fn an_arrow_is_covered_from_every_starting_corner() {
        let arrow = [[0.0, 0.0], [2.0, -1.0], [0.5, 0.0], [2.0, 1.0]];
        for start in 0..4 {
            let mut outline = arrow;
            outline.rotate_left(start);
            assert_covers(&flat(&outline), UP);
        }
    }

    #[test]
    fn concave_faces_are_covered_in_every_direction() {
        // An L, a comb and a plus sign.
        let shapes: [&[[f32; 2]]; 3] = [
            &[
                [0.0, 0.0],
                [3.0, 0.0],
                [3.0, 1.0],
                [1.0, 1.0],
                [1.0, 4.0],
                [0.0, 4.0],
            ],
            &[
                [0.0, 0.0],
                [5.0, 0.0],
                [5.0, 3.0],
                [4.0, 3.0],
                [4.0, 1.0],
                [3.0, 1.0],
                [3.0, 3.0],
                [2.0, 3.0],
                [2.0, 1.0],
                [1.0, 1.0],
                [1.0, 3.0],
                [0.0, 3.0],
            ],
            &[
                [1.0, 0.0],
                [2.0, 0.0],
                [2.0, 1.0],
                [3.0, 1.0],
                [3.0, 2.0],
                [2.0, 2.0],
                [2.0, 3.0],
                [1.0, 3.0],
                [1.0, 2.0],
                [0.0, 2.0],
                [0.0, 1.0],
                [1.0, 1.0],
            ],
        ];
        for shape in shapes {
            assert_covers(&flat(shape), UP);
            // The same outline standing in each plane, from both sides.
            let standing: Vec<_> = shape.iter().map(|&[a, b]| [a, 7.0, b]).collect();
            assert_covers(&standing, [0.0, -1.0, 0.0]);
            let sideways: Vec<_> = shape.iter().map(|&[a, b]| [-3.0, a, b]).collect();
            assert_covers(&sideways, [1.0, 0.0, 0.0]);
            let below: Vec<_> = shape.iter().rev().map(|&[a, b]| [a, b, 0.0]).collect();
            assert_covers(&below, [0.0, 0.0, -1.0]);
        }
    }

    #[test]
    fn a_ring_cut_open_is_covered() {
        // A square with a square hole; the cut runs along the diagonal and back.
        let ring = [
            [0.0, 0.0],
            [4.0, 0.0],
            [4.0, 4.0],
            [0.0, 4.0],
            [0.0, 0.0],
            [1.0, 1.0],
            [1.0, 3.0],
            [3.0, 3.0],
            [3.0, 1.0],
            [1.0, 1.0],
        ];
        assert_covers(&flat(&ring), UP);
    }

    #[test]
    fn an_outline_with_thousands_of_corners_is_quick_and_right() {
        // A gear: every second corner lies further inside.
        let count = 4000;
        let gear: Vec<_> = (0..count)
            .map(|i| {
                let angle = std::f32::consts::TAU * i as f32 / count as f32;
                let radius = if i % 2 == 0 { 100.0 } else { 90.0 };
                [radius * angle.cos(), radius * angle.sin(), 0.0]
            })
            .collect();
        let start = std::time::Instant::now();
        assert_covers(&gear, UP);
        // Far above the real time, even without optimisation; a cubic method needs minutes.
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }

    #[test]
    fn points_on_a_straight_line_are_allowed() {
        let outline = [
            [0.0, 0.0],
            [1.0, 0.0],
            [2.0, 0.0],
            [2.0, 2.0],
            [1.0, 1.0],
            [0.0, 2.0],
        ];
        assert_covers(&flat(&outline), UP);
    }

    /// Outlines that were cut open to holes which touch each other or the rim in a corner. Every
    /// pair of digits is a place.
    #[test]
    fn outlines_may_touch_themselves_and_run_back_along_themselves() {
        let outlines = [
            "20 21 11 12 22 21 31 32 33 23 13 03 02 01 11 10",
            "33 23 24 14 04 03 13 12 02 01 00 10 20 21 11 12 22 21 31 41 42 32",
            "03 02 12 13 23 24 34 33 23 22 12 11 10 20 30 40 50 51 52 42 32 33 43 44 34 35 25 24 14 \
             15 05 04",
        ];
        for outline in outlines {
            let digit = |digit: u8| f32::from(digit - b'0');
            let place = |place: &str| [digit(place.as_bytes()[0]), digit(place.as_bytes()[1])];
            let outline: Vec<_> = outline.split_whitespace().map(place).collect();
            for start in 0..outline.len() {
                let mut outline = outline.clone();
                outline.rotate_left(start);
                assert_covers(&flat(&outline), UP);
            }
        }
    }

    #[test]
    fn hopeless_outlines_still_give_the_right_count() {
        let bow_tie = flat(&[[0.0, 0.0], [1.0, 1.0], [1.0, 0.0], [0.0, 1.0]]);
        assert_eq!(triangles(&bow_tie, UP).len(), 2);
        let star: Vec<_> = (0..5)
            .map(|i| std::f32::consts::TAU * 2.0 * i as f32 / 5.0)
            .map(|angle| [angle.cos(), angle.sin(), 0.0])
            .collect();
        assert_eq!(triangles(&star, UP).len(), 3);
        assert_eq!(triangles(&[[1.0; 3]; 6], [0.0; 3]).len(), 4);
        assert!(triangles(&[[0.0; 3]; 2], UP).is_empty());
    }
}
