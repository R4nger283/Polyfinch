//! A body with straight walls over a flat area whose outlines may touch each other and themselves,
//! as whatever is left after cutting does: see `io/svg.rs`. For simple outlines there is `prism`.
//!
//! Everything lies on a grid of whole numbers and is calculated exactly, so there is never a doubt
//! whether two lines cross. A net of triangles is laid over all of it; what lies inside is kept.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem::take;

use glam::DVec2;
use manifold_rust::linalg::Vec2;
use manifold_rust::robust::cdt;
use manifold_rust::robust::exact::rational::R2;

use super::draft::Draft;
use super::topology::{Sets, Topology};
use crate::error::CoreError;
use crate::mesh::{FaceLook, MeshData};

/// A place on the grid, not more than 2²⁴ away from the middle.
pub(crate) type Spot = [i64; 2];

/// What is thinner than so many steps of the grid is only left over from cutting along the same
/// line twice.
const THINNEST: f64 = 64.0;

/// An end with more corners becomes triangles instead of one face: drawing such a face takes as
/// long as the square of their number.
const MAX_CORNERS: usize = 500;

/// Once is enough to cut all lines where they cross, and once more where one then ends on another.
const MAX_ROUNDS: usize = 8;

/// The triangles that cover an area, counter-clockwise. Corner `3 n + k` is corner k of triangle
/// n, and its side goes from there to the next corner.
pub(crate) struct Stencil {
    spots: Vec<Spot>,
    triangles: Vec<[u32; 3]>,
    /// For the side of every corner the corner whose side runs back along it.
    across: Vec<Option<usize>>,
}

impl Stencil {
    /// The outlines run counter-clockwise around what is filled. `None` if nothing is.
    pub fn new(outlines: &[Vec<Spot>]) -> Result<Option<Self>, CoreError> {
        let lines = untangled(outlines)?;
        let Some(mut net) = Self::over(&lines) else {
            return Ok(None);
        };
        let mut is_in = net.surrounded(&lines);
        net.clean(&mut is_in);
        let kept = net.triangles.iter().zip(is_in);
        net.triangles = kept
            .filter_map(|(it, is_in)| is_in.then_some(*it))
            .collect();
        net.across = neighbours(&net.triangles);
        Ok((!net.triangles.is_empty()).then_some(net))
    }

    /// The lowest and the highest place in both directions.
    pub fn span(&self) -> [Spot; 2] {
        let corners = 0..self.triangles.len() * 3;
        let mut spots = corners.map(|corner| self.spot(corner));
        let first = spots.next().unwrap_or_default();
        spots.fold([first; 2], |[low, high], spot| {
            [
                [low[0].min(spot[0]), low[1].min(spot[1])],
                [high[0].max(spot[0]), high[1].max(spot[1])],
            ]
        })
    }

    /// The lines around the area, each of them closed: counter-clockwise around it, and clockwise
    /// around its holes. Two that touch in a place both go through it, none crosses another.
    pub fn rings(&self) -> Vec<Vec<Spot>> {
        let mut is_seen = vec![false; self.across.len()];
        let mut rings = vec![];
        for first in 0..self.across.len() {
            if self.across[first].is_some() || is_seen[first] {
                continue;
            }
            let mut ring = vec![];
            let mut here = first;
            while !is_seen[here] {
                is_seen[here] = true;
                ring.push(self.spot(here));
                // Around the end of this side, through the area, to the next one without any
                // area behind it.
                here = after(here);
                while let Some(across) = self.across[here] {
                    here = after(across);
                }
            }
            rings.push(ring);
        }
        rings
    }

