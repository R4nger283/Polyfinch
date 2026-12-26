//! What was found, put together to places that one can look at one after the other.

use std::collections::BTreeMap;

use glam::DVec3;

use super::crossing::Cut;
use super::scene::Scene;
use super::skin::NOBODY;
use super::walls::{Spot, Thin};
use crate::edit::Sets;

/// Something that was found in one place of one object.
#[derive(Default)]
pub(super) struct Place {
    pub part: usize,
    /// The place with the most of it is the first one to look at.
    pub weight: f64,
    pub lines: Vec<[DVec3; 2]>,
    pub triangles: Vec<[DVec3; 3]>,
}

/// Smaller surfaces are nothing that anybody could see, in square metres: a tenth of a millimetre
/// along each side.
const TINY: f64 = 1e-8;
/// What hangs in the air stays there without a support as long as it is as small as this: 5 mm
/// along each side.
const HELD_BY_ITSELF: f64 = 2.5e-5;
/// A ceiling that is held along its sides can be so wide, in metres. For a long and narrow one,
/// this is twice the way from side to side.
const BRIDGE: f64 = 0.016;

/// The rims of openings.
pub(super) fn openings(scene: &Scene) -> Vec<Place> {
    let places = scene.parts.iter().enumerate().flat_map(|(part, it)| {
        it.skin.open.iter().map(move |rim| {
            let lines: Vec<_> = rim
                .iter()
                .map(|ends| ends.map(|end| it.place(end)))
                .collect();
            Place {
                part,
                weight: lines.iter().map(|[a, b]| a.distance(*b)).sum(),
                lines,
                triangles: vec![],
            }
        })
    });
    heaviest_first(places.collect())
}

/// Faces that show their back.
pub(super) fn wrong_ones(scene: &Scene) -> Vec<Place> {
    let places = scene.parts.iter().enumerate().flat_map(|(part, it)| {
        it.skin.wrong.iter().map(move |triangles| {
            let spots = triangles.iter().map(|&own| Spot {
                triangle: it.number_of(own),
                corners: scene.corners(it.number_of(own)),
            });
            of_spots(part, spots)
        })
    });
    heaviest_first(places.collect())
}

/// Where an object passes through itself.
pub(super) fn crossings(scene: &Scene, cuts: &[Cut], inner: &[Spot]) -> Vec<Place> {
    let of_cuts = cuts.iter().flat_map(|cut| cut.triangles);
    let mut sets = joined(scene, of_cuts.chain(inner.iter().map(|spot| spot.triangle)));
    for cut in cuts {
        sets.join(cut.triangles[0], cut.triangles[1]);
    }
    let mut places: BTreeMap<u32, Place> = BTreeMap::new();
    for cut in cuts {
        let place = places.entry(sets.find(cut.triangles[0])).or_default();
        place.part = scene.part_of(cut.triangles[0]);
        place.weight += cut.line[0].distance(cut.line[1]);
        place.lines.push(cut.line);
    }
    for spot in inner {
        let place = places.entry(sets.find(spot.triangle)).or_default();
        place.part = scene.part_of(spot.triangle);
        place.weight += spot.area().sqrt();
        place.triangles.push(spot.corners);
    }
    let is_seen = |place: &Place| !place.lines.is_empty() || area_of(&place.triangles) > TINY;
    heaviest_first(places.into_values().filter(is_seen).collect())
}

/// Where a wall is too thin, the thinnest place first, with its thickness.
pub(super) fn thin_ones(scene: &Scene, thin: &[Thin]) -> Vec<(Place, f64)> {
    let mut sets = joined(scene, thin.iter().map(|thin| thin.spot.triangle));
    for thin in thin {
        sets.join(thin.spot.triangle, thin.opposite);
    }
    let mut places: BTreeMap<u32, (Vec<Spot>, f64)> = BTreeMap::new();
    for thin in thin {
        let place = places.entry(sets.find(thin.spot.triangle));
        let (spots, least) = place.or_insert((vec![], f64::INFINITY));
        spots.push(thin.spot);
        *least = least.min(thin.thickness);
    }
    let places = places.into_values().map(|(spots, least)| {
        let part = spots.first().map_or(0, |spot| scene.part_of(spot.triangle));
        (of_spots(part, spots.into_iter()), least)
    });
    let mut places: Vec<_> = places.filter(|(place, _)| place.weight > TINY).collect();
    places.sort_by(|(a, one), (b, other)| one.total_cmp(other).then(b.weight.total_cmp(&a.weight)));
    places
}

