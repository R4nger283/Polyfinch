//! Cuts a ring out of the inside of a face. A face has no holes, so what is left around the ring
//! becomes two faces that meet along two lines from the ring to the outline.

use glam::DVec2;

use super::slice::crosses;

/// A line from a corner of the outline to one of the ring; both go by their position.
pub(super) type Way = [usize; 2];

/// So many lines are tried; only faces that hardly leave any room need more than a few.
const MOST_TRIES: usize = 20_000;

/// The two lines for a ring that lies completely inside the outline: the shortest one, and
/// another one from about the opposite side of the ring. `None` if the ring crosses or touches
/// itself, or if there is no room.
pub(super) fn ways_out(outline: &[DVec2], ring: &[DVec2], near: f64) -> Option<[Way; 2]> {
    let clear = |line: [DVec2; 2]| is_clear(line, outline, near) && is_clear(line, ring, near);
    if !sides(ring).all(|side| is_clear(side, ring, near)) || area(ring).abs() <= near * near {
        return None;
    }
    let line = |[from, to]: Way| [outline[from], ring[to]];
    let ways = (0..outline.len()).flat_map(|from| (0..ring.len()).map(move |to| [from, to]));
    let mut ways: Vec<_> = ways
        .map(|way| (line(way)[0].distance(line(way)[1]), way))
        .collect();
    let first = nearest(&mut ways, |way| clear(line(way)))?;

    // How far along the ring each of its corners is.
    let mut around = vec![0.0];
    for [a, b] in sides(ring) {
        around.push(around[around.len() - 1] + a.distance(b));
    }
    let whole = around[ring.len()];
    for (away, [_, to]) in &mut ways {
        let apart = (around[*to] - around[first[1]]).abs();
        *away -= apart.min(whole - apart);
    }
    ways.retain(|(_, [from, to])| *from != first[0] && *to != first[1]);
    let second = nearest(&mut ways, |way| {
        clear(line(way)) && !crosses(line(first), line(way))
    })?;
    Some([first, second])
}

fn nearest(ways: &mut [(f64, Way)], is_free: impl Fn(Way) -> bool) -> Option<Way> {
    ways.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut tried = ways.iter().take(MOST_TRIES).map(|(_, way)| *way);
    tried.find(|way| is_free(*way))
}

/// The ring itself, and the two faces around it. All of them run in the direction of the outline.
/// `is_turned`: the ring runs the other way round.
pub(super) fn cut_out(
    outline: &[u32],
    ring: &[u32],
    ways: [Way; 2],
    is_turned: bool,
) -> [Vec<u32>; 3] {
    let mut ring = ring.to_vec();
    let mut ways = ways;
    if is_turned {
        ring.reverse();
        ways = ways.map(|[from, to]| [from, ring.len() - 1 - to]);
    }
    let along = |points: &[u32], start: usize, end: usize| {
        let steps = (end + points.len() - start) % points.len();
        let points = (start..=start + steps).map(|at| points[at % points.len()]);
        points.collect::<Vec<_>>()
    };
    let beside = |[start, end]: [Way; 2]| {
        let mut face = along(outline, start[0], end[0]);
        face.extend(along(&ring, start[1], end[1]).into_iter().rev());
        face
    };
    let [first, second] = ways;
    let around = [beside([first, second]), beside([second, first])];
    let [one, other] = around;
    [ring, one, other]
}

/// More than 0 if it runs counter-clockwise.
pub(super) fn area(outline: &[DVec2]) -> f64 {
    let start = outline.first().copied().unwrap_or_default();
    let parts = sides(outline).map(|[a, b]| (a - start).perp_dot(b - start));
    parts.sum::<f64>() / 2.0
}

fn sides(outline: &[DVec2]) -> impl Iterator<Item = [DVec2; 2]> + '_ {
    let next = outline.iter().cycle().skip(1);
    outline.iter().zip(next).map(|(&a, &b)| [a, b])
}

/// Whether a line meets an outline nowhere but in its own ends.
fn is_clear(line: [DVec2; 2], outline: &[DVec2], near: f64) -> bool {
    let is_met = outline.iter().any(|&point| touches(line, point, near));
    !is_met && !sides(outline).any(|side| crosses(line, side))
}

/// Whether a point lies on a line, but is not one of its ends.
pub(super) fn touches([a, b]: [DVec2; 2], point: DVec2, near: f64) -> bool {
    let along = b - a;
    let share = (point - a).dot(along) / along.length_squared();
    point != a && point != b && a.lerp(b, share.clamp(0.0, 1.0)).distance(point) <= near
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: [DVec2; 4] = [
        DVec2::new(0.0, 0.0),
        DVec2::new(4.0, 0.0),
        DVec2::new(4.0, 4.0),
        DVec2::new(0.0, 4.0),
    ];

    fn window(places: &[[f64; 2]]) -> Vec<DVec2> {
        places.iter().copied().map(DVec2::from).collect()
    }

    #[test]
    fn a_window_is_joined_to_opposite_corners() {
        let ring = window(&[[1.0, 1.0], [3.0, 1.0], [3.0, 3.0], [1.0, 3.0]]);
        let ways = ways_out(&SQUARE, &ring, 1e-6).unwrap();
        assert_eq!(ways, [[0, 0], [2, 2]]);
        let faces = cut_out(&[0, 1, 2, 3], &[4, 5, 6, 7], ways, false);
        let around = [vec![0, 1, 2, 6, 5, 4], vec![2, 3, 0, 4, 7, 6]];
        assert_eq!(
            faces,
            [vec![4, 5, 6, 7], around[0].clone(), around[1].clone()]
        );
        // Drawn the other way round it is the same.
        let turned: Vec<_> = ring.into_iter().rev().collect();
        let ways = ways_out(&SQUARE, &turned, 1e-6).unwrap();
        assert_eq!(ways, [[0, 3], [2, 1]]);
        assert_eq!(cut_out(&[0, 1, 2, 3], &[7, 6, 5, 4], ways, true), faces);
    }

    #[test]
    fn a_ring_that_touches_itself_is_refused() {
        let eight = window(&[[1.0, 1.0], [3.0, 3.0], [3.0, 1.0], [1.0, 3.0]]);
        // There and back on the same line, with and without some width beside it.
        let flat = window(&[[1.0, 1.0], [2.0, 1.0], [3.0, 1.0]]);
        let spike = window(&[[1.0, 1.0], [3.0, 1.0], [2.0, 1.0], [2.0, 3.0]]);
        for ring in [eight, flat, spike] {
            assert_eq!(ways_out(&SQUARE, &ring, 1e-6), None);
        }
    }

    #[test]
    fn lines_do_not_leave_a_face_that_bends_inwards() {
        // A U with the ring in its left arm: the nearest corners are across the gap.
        let outline = window(&[
            [0.0, 0.0],
            [5.0, 0.0],
            [5.0, 9.0],
            [2.4, 9.0],
            [2.4, 1.0],
            [2.0, 1.0],
            [2.0, 9.0],
            [0.0, 9.0],
        ]);
        let ring = window(&[[0.5, 4.0], [1.8, 4.0], [1.8, 6.0], [0.5, 6.0]]);
        let [first, second] = ways_out(&outline, &ring, 1e-6).unwrap();
        for [from, _] in [first, second] {
            assert!([0, 5, 6, 7].contains(&from), "{from}");
        }
    }
}
