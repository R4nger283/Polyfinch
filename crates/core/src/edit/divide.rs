//! Splits the outline of one face along lines that run across it. Outlines may bend inwards.

use glam::DVec3;

/// What an outline has come apart into. Every piece runs in the direction of the whole.
pub(super) struct Pieces(Vec<Vec<u32>>);

impl Pieces {
    pub fn of(outline: Vec<u32>) -> Self {
        Self(vec![outline])
    }

    /// Along a line from one point of the outline to another one, over places inside. `false` if
    /// there is no telling which piece is meant, or if the line would only repeat a side.
    pub fn split(&mut self, line: &[u32]) -> bool {
        let &[first, .., last] = line else {
            return false;
        };
        let is_straight = line.len() == 2;
        let mut found = None;
        for (number, piece) in self.0.iter().enumerate() {
            let at = |point: u32| piece.iter().position(|&other| other == point);
            let (Some(start), Some(end)) = (at(first), at(last)) else {
                continue;
            };
            let apart = start.abs_diff(end);
            let is_side = apart == 1 || apart == piece.len() - 1;
            if start == end || is_side && is_straight {
                continue;
            }
            if found.is_some() {
                return false;
            }
            found = Some((number, start, end));
        }
        let Some((number, start, end)) = found else {
            return false;
        };
        let piece = std::mem::take(&mut self.0[number]);
        let around = |from: usize, to: usize| {
            let steps = (to + piece.len() - from) % piece.len();
            let points = (from..=from + steps).map(|at| piece[at % piece.len()]);
            points.collect::<Vec<u32>>()
        };
        let inside = &line[1..line.len() - 1];
        // On along the outline to the end of the line, and back over the places inside.
        let mut ahead = around(start, end);
        ahead.extend(inside.iter().rev());
        let mut behind = around(end, start);
        behind.extend(inside);
        self.0[number] = ahead;
        self.0.push(behind);
        true
    }

    pub fn into_list(self) -> Vec<Vec<u32>> {
        self.0
    }
}

/// Splits an outline where it crosses a plane. `side` says on which side of it a point lies (1 or
/// -1), or that it lies in it (0); where the outline changes sides there must be a point in it.
/// No piece has points on both sides.
pub(super) fn split_by_side(
    outline: Vec<u32>,
    side: impl Fn(u32) -> i8,
    place: impl Fn(u32) -> DVec3,
) -> Vec<Vec<u32>> {
    let has = |outline: &[u32], wanted: i8| outline.iter().any(|&point| side(point) == wanted);
    let is_mixed = |outline: &[u32]| has(outline, 1) && has(outline, -1);
    if !is_mixed(&outline) {
        return vec![outline];
    }
    let in_plane = outline.iter().filter(|&&point| side(point) == 0);
    if is_line(&in_plane.map(|&point| place(point)).collect::<Vec<_>>()) {
        let mut pieces = Pieces::of(outline.clone());
        let at = |at: usize| outline[at];
        for [a, b] in lines_across(outline.len(), |it| side(at(it)), |it| place(at(it))) {
            pieces.split(&[at(a), at(b)]);
        }
        let pieces = pieces.into_list();
        if !pieces.iter().any(|piece| is_mixed(piece)) {
            return pieces;
        }
    }
    // The face is so bent that the order along the line means nothing: it would depend on the
    // corner with which the face begins, and with mirror editing the two sides would differ. This
    // way every piece on the front side is cut off by itself, whatever the face looks like.
    let mut pieces = Pieces::of(outline.clone());
    for line in lines_around(&outline, &side) {
        pieces.split(&line);
    }
    pieces.into_list()
}

/// Whether these places follow each other along a line. Those of a flat face do, except for what
/// counts as in the plane without being there exactly.
fn is_line(places: &[DVec3]) -> bool {
    let farthest = |from: DVec3| {
        let far = |a: &DVec3, b: &DVec3| from.distance(*a).total_cmp(&from.distance(*b));
        places.iter().copied().max_by(far).unwrap_or(from)
    };
    let Some(start) = places.first().map(|&first| farthest(first)) else {
        return true;
    };
    let along = farthest(start) - start;
    let most = 0.05 * along.length_squared();
    places
        .iter()
        .all(|&place| (place - start).cross(along).length() <= most)
}

