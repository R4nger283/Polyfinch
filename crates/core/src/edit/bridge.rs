//! A bridge of new faces between two lines of edges, or between two faces that it opens.

use std::collections::{HashMap, HashSet};

use glam::DVec3;

use super::draft::Draft;
use super::fill::lines;
use super::merge::sorted;
use super::overlap::outline;
use super::space::{area_normal, exact, shows_front};
use super::subdivide::{MAX_CUTS, MAX_FACES};
use super::{Outcome, Work};
use crate::error::CoreError;
use crate::mesh::FaceLook;

/// How many places are compared to find out which points belong opposite each other.
const SAMPLES: usize = 64;

/// `cuts` more lines run around the bridge between its ends; `twist` turns one end by so many
/// points.
pub(crate) fn bridge(work: &Work, cuts: u32, twist: i32) -> Result<Outcome, CoreError> {
    let (topology, marks) = (work.topology, &work.marks);
    if cuts > MAX_CUTS {
        return Err(CoreError::CutsOutOfRange { max: MAX_CUTS });
    }
    // Selected faces make room for the bridge; only their rim is left.
    let is_inside = |edge: u32| {
        let sides = topology.sides(edge);
        let mut faces = sides.iter().map(|&side| topology.face(side));
        sides.len() > 1 && faces.all(|face| marks.has_face(face))
    };
    let lines_of = |work: &Work| lines(work, &|edge| work.marks.has_edge(edge) && !is_inside(edge));
    let all = lines_of(work).ok_or(CoreError::CannotBridge)?;
    // One bridge on each side of the mirror, or the two halves of one that runs along it.
    let is_own = |line: &Vec<u32>| {
        let images: Option<Vec<_>> = line.iter().map(|&point| work.image(point)).collect();
        images.is_some_and(|images| sorted(&images) == sorted(line))
    };
    let count = all.closed.len() + all.open.len();
    let is_one_bridge = count == 2;
    // Two lines that are each other's image have one bridge, from side to side.
    let has_halves = match is_one_bridge {
        true => all.closed.iter().chain(&all.open).all(is_own),
        false => count == 4,
    };
    let half = work.leading_half().and_then(|half| lines_of(&half));
    let half = half.filter(|half| {
        let mut points = half.closed.iter().chain(&half.open).flatten();
        has_halves
            && matches!((half.closed.len(), half.open.len()), (2, 0) | (0, 2))
            && points.all(|&point| work.image(point).is_some())
    });
    let is_halved = half.is_some();
    let is_tube = all.open.is_empty();
    let lines = half.unwrap_or(all);
    let (first, second, is_closed) = match (&lines.closed[..], &lines.open[..]) {
        ([first, second], []) => (first, second, true),
        ([], [first, second]) => (first, second, false),
        _ => return Err(CoreError::CannotBridge),
    };
    if is_halved && is_tube && !is_closed && twist != 0 {
        return Err(CoreError::NotWithMirror);
    }
    let sides = if is_halved { 2 } else { 1 };
    let faces = (first.len() + second.len()) as u64 * sides;
    if faces * u64::from(cuts + 1) > MAX_FACES {
        return Err(CoreError::TooManyFaces);
    }

    let first_votes = votes(work, first);
    let agree = first_votes * votes(work, second);
    let mut second = opposite(work, first, second, is_closed, agree);
    if is_closed {
        let count = second.len() as i64;
        second.rotate_left(i64::from(twist).rem_euclid(count) as usize);
    }
    let mut rungs = rungs(work, first, &second, is_closed);
    if is_closed && let Some(&start) = rungs.first() {
        rungs.push(start);
    }
    if !is_halved && !is_even(work, &rungs) {
        return Err(CoreError::NotWithMirror);
    }

    let mut seen: HashMap<_, _> = (0..topology.mesh.face_count() as u32)
        .filter(|&face| !marks.has_face(face))
        .map(|face| (outline(topology.points(face)).0, face))
        .collect();
    // Where a face lies between two rungs already, another one would only cover it.
    let covered = |pair: &[[u32; 2]]| {
        let between = between(&pair[0], &pair[1]);
        seen.get(&outline(&between).0).copied()
    };
    let is_free = |pair: &&[[u32; 2]]| covered(pair).is_none();
    let image = |rung: &[u32; 2]| Some([work.image(rung[0])?, work.image(rung[1])?]);
    let images: Vec<_> = rungs.iter().filter_map(image).collect();
    let mut gaps: Vec<_> = rungs.windows(2).filter(is_free).collect();
    let first_image = gaps.len();
    if is_halved {
        gaps.extend(images.windows(2).filter(is_free));
    }
    // Between two faces that make room nothing is left that it could close: it goes as well.
    let goes = |pair: &[[u32; 2]]| {
        covered(pair).filter(|&face| is_beside_room(work, face, pair[0], pair[1]))
    };
    let pairs = rungs.windows(2).chain(images.windows(2));
    let goes: HashSet<_> = pairs.filter_map(goes).collect();

    let mut draft = Draft::new(topology);
    let mut inside: HashMap<[u32; 2], Vec<u32>> = HashMap::new();
    for rung in gaps.iter().copied().flatten() {
        inside.entry(*rung).or_insert_with(|| {
            let [from, to] = rung.map(|point| exact(draft.point(point)));
            let old = topology.edge_between(rung[0], rung[1]);
            let places = (1..=cuts).map(|step| {
                let place = from.lerp(to, f64::from(step) / f64::from(cuts + 1));
                let place = place.as_vec3().into();
                match old {
                    Some(edge) => draft.add_point_on(topology.ends(edge), place),
                    None => draft.add_point(place),
                }
            });
            places.collect()
        });
    }
    keep_the_others(work, &mut draft, &inside, &goes);

    // The new faces run along the first line forwards and along the second one backwards.
    let mut outlines = vec![];
    for (number, pair) in gaps.into_iter().enumerate() {
        let row = |rung: [u32; 2]| [&rung[..1], &inside[&rung], &rung[1..]].concat();
        let (low, high) = (row(pair[0]), row(pair[1]));
        for (low, high) in low.windows(2).zip(high.windows(2)) {
            let mut corners = between(low, high);
            // Seen in the mirror the order is the other way around.
            if number >= first_image {
                corners.reverse();
            }
            outlines.push(corners);
        }
    }
    let is_right = match first_votes - votes(work, &second) {
        // Two bridges both follow the one on the leading side.
        0 if is_halved && !is_one_bridge => {
            let leading = &outlines[..first_image * (cuts as usize + 1)];
            looks_outwards(&draft, work, leading, is_closed)
        }
        0 => looks_outwards(&draft, work, &outlines, is_tube),
        wish => wish > 0,
    };
    let look = FaceLook::between(
        [first, &second]
            .into_iter()
            .flat_map(|line| beside(work, line)),
    );
    let first_new = draft.face_count();
    for mut corners in outlines {
        let number = draft.face_count();
        if corners.len() > 2 && seen.insert(outline(&corners).0, number).is_none() {
            if !is_right {
                corners.reverse();
            }
            draft.push(&corners, look);
        }
    }
    let new: Vec<_> = (first_new..draft.face_count()).collect();
    if new.is_empty() {
        return Err(CoreError::CannotBridge);
    }
    Ok(Outcome::with_faces(draft.finish()?.mesh, new, work.kind))
}