    /// Stands on the ground (z = 0). Walls look round where they bend only a little; the two ends
    /// are flat.
    pub fn body(&self, place: impl Fn(Spot) -> DVec2, height: f64) -> Result<MeshData, CoreError> {
        let nothing = MeshData::new(vec![], vec![0], vec![])?;
        let topology = Topology::of(&nothing);
        let mut draft = Draft::new(&topology);
        // Where only corners touch, each side has a point of its own.
        let mut fans = Sets::new(self.triangles.len() * 3);
        for (corner, across) in (0..).zip(&self.across) {
            if let &Some(across) = across {
                fans.join(corner as u32, after(across) as u32);
                fans.join(after(corner) as u32, across as u32);
            }
        }
        let mut points = HashMap::new();
        let mut ends_at = |draft: &mut Draft, corner: usize| -> [u32; 2] {
            *points.entry(fans.find(corner as u32)).or_insert_with(|| {
                let at = place(self.spot(corner));
                [0.0, height].map(|z| draft.add_point(at.extend(z).as_vec3().into()))
            })
        };
        for part in self.pieces(&vec![true; self.triangles.len()]) {
            let mut next = BTreeMap::new();
            for corner in part.iter().flat_map(|&it| corners_of(it)) {
                if self.across[corner].is_none() {
                    let [from, to] = [corner, after(corner)].map(|it| ends_at(&mut draft, it));
                    next.insert(from, (to, self.spot(corner)));
                }
            }
            let mut ring_count = 0;
            let mut ring = vec![];
            while let Some((&first, _)) = next.first_key_value() {
                ring_count += 1;
                ring.clear();
                let mut here = first;
                while let Some((there, spot)) = next.remove(&here) {
                    draft.push(&[here[0], there[0], there[1], here[1]], FaceLook::CURVED);
                    ring.push((here, spot));
                    here = there;
                }
            }
            let spots: HashSet<_> = ring.iter().map(|(_, spot)| spot).collect();
            if ring_count == 1 && ring.len() <= MAX_CORNERS && spots.len() == ring.len() {
                let low: Vec<_> = ring.iter().rev().map(|(ends, _)| ends[0]).collect();
                let high: Vec<_> = ring.iter().map(|(ends, _)| ends[1]).collect();
                draft.push(&low, FaceLook::FLAT);
                draft.push(&high, FaceLook::FLAT);
                continue;
            }
            for triangle in part {
                let [a, b, c] = corners_of(triangle).map(|it| ends_at(&mut draft, it));
                draft.push(&[c[0], b[0], a[0]], FaceLook::FLAT);
                draft.push(&[a[1], b[1], c[1]], FaceLook::FLAT);
            }
        }
        Ok(draft.finish()?.mesh)
    }

    /// Triangles over everything and around it: those with one of the first three spots.
    fn over(lines: &Lines) -> Option<Self> {
        let inner = in_rows(lines);
        let far = 8 * (1 + inner.iter().flatten().map(|it| it.abs()).max()?);
        let mut spots = vec![[-far, -far], [far, -far], [0, 2 * far]];
        spots.extend(inner);
        let numbers: HashMap<_, _> = spots.iter().copied().zip(0_usize..).collect();
        let sides: Vec<_> = lines
            .keys()
            .map(|[a, b]| (numbers[a], numbers[b]))
            .collect();
        let exact = |&[x, y]: &Spot| R2::from_vec2(Vec2::new(x as f64, y as f64));
        let places: Vec<_> = spots.iter().map(exact).collect();
        let triangles = cdt::triangulate(&places, &sides).into_iter();
        let triangles: Vec<_> = triangles.map(|it| it.map(|spot| spot as u32)).collect();
        Some(Self {
            across: neighbours(&triangles),
            spots,
            triangles,
        })
    }

    fn spot(&self, corner: usize) -> Spot {
        self.spots[self.triangles[corner / 3][corner % 3] as usize]
    }

    fn is_around(&self, triangle: usize) -> bool {
        self.triangles[triangle].iter().any(|&spot| spot < 3)
    }

    /// For every triangle whether it lies in the area.
    fn surrounded(&self, lines: &Lines) -> Vec<bool> {
        let mut times: Vec<_> = (0..self.triangles.len())
            .map(|it| self.is_around(it).then_some(0))
            .collect();
        let mut open: Vec<_> = (0..times.len()).filter(|&it| times[it].is_some()).collect();
        while let Some(here) = open.pop() {
            for corner in corners_of(here) {
                let Some(there) = self.across[corner].map(|it| it / 3) else {
                    continue;
                };
                if times[there].is_none() {
                    // This triangle is on the left of its own side.
                    let [from, to] = [corner, after(corner)].map(|it| self.spot(it));
                    let more = match from < to {
                        true => lines.get(&[from, to]).copied(),
                        false => lines.get(&[to, from]).map(|times| -times),
                    };
                    times[there] = times[here].map(|times| times - more.unwrap_or(0));
                    open.push(there);
                }
            }
        }
        times
            .iter()
            .map(|it| it.is_some_and(|it| it != 0))
            .collect()
    }

    /// Triangles that hang together along their sides and are all in or all out.
    fn pieces(&self, is_in: &[bool]) -> Vec<Vec<usize>> {
        let mut is_seen = vec![false; is_in.len()];
        let mut pieces = vec![];
        for first in 0..is_in.len() {
            if is_seen[first] {
                continue;
            }
            is_seen[first] = true;
            let mut piece = vec![first];
            let mut at = 0;
            while let Some(&here) = piece.get(at) {
                at += 1;
                for across in corners_of(here)
                    .into_iter()
                    .filter_map(|it| self.across[it])
                {
                    let there = across / 3;
                    if !is_seen[there] && is_in[there] == is_in[here] {
                        is_seen[there] = true;
                        piece.push(there);
                    }
                }
            }
            pieces.push(piece);
        }
        pieces
    }