/// What hangs in the air and does not stay there by itself, with its area as the weight.
pub(super) fn hanging_ones(scene: &Scene, spots: &[Spot]) -> Vec<Place> {
    let mut sets = joined(scene, spots.iter().map(|spot| spot.triangle));
    let mut is_hanging = vec![false; scene.triangle_count() as usize];
    let mut places: BTreeMap<u32, Vec<Spot>> = BTreeMap::new();
    for spot in spots {
        is_hanging[spot.triangle as usize] = true;
        places
            .entry(sets.find(spot.triangle))
            .or_default()
            .push(*spot);
    }
    let needs_support = |spots: &Vec<Spot>| {
        let area: f64 = spots.iter().map(Spot::area).sum();
        area > HELD_BY_ITSELF && !is_bridge(scene, spots, area, &is_hanging)
    };
    let places = places.into_values().filter(needs_support).map(|spots| {
        let part = scene.part_of(spots[0].triangle);
        of_spots(part, spots.into_iter())
    });
    heaviest_first(places.collect())
}

/// Whether a ceiling is narrow and held from below along most of its rim, like that of a hole
/// through a wall. An arm that sticks out is not: there the rim leads upwards.
fn is_bridge(scene: &Scene, spots: &[Spot], area: f64, is_hanging: &[bool]) -> bool {
    let (mut around, mut held) = (0.0, 0.0);
    let mut last = None;
    for spot in spots {
        // The parts of one triangle come one after the other.
        if last.replace(spot.triangle) == Some(spot.triangle) {
            continue;
        }
        let corners = scene.corners(spot.triangle);
        for (side, other) in scene.beyond(spot.triangle).into_iter().enumerate() {
            if other != NOBODY && is_hanging[other as usize] {
                continue;
            }
            let (a, b) = (corners[side], corners[(side + 1) % 3]);
            let length = a.distance(b);
            around += length;
            // Its third corner lies as far below or above the side as its sum says.
            let sum = |corners: [DVec3; 3]| corners.iter().map(|corner| corner.z).sum::<f64>();
            if other != NOBODY {
                let height = sum(scene.corners(other)) - 1.5 * (a.z + b.z);
                if height < -1e-3 * length {
                    held += length;
                }
            }
        }
    }
    held * 2.0 >= around && 4.0 * area <= BRIDGE * around
}

/// Neighbours among these triangles are in one set.
fn joined(scene: &Scene, triangles: impl Iterator<Item = u32> + Clone) -> Sets {
    let mut is_meant = vec![false; scene.triangle_count() as usize];
    for triangle in triangles.clone() {
        is_meant[triangle as usize] = true;
    }
    let mut sets = Sets::new(is_meant.len());
    for triangle in triangles {
        for other in scene.beyond(triangle) {
            if other != NOBODY && is_meant[other as usize] {
                sets.join(triangle, other);
            }
        }
    }
    sets
}

fn of_spots(part: usize, spots: impl Iterator<Item = Spot>) -> Place {
    let triangles: Vec<_> = spots.map(|spot| spot.corners).collect();
    Place {
        part,
        weight: area_of(&triangles),
        lines: vec![],
        triangles,
    }
}

fn area_of(triangles: &[[DVec3; 3]]) -> f64 {
    let area = |[a, b, c]: &[DVec3; 3]| (b - a).cross(c - a).length() / 2.0;
    triangles.iter().map(area).sum()
}

fn heaviest_first(mut places: Vec<Place>) -> Vec<Place> {
    places.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    places
}
