//! Changing the shape of what is selected without changing how it hangs together: leaning
//! over, along the surface, evened out, towards a ball, or at random.

use glam::DVec3;

use super::find::checked_value;
use super::mirror::flipped;
use super::space::exact;
use super::{Outcome, Soft, Work};
use crate::arrange::Axis;
use crate::error::CoreError;
use crate::shapes::{SIZE_RANGE, ShapeError};

const MAX_REPEATS: u32 = 100;
/// In degrees. Beyond that everything would fly off.
const MAX_LEAN: u32 = 89;

/// Moves every point along one axis of the world, the farther the higher it lies above `pivot` on
/// the other one, so that an upright line leans over by `angle` in radians.
pub(crate) fn shear(
    work: &Work,
    along: Axis,
    up: Axis,
    angle: f32,
    pivot: [f32; 3],
    soft: Option<Soft>,
) -> Result<Outcome, CoreError> {
    if along == up {
        return Err(CoreError::SameAxis);
    }
    let (angle, pivot) = (f64::from(angle), exact(pivot));
    // A bit more, because an `f32` cannot hold every angle.
    if angle.is_nan() || angle.abs().to_degrees() > f64::from(MAX_LEAN) + 1e-4 {
        return Err(CoreError::LeanOutOfRange { max: MAX_LEAN });
    }
    if !pivot.is_finite() {
        return Err(CoreError::ObjectOutOfRange);
    }
    let [along, up] = [along, up].map(|axis| DVec3::AXES[axis as usize]);
    let shares = shares(work, soft)?;
    formed(work, &shares, |_, place, share| {
        let height = (work.space.to_world_exact(place) - pivot).dot(up);
        place + work.space.shift(along * (height * angle.tan() * share))
    })
}

/// Moves every point to where the surface around it goes when that moves to its front by
/// `distance` in metres.
pub(crate) fn inflate(
    work: &Work,
    distance: f32,
    soft: Option<Soft>,
) -> Result<Outcome, CoreError> {
    let distance = f64::from(distance);
    if !distance.is_finite() {
        return Err(CoreError::ObjectOutOfRange);
    }
    let topology = work.topology;
    let shares = shares(work, soft)?;
    formed(work, &shares, |point, place, share| {
        let around = topology.corners_at(point);
        let is_marked = |corner: &&u32| work.marks.has_face(topology.face(**corner));
        let marked: Vec<_> = around.iter().filter(is_marked).copied().collect();
        let way = match marked.is_empty() {
            true => work.even_way(around),
            false => work.even_way(&marked),
        };
        place + work.space.shift(way * distance * share)
    })
}

/// Moves every point towards the middle of its neighbours, `repeats` times. Points of an open
/// rim stay, or with `rim` move between their neighbours on it.
pub(crate) fn relax(
    work: &Work,
    strength: f32,
    repeats: u32,
    rim: bool,
    soft: Option<Soft>,
) -> Result<Outcome, CoreError> {
    let strength = checked_value(strength, 0.0, 1.0)?;
    if !(1..=MAX_REPEATS).contains(&repeats) {
        let (min, max) = (1.0, MAX_REPEATS as f32);
        return Err(CoreError::ValueOutOfRange { min, max });
    }
    let shares = shares(work, soft)?;
    // Points between which each one is evened out.
    let moving: Vec<_> = (0..)
        .zip(&shares)
        .filter(|&(_, &share)| share > 0.0)
        .map(|(point, share)| (point, share * strength, held_by(work, point, rim)))
        .filter(|(_, _, near)| !near.is_empty())
        .collect();
    let points = work.topology.mesh.points().iter();
    let mut places: Vec<_> = points.map(|&point| exact(point)).collect();
    for _ in 0..repeats {
        // All at once, so that the order does not matter.
        let next = moving.iter().map(|(point, share, near)| {
            let sum: DVec3 = near.iter().map(|&it| places[it as usize]).sum();
            places[*point as usize].lerp(sum / near.len() as f64, *share)
        });
        let next: Vec<_> = next.collect();
        for ((point, ..), place) in moving.iter().zip(next) {
            places[*point as usize] = place;
        }
    }
    formed(work, &shares, |point, _, _| places[point as usize])
}

/// The points between which this one belongs; none if it stays where it is.
fn held_by(work: &Work, point: u32, rim: bool) -> Vec<u32> {
    let topology = work.topology;
    let near = |is_meant: &dyn Fn(usize) -> bool| -> Vec<u32> {
        let edges = topology.edges_at(point).iter().copied();
        let edges = edges.filter(|&edge| is_meant(topology.sides(edge).len()));
        edges
            .map(|edge| topology.ends(edge))
            .map(|[a, b]| if a == point { b } else { a })
            .collect()
    };
    let on_rim = near(&|faces| faces != 0 && faces != 2);
    if !on_rim.is_empty() {
        // Where several rims meet, none of them leads on.
        return if rim && on_rim.len() == 2 {
            on_rim
        } else {
            vec![]
        };
    }
    let on_surface = near(&|faces| faces == 2);
    if !on_surface.is_empty() {
        return on_surface;
    }
    // The end of a wire stays, too.
    let on_wire = near(&|_| true);
    if on_wire.len() > 1 { on_wire } else { vec![] }
}