    /// Threads and slits without a width worth mentioning become like what is around them.
    fn clean(&self, is_in: &mut [bool]) {
        let mut pieces = self.pieces(is_in);
        pieces.retain(|piece| {
            let mut area = 0;
            let mut around = 0.0;
            for corner in piece.iter().flat_map(|&it| corners_of(it)) {
                let [a, b] = [corner, after(corner)].map(|it| self.spot(it));
                area += a[0] * b[1] - a[1] * b[0];
                let across = self.across[corner].map(|it| is_in[it / 3]);
                if across != Some(is_in[corner / 3]) {
                    around += ((b[0] - a[0]) as f64).hypot((b[1] - a[1]) as f64);
                }
            }
            // Twice the area through half the way around is the width of something long.
            area as f64 <= THINNEST * around && !piece.iter().any(|&it| self.is_around(it))
        });
        for triangle in pieces.into_iter().flatten() {
            is_in[triangle] = !is_in[triangle];
        }
    }
}

fn corners_of(triangle: usize) -> [usize; 3] {
    [0, 1, 2].map(|corner| triangle * 3 + corner)
}

/// The next corner of the same triangle.
fn after(corner: usize) -> usize {
    corner - corner % 3 + (corner + 1) % 3
}

fn neighbours(triangles: &[[u32; 3]]) -> Vec<Option<usize>> {
    let corners = 0..triangles.len() * 3;
    let ends = |corner| [corner, after(corner)].map(|it| triangles[it / 3][it % 3]);
    let sides: HashMap<_, _> = corners
        .clone()
        .map(|corner| (ends(corner), corner))
        .collect();
    let across = |corner| {
        let [from, to] = ends(corner);
        sides.get(&[to, from]).copied()
    };
    corners.map(across).collect()
}

/// Lines from the lower to the higher spot, with how many times more the area on their left is
/// surrounded than the one on their right. They meet only in their ends.
type Lines = BTreeMap<[Spot; 2], i32>;

fn untangled(outlines: &[Vec<Spot>]) -> Result<Lines, CoreError> {
    let mut lines = Lines::new();
    for outline in outlines {
        let next = outline.iter().cycle().skip(1);
        for (&a, &b) in outline.iter().zip(next) {
            add(&mut lines, [a, b], 1);
        }
    }
    for _ in 0..MAX_ROUNDS {
        let mut spots = match meetings(&lines) {
            Meetings::Nowhere => return Ok(lines),
            Meetings::AtEnds => vec![],
            Meetings::Crossings(spots) => spots,
        };
        // Where lines cross is rounded, which moves them a little. No line gets to the other side
        // of an end by that, and so crosses the next one, if all of them go through every spot
        // that they pass within half a step: J. D. Hobby, "Practical segment intersection with
        // finite precision output" (1999).
        let reach = i64::from(!spots.is_empty());
        spots.extend(lines.keys().flatten());
        spots.sort_unstable();
        spots.dedup();
        for (line, times) in take(&mut lines) {
            for piece in through(line, &spots, reach).windows(2) {
                add(&mut lines, [piece[0], piece[1]], times);
            }
        }
    }
    Err(CoreError::TooManyFaces)
}

/// All spots on the line from end to end, with `reach` 1 also those half a step beside it.
fn through([from, to]: [Spot; 2], spots: &[Spot], reach: i64) -> Vec<Spot> {
    let way = [to[0] - from[0], to[1] - from[1]];
    let nearest = reach * (way[0].abs() + way[1].abs());
    let [low, high] = rows([from, to]);
    let first = spots.partition_point(|spot| spot[0] < from[0]);
    let beside = spots[first..].iter().take_while(|spot| spot[0] <= to[0]);
    let on = beside.filter(|&&spot| {
        (low..=high).contains(&spot[1]) && 2 * side([from, to], spot).abs() <= nearest
    });
    let mut on: Vec<_> = on.copied().collect();
    on.sort_by_key(|spot| (spot[0] - from[0]) * way[0] + (spot[1] - from[1]) * way[1]);
    on
}