/// Whether the bridge is its own mirror image: every face between two rungs has to be there in the
/// mirror as well, and to look the same way. Points without a mirror image do not count.
fn is_even(work: &Work, rungs: &[[u32; 2]]) -> bool {
    if work.mirror.is_none() {
        return true;
    }
    let faces: HashSet<_> = rungs.windows(2).map(|pair| [pair[0], pair[1]]).collect();
    let image = |rung: [u32; 2]| match rung.map(|point| work.image(point)) {
        [Some(a), Some(b)] => Some([a, b]),
        _ => None,
    };
    let has_none = |rung: [u32; 2]| rung.iter().all(|&point| work.image(point).is_none());
    faces
        .iter()
        .all(|&[rung, next]| match [rung, next].map(image) {
            [Some([a, b]), Some([c, d])] => {
                // Either both lines run through the mirror, and there the other way along; or each is
                // the image of the other one.
                faces.contains(&[[c, d], [a, b]])
                    || faces.contains(&[[b, a], [d, c]])
                    || [[a, b], [c, d]] == [rung, next]
            }
            images => [rung, next]
                .iter()
                .zip(images)
                .all(|(&rung, image)| image.is_some() || has_none(rung)),
        })
}

/// The corners of a face between two edges. They may share an end.
fn between(low: &[u32], high: &[u32]) -> Vec<u32> {
    let mut corners = vec![low[0], high[0], high[1], low[1]];
    corners.dedup();
    if corners.first() == corners.last() {
        corners.pop();
    }
    corners
}