/// Follows the line in which the face meets the plane. Above and below that line one is inside
/// the outline or not, and every side that leaves the line upwards or downwards changes that.
/// Where both are inside, the line runs through the face. Corners go by their position in the
/// outline.
pub(super) fn lines_across(
    count: usize,
    side: impl Fn(usize) -> i8,
    place: impl Fn(usize) -> DVec3,
) -> Vec<[usize; 2]> {
    let mut on_line: Vec<(f64, usize)> = (0..count)
        .filter(|&at| side(at) == 0)
        .map(|at| (0.0, at))
        .collect();
    let Some(&(_, first)) = on_line.first() else {
        return vec![];
    };
    let start = place(first);
    let ways = on_line.iter().map(|&(_, at)| place(at) - start);
    let longest = |a: DVec3, b: DVec3| match b.length_squared() > a.length_squared() {
        true => b,
        false => a,
    };
    let along = ways.fold(DVec3::ZERO, longest);
    for (distance, at) in &mut on_line {
        *distance = (place(*at) - start).dot(along);
    }
    on_line.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));

    let (mut above, mut below) = (false, false);
    let mut lines = vec![];
    for (number, &(_, at)) in on_line.iter().enumerate() {
        for beside in [(at + 1) % count, (at + count - 1) % count] {
            match side(beside) {
                0 => {}
                1.. => above = !above,
                _ => below = !below,
            }
        }
        if let Some(&(_, next)) = on_line.get(number + 1)
            && above
            && below
        {
            lines.push([at, next]);
        }
    }
    lines
}

/// One line for every part of the outline on the front side, between its two ends.
fn lines_around(outline: &[u32], side: impl Fn(u32) -> i8) -> Vec<[u32; 2]> {
    let count = outline.len();
    let is_front = |at: usize| side(outline[at % count]) > 0;
    let enters = (0..count).filter(|&at| !is_front(at) && is_front(at + 1));
    let line = |start: usize| {
        let mut end = start + 1;
        while is_front(end) {
            end += 1;
        }
        [outline[start], outline[end % count]]
    };
    enters.map(line).filter(|[a, b]| a != b).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cuts a flat outline at `y = 0`. All crossings must be points of it.
    fn cut(outline: &[[f64; 2]]) -> Vec<Vec<u32>> {
        let numbers = (0..outline.len() as u32).collect();
        let place = |point: u32| {
            let [x, y] = outline[point as usize];
            DVec3::new(x, y, 0.0)
        };
        let side = |point: u32| {
            let y = outline[point as usize][1];
            i8::from(y > 0.0) - i8::from(y < 0.0)
        };
        split_by_side(numbers, side, place)
    }

    #[test]
    fn a_comb_loses_its_teeth() {
        // Two teeth above a bar that lies below the line.
        let comb = [
            [0.0, -1.0],
            [5.0, -1.0],
            [5.0, 0.0],
            [5.0, 1.0],
            [4.0, 1.0],
            [4.0, 0.0],
            [3.0, -0.5],
            [2.0, 0.0],
            [2.0, 1.0],
            [0.0, 1.0],
            [0.0, 0.0],
        ];
        let pieces = cut(&comb);
        assert_eq!(pieces.len(), 3);
        assert_eq!(pieces.iter().map(Vec::len).sum::<usize>(), 11 + 4);
    }

    #[test]
    fn a_corner_that_only_touches_the_line_joins_two_cuts() {
        // An hourglass on its side: the upper outline comes down to the line in its middle.
        let outline = [
            [-2.0, -1.0],
            [2.0, -1.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [0.0, 0.0],
            [-2.0, 1.0],
            [-2.0, 0.0],
        ];
        let pieces = cut(&outline);
        assert_eq!(pieces.len(), 3);
        assert!(pieces.iter().any(|piece| piece.len() == 5));
    }

    #[test]
    fn sides_in_the_line_are_no_cuts() {
        // A step: the line runs along its tread and on through the block behind it.
        let step = [
            [0.0, -1.0],
            [3.0, -1.0],
            [3.0, 0.0],
            [3.0, 1.0],
            [1.0, 1.0],
            [1.0, 0.0],
            [0.0, 0.0],
        ];
        let mut pieces = cut(&step);
        pieces.sort();
        assert_eq!(pieces, [vec![2, 3, 4, 5], vec![5, 6, 0, 1, 2]]);
        // Nothing to do beside it.
        assert_eq!(cut(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]).len(), 1);
    }

    #[test]
    fn a_line_over_places_inside_splits_as_well() {
        let mut pieces = Pieces::of(vec![0, 1, 2, 3]);
        assert!(!pieces.split(&[0, 1]) && !pieces.split(&[0, 7]) && !pieces.split(&[0]));
        assert!(pieces.split(&[1, 8, 9, 3]));
        assert_eq!(pieces.into_list(), [[1, 2, 3, 9, 8], [3, 0, 1, 8, 9]]);
    }
}