/// A line that runs back along another one takes it away: there is nothing between them.
fn add(lines: &mut Lines, [a, b]: [Spot; 2], times: i32) {
    if a == b || times == 0 {
        return;
    }
    let (line, times) = match a < b {
        true => ([a, b], times),
        false => ([b, a], -times),
    };
    let sum = lines.entry(line).or_default();
    *sum += times;
    if *sum == 0 {
        lines.remove(&line);
    }
}

enum Meetings {
    /// Only where both of them end.
    Nowhere,
    /// Also where only one of them ends.
    AtEnds,
    /// They cross at these spots, as nearly as the grid allows.
    Crossings(Vec<Spot>),
}

fn meetings(lines: &Lines) -> Meetings {
    let lines: Vec<_> = lines.keys().copied().collect();
    let mut crossings = vec![];
    let mut is_ended_on = false;
    for (number, &one) in lines.iter().enumerate() {
        let [low, high] = rows(one);
        // They are sorted by where they begin.
        let later = lines[number + 1..].iter();
        for &two in later.take_while(|two| two[0][0] <= one[1][0]) {
            let [lowest, highest] = rows(two);
            if highest < low || lowest > high {
                continue;
            }
            let of_one = one.map(|at| side(two, at));
            let of_two = two.map(|at| side(one, at));
            let turns = [of_one, of_two].map(|[a, b]| a.signum() * b.signum());
            if turns == [-1, -1] {
                crossings.push(crossing(one, of_one));
            } else if of_one == [0, 0] {
                // Along each other, or one behind the other.
                is_ended_on |= one[1] > two[0];
            } else if turns.contains(&0) && !turns.contains(&1) {
                is_ended_on |= !one.iter().any(|end| two.contains(end));
            }
        }
    }
    match (crossings.is_empty(), is_ended_on) {
        (true, false) => Meetings::Nowhere,
        (true, true) => Meetings::AtEnds,
        (false, _) => Meetings::Crossings(crossings),
    }
}

/// `sides`: of both ends, seen from the line that crosses this one. Rounded exactly.
fn crossing([from, to]: [Spot; 2], sides: [i64; 2]) -> Spot {
    let [part, rest] = sides.map(|side| i128::from(side.abs()));
    let whole = 2 * (part + rest);
    [0, 1].map(|axis| {
        let way = i128::from(to[axis] - from[axis]);
        from[axis] + (2 * way * part + part + rest).div_euclid(whole) as i64
    })
}

/// The lowest and the highest place of a line, across the order in which lines are sorted.
fn rows([a, b]: [Spot; 2]) -> [i64; 2] {
    [a[1].min(b[1]), a[1].max(b[1])]
}

/// Twice the area between the line and the spot, positive on the left of the line.
fn side([a, b]: [Spot; 2], at: Spot) -> i64 {
    (b[0] - a[0]) * (at[1] - a[1]) - (b[1] - a[1]) * (at[0] - a[0])
}