/// Moves every point towards the ball around the middle of all of them, as large as they are far
/// from it on average. With a mirror each side becomes its own ball, unless they hang together.
pub(crate) fn to_sphere(work: &Work, share: f32, soft: Option<Soft>) -> Result<Outcome, CoreError> {
    let amount = checked_value(share, 0.0, 1.0)?;
    let shares = shares(work, soft)?;
    let (topology, space) = (work.topology, work.space);
    let place = |point: u32| exact(topology.mesh.points()[point as usize]);
    let mut marked = work.marks.point_list();
    let side = |place: DVec3| work.mirror.as_ref().map_or(0.0, |it| it.side_at(place));
    let crosses = |edge: u32| {
        let [a, b] = topology.ends(edge).map(|end| side(place(end)));
        a != b
    };
    let is_one = marked.iter().any(|&point| side(place(point)) == 0.0)
        || work.marks.edge_list().into_iter().any(crosses);
    if !is_one && marked.iter().any(|&point| side(place(point)) > 0.0) {
        marked.retain(|&point| side(place(point)) > 0.0);
    }
    let middle = work.middle(&marked);
    let away = marked
        .iter()
        .map(|&point| work.place(point).distance(middle));
    let radius = away.sum::<f64>() / marked.len() as f64;

    let on_ball = |from: DVec3, share: f64| {
        let world = space.to_world_exact(from);
        let way = world - middle;
        // From the very middle no direction is better than another.
        let Some(outwards) = way.try_normalize().filter(|_| radius > 0.0) else {
            return from;
        };
        from + space.shift((outwards * radius - way) * amount * share)
    };
    formed(work, &shares, |_, place, share| {
        match !is_one && side(place) < 0.0 {
            true => flipped(on_ball(flipped(place), share)),
            false => on_ball(place, share),
        }
    })
}

/// Moves every point somewhere else, at most `distance` metres away. The same `seed` always
/// gives the same places.
pub(crate) fn scatter(
    work: &Work,
    distance: f32,
    seed: u32,
    soft: Option<Soft>,
) -> Result<Outcome, CoreError> {
    if !SIZE_RANGE.contains(&distance) {
        let (min, max) = (*SIZE_RANGE.start(), *SIZE_RANGE.end());
        let size = distance;
        return Err(ShapeError::SizeOutOfRange { size, min, max }.into());
    }
    let shares = shares(work, soft)?;
    formed(work, &shares, |point, place, share| {
        let way = somewhere(seed, point) * f64::from(distance) * share;
        place + work.space.shift(way)
    })
}

/// Evenly spread in a ball with the radius 1.
fn somewhere(seed: u32, point: u32) -> DVec3 {
    let mut state = u64::from(seed) << 32 | u64::from(point);
    // SplitMix64: G. Steele, D. Lea and C. Flood, "Fast Splittable Pseudorandom Number
    // Generators" (2014).
    let mut next = || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut bits = state;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        bits ^= bits >> 31;
        // 53 bits are what a number has room for.
        (bits >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
    };
    // About half of the box around the ball is in it, so this hardly ever fails.
    for _ in 0..64 {
        let place = DVec3::new(next(), next(), next());
        if place.length_squared() <= 1.0 {
            return place;
        }
    }
    DVec3::ZERO
}

/// For every point how much of the change it takes part in.
fn shares(work: &Work, soft: Option<Soft>) -> Result<Vec<f64>, CoreError> {
    if !work.marks.points.contains(&true) {
        return Err(CoreError::NoElements);
    }
    match soft {
        Some(soft) => soft.weights(work),
        None => {
            let marks = work.marks.points.iter();
            Ok(marks.map(|&mark| f64::from(u8::from(mark))).collect())
        }
    }
}

/// Moves every point that has a share to its target, all in the object's own space. Like
/// `shifted` in `shift.rs`, but the target may depend on the neighbours of the point: with a
/// mirror a point on the side that follows gets that of its image, mirrored.
fn formed(
    work: &Work,
    shares: &[f64],
    target: impl Fn(u32, DVec3, f64) -> DVec3,
) -> Result<Outcome, CoreError> {
    let mesh = work.topology.mesh;
    let old = |point: u32| exact(mesh.points()[point as usize]);
    let mut points = mesh.points().to_vec();
    let mut most = 0.0_f64;
    for ((point, &share), new) in (0..).zip(shares).zip(&mut points) {
        if share <= 0.0 {
            continue;
        }
        let place = old(point);
        let to = match &work.mirror {
            None => target(point, place, share),
            Some(mirror) => match (mirror.side_at(place), mirror.image(point)) {
                (0.0, _) => DVec3 {
                    x: 0.0,
                    ..target(point, place, share)
                },
                (1.0, _) => mirror.stopped(target(point, place, share)),
                (_, Some(image)) => flipped(mirror.stopped(target(image, old(image), share))),
                (_, None) => flipped(mirror.stopped(flipped(target(point, place, share)))),
            },
        };
        most = most.max((to - place).abs().max_element());
        *new = to.as_vec3().into();
    }
    // What only rounding moved has not been moved.
    let size = mesh.bounds().unwrap_or_default().size();
    let size = size.into_iter().fold(0.0, f32::max);
    if most <= f64::from(size * 2.0 * f32::EPSILON) || points == mesh.points() {
        return Err(CoreError::NothingChanges);
    }
    Ok(Outcome {
        mesh: mesh.with_points(points)?,
        elements: work.marks.elements(work.kind, work.topology),
    })
}

/// How often something is repeated if nobody says it.
pub(crate) fn once() -> u32 {
    1
}