/// Whether a face between two rungs has a selected one next to it at both ends of them.
fn is_beside_room(work: &Work, face: u32, from: [u32; 2], to: [u32; 2]) -> bool {
    let topology = work.topology;
    from.into_iter().zip(to).all(|(a, b)| {
        let sides = topology.edge_between(a, b);
        let sides = sides.map_or(&[][..], |edge| topology.sides(edge));
        let start = |is_meant: &dyn Fn(u32) -> bool| {
            let side = sides.iter().find(|&&side| is_meant(topology.face(side)));
            side.map(|&side| topology.point(side))
        };
        // They look to the same side of the surface if they run along the edge in opposite ways.
        let (own, other) = (
            start(&|it| it == face),
            start(&|it| work.marks.has_face(it)),
        );
        a == b || other.is_some() && own != other
    })
}

/// What is not selected stays, except for what `goes`. Where the bridge runs along an edge that
/// was there before, that edge gets the same points, so that nothing comes apart.
fn keep_the_others(
    work: &Work,
    draft: &mut Draft,
    inside: &HashMap<[u32; 2], Vec<u32>>,
    goes: &HashSet<u32>,
) {
    let topology = work.topology;
    let between = |a: u32, b: u32| -> Vec<u32> {
        match (inside.get(&[a, b]), inside.get(&[b, a])) {
            (Some(points), _) => points.clone(),
            (None, Some(points)) => points.iter().rev().copied().collect(),
            (None, None) => vec![],
        }
    };
    for face in 0..topology.mesh.face_count() as u32 {
        if work.marks.has_face(face) || goes.contains(&face) {
            continue;
        }
        let mut corners = vec![];
        for corner in topology.corners(face) {
            let (from, to) = (
                topology.point(corner),
                topology.point(topology.next(corner)),
            );
            corners.push(from);
            corners.extend(between(from, to));
        }
        draft.push(&corners, topology.mesh.face_look(face as usize));
    }
    for &[a, b] in topology.mesh.loose_edges() {
        let line = [vec![a], between(a, b), vec![b]].concat();
        for part in line.windows(2) {
            draft.add_edge(part[0], part[1]);
        }
    }
}

/// The faces that stay and run along a line: positive if a new face beside them has to follow
/// the line forwards.
fn votes(work: &Work, line: &[u32]) -> i64 {
    let topology = work.topology;
    let pairs = line.windows(2);
    let pairs = pairs.filter_map(|pair| Some((pair[0], topology.edge_between(pair[0], pair[1])?)));
    pairs
        .map(|(from, edge)| {
            let sides = topology.sides(edge).iter().copied();
            let mut left = sides.filter(|&side| !work.marks.has_face(topology.face(side)));
            match (left.next(), left.next()) {
                (Some(side), None) if topology.point(side) == from => -1,
                (Some(_), None) => 1,
                _ => 0,
            }
        })
        .sum()
}

/// The looks of the faces along a line, without those that go.
fn beside(work: &Work, line: &[u32]) -> Vec<FaceLook> {
    let topology = work.topology;
    let edges = line.windows(2);
    let edges = edges.filter_map(|pair| topology.edge_between(pair[0], pair[1]));
    let sides = edges.flat_map(|edge| topology.sides(edge));
    let faces = sides.map(|&side| topology.face(side));
    let faces = faces.filter(|&face| !work.marks.has_face(face));
    let looks = faces.map(|face| topology.mesh.face_look(face as usize));
    looks.collect()
}