/// All ends of the lines, to and fro in rows: each is looked for from the one before.
fn in_rows(lines: &Lines) -> Vec<Spot> {
    let mut spots: Vec<_> = lines.keys().flatten().copied().collect();
    spots.sort_unstable();
    spots.dedup();
    let (Some(&[left, _]), Some(&[right, _])) = (spots.first(), spots.last()) else {
        return spots;
    };
    let rows = (spots.len() as f64 / 2.0).sqrt().ceil() as i64;
    let width = (right - left) / rows + 1;
    spots.sort_by_key(|&[x, y]| {
        let row = (x - left) / width;
        (row, if row % 2 == 0 { y } else { -y }, x)
    });
    spots
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::{ends, is_closed};

    /// In hundreds of steps, so that nothing counts as a leftover.
    fn body(outlines: &[&[Spot]]) -> Option<MeshData> {
        let outlines: Vec<Vec<Spot>> = outlines
            .iter()
            .map(|it| it.iter().map(|at| at.map(|it| it * 100)).collect())
            .collect();
        let stencil = Stencil::new(&outlines).unwrap()?;
        let place = |[x, y]: Spot| DVec2::new(x as f64, y as f64) / 100.0;
        Some(stencil.body(place, 1.0).unwrap())
    }

    /// The area of both ends, and how many faces there are.
    fn measured(outlines: &[&[Spot]]) -> (f64, usize) {
        let mesh = body(outlines).unwrap();
        assert!(is_closed(&mesh));
        let [up, down] = ends(&mesh);
        assert!((up - down).abs() < 1e-6, "{up} {down}");
        (up, mesh.face_count())
    }

    const SQUARE: &[Spot] = &[[0, 0], [60, 0], [60, 60], [0, 60]];

    #[test]
    fn a_simple_outline_has_one_face_at_each_end() {
        assert_eq!(measured(&[SQUARE]), (3600.0, 6));
        let star: &[Spot] = &[[0, 0], [30, 20], [60, 0], [40, 30], [60, 60], [30, 40]];
        assert_eq!(measured(&[star]).1, 8);
    }

    #[test]
    fn holes_may_touch_the_outline_and_each_other() {
        // On a side, in a corner, and each other in a row.
        let on_a_side: &[Spot] = &[[30, 0], [20, 10], [40, 10]];
        assert_eq!(measured(&[SQUARE, on_a_side]).0, 3500.0);
        let in_a_corner: &[Spot] = &[[0, 0], [10, 20], [20, 10]];
        assert_eq!(measured(&[SQUARE, in_a_corner]).0, 3450.0);
        let chain: [&[Spot]; 3] = [
            &[[30, 0], [20, 10], [30, 20], [40, 10]],
            &[[30, 20], [20, 30], [30, 40], [40, 30]],
            &[[30, 40], [20, 50], [30, 60], [40, 50]],
        ];
        // They cut it in two.
        let [one, two, three] = chain;
        assert_eq!(measured(&[SQUARE, one, two, three]).0, 3000.0);
        // A hole that touches the outline in three places leaves three pieces.
        let three_times: &[Spot] = &[[0, 0], [30, 60], [60, 0]];
        assert_eq!(measured(&[SQUARE, three_times]), (1800.0, 2 * 5));
    }

    #[test]
    fn what_touches_only_in_a_corner_stays_two_bodies() {
        let other: &[Spot] = &[[60, 60], [90, 60], [90, 90], [60, 90]];
        let mesh = body(&[SQUARE, other]).unwrap();
        assert!(is_closed(&mesh));
        assert_eq!((mesh.face_count(), mesh.point_count()), (12, 16));
    }

    #[test]
    fn outlines_that_cross_are_cut_there() {
        let bow: &[Spot] = &[[0, 0], [60, 60], [60, 0], [0, 60]];
        // One half runs the other way around and is filled as well.
        assert_eq!(measured(&[bow]).0, 1800.0);
        let beside: &[Spot] = &[[30, 30], [90, 30], [90, 90], [30, 90]];
        assert_eq!(measured(&[SQUARE, beside]).0, 3600.0 + 3600.0 - 900.0);
    }

    #[test]
    fn bodies_beside_each_other_have_no_wall_between_them() {
        let beside: &[Spot] = &[[60, 0], [90, 0], [90, 60], [60, 60]];
        let (area, _) = measured(&[SQUARE, beside]);
        assert_eq!(area, 5400.0);
        // The end of one lies in the middle of a side of the other.
        let higher: &[Spot] = &[[60, 20], [90, 20], [90, 80], [60, 80]];
        assert_eq!(measured(&[SQUARE, higher]).0, 5400.0);
    }

    #[test]
    fn leftovers_without_a_width_go_away() {
        let steps = |outlines: &[Vec<Spot>]| {
            let stencil = Stencil::new(outlines).unwrap();
            stencil.map(|it| {
                it.body(|[x, y]| DVec2::new(x as f64, y as f64), 1.0)
                    .unwrap()
            })
        };
        let square = |from: i64, to: i64| vec![[from, 0], [to, 0], [to, 9000], [from, 9000]];
        assert_eq!(steps(&[square(0, 20)]), None);
        assert_eq!(steps(&[vec![[0, 0], [9000, 0]]]), None);
        assert_eq!(steps(&[]), None);
        // A slit in the middle of a body is closed.
        let slit = vec![[4000, 1000], [4000, 8000], [4010, 8000], [4010, 1000]];
        let mesh = steps(&[square(0, 9000), slit]).unwrap();
        assert_eq!(ends(&mesh)[0], 9000.0 * 9000.0);
    }

    #[test]
    fn an_end_with_very_many_corners_becomes_triangles() {
        let circle = |count: i64| -> Vec<Spot> {
            let at = |number: i64| std::f64::consts::TAU * number as f64 / count as f64;
            let spot = |number| [at(number).cos(), at(number).sin()].map(|it| (it * 1e6) as i64);
            (0..count).map(spot).collect()
        };
        for (count, faces) in [(400, 402), (4000, 4000 + 2 * 3998)] {
            let stencil = Stencil::new(&[circle(count)]).unwrap().unwrap();
            let mesh = stencil
                .body(|[x, y]| DVec2::new(x as f64, y as f64) / 1e6, 1.0)
                .unwrap();
            assert!(is_closed(&mesh));
            assert_eq!(mesh.face_count(), faces);
        }
    }
}