/// The second line in the direction, and if it is closed from the point, that suits the first
/// one best. `votes` is negative if their faces want it to run as it does, positive if they want
/// it the other way round.
fn opposite(work: &Work, first: &[u32], second: &[u32], is_closed: bool, votes: i64) -> Vec<u32> {
    let places = |line: &[u32]| -> Vec<DVec3> { line.iter().map(|&it| work.place(it)).collect() };
    let (from, count) = (places(first), second.len());
    let samples = SAMPLES.min(from.len().max(count));
    let best = |line: &[u32]| {
        let to = places(line);
        let cost = |shift: usize| -> f64 {
            let pairs = (0..samples).map(|sample| {
                if is_closed {
                    let there = (shift + sample * count / samples) % count;
                    return (sample * from.len() / samples, there);
                }
                let last = (samples - 1).max(1);
                let along = |count: usize| sample * (count - 1) / last;
                (along(from.len()), along(count))
            });
            pairs.map(|(a, b)| from[a].distance(to[b])).sum()
        };
        let shifts = if is_closed { count } else { 1 };
        let costs = (0..shifts).map(|shift| (cost(shift), shift));
        let best = costs.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        best.unwrap_or_default()
    };
    let turned: Vec<_> = second.iter().rev().copied().collect();
    let (straight, back) = (best(second), best(&turned));
    // What the faces want counts, unless the bridge would cross itself: then one of the ends is
    // inside out.
    let is_turned = match votes {
        0 => back.0 < straight.0,
        1.. => back.0 <= 1.5 * straight.0,
        _ => back.0 * 1.5 < straight.0,
    };
    let (mut line, shift) = match is_turned {
        true => (turned, back.1),
        false => (second.to_vec(), straight.1),
    };
    if is_closed {
        line.rotate_left(shift);
    }
    line
}

/// Which points are joined, one pair after the other; between two pairs lies one face. Lines
/// with the same number of points are joined one to one, others by the way along them.
fn rungs(work: &Work, first: &[u32], second: &[u32], is_closed: bool) -> Vec<[u32; 2]> {
    let along = |line: &[u32]| -> Vec<f64> {
        let close = line.first().filter(|_| is_closed);
        let places = line.iter().chain(close).map(|&point| work.place(point));
        let places: Vec<_> = places.collect();
        let mut way = 0.0;
        let mut ways = vec![0.0];
        for pair in places.windows(2) {
            way += pair[0].distance(pair[1]);
            ways.push(way);
        }
        let whole = if way > 0.0 { way } else { 1.0 };
        ways.iter().map(|way| way / whole).collect()
    };
    let (a, b) = (along(first), along(second));
    let (mut i, mut j) = (0, 0);
    let mut rungs = vec![];
    loop {
        rungs.push([first[i % first.len()], second[j % second.len()]]);
        match (a.get(i + 1), b.get(j + 1)) {
            (None, None) => break,
            (Some(_), None) => i += 1,
            (None, Some(_)) => j += 1,
            (Some(next), Some(other)) => {
                let step = (next - a[i]).min(other - b[j]);
                let is_even = a.len() == b.len() || (next - other).abs() <= 0.25 * step;
                if is_even || next < other {
                    i += 1;
                }
                if is_even || other <= next {
                    j += 1;
                }
            }
        }
    }
    if is_closed {
        rungs.pop();
    }
    rungs
}

/// Without neighbours a tube shows its outside, and a sheet faces up or to the front.
fn looks_outwards(draft: &Draft, work: &Work, outlines: &[Vec<u32>], is_closed: bool) -> bool {
    let place = |point: &u32| work.space.to_world(draft.point(*point));
    let faces: Vec<(DVec3, DVec3)> = outlines
        .iter()
        .map(|outline| {
            let corners: Vec<_> = outline.iter().map(place).collect();
            let middle = corners.iter().sum::<DVec3>() / corners.len() as f64;
            (middle, area_normal(&corners))
        })
        .collect();
    let middle = faces.iter().map(|(middle, _)| *middle).sum::<DVec3>() / faces.len() as f64;
    let outwards = |(place, normal): &(DVec3, DVec3)| (*place - middle).dot(*normal);
    let outwards: Vec<_> = faces.iter().map(outwards).collect();
    let (sum, size) = (
        outwards.iter().sum::<f64>(),
        outwards.iter().map(|part| part.abs()).sum::<f64>(),
    );
    if is_closed && sum.abs() > 0.1 * size && size > 0.0 {
        return sum > 0.0;
    }
    shows_front(faces.iter().map(|(_, normal)| *normal).sum())
}
