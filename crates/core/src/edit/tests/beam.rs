//! What lies around a line of sight, compared with looking at everything one by one.

use glam::DVec3;

use super::*;
use crate::edit::beam::Beam;
use crate::edit::sight::{Blinds, nearest_to_line};
use crate::picking::{Line, Ray, first_face};

/// How far beside the line a place is, in steps, and how far along it.
fn measure(place: DVec3, ray: Ray, reach: f64, sight: Sight) -> Option<(f64, f64)> {
    let (origin, direction) = (DVec3::from(ray.origin), DVec3::from(ray.direction));
    let along = (place - origin).dot(direction);
    let aside = (place - origin).reject_from_normalized(direction).length();
    let aside = if sight.eye.is_some() {
        aside / along
    } else {
        aside
    };
    (along > 0.0 && aside <= reach).then(|| ((aside / reach * 8.0).floor(), along))
}

/// The places of what is found first; more than one if they are equally good.
fn first(
    all: impl Iterator<Item = (u32, DVec3)>,
    kind: ElementKind,
    blinds: &Blinds,
    measure: impl Fn(DVec3) -> Option<(f64, f64)>,
) -> Option<(f64, f64)> {
    let near = all.filter_map(|(index, place)| Some((measure(place)?, index, place)));
    let seen = near.filter(|&(_, index, place)| blinds.shows(kind, index, place));
    let found = seen.map(|(measured, ..)| measured);
    found.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
}

/// Edges are measured from one end or from the other, so rounding may differ.
fn is_same(found: Option<(f64, f64)>, expected: Option<(f64, f64)>) -> bool {
    match (found, expected) {
        (Some(a), Some(b)) => a.0 == b.0 && (a.1 - b.1).abs() < 1e-9,
        (found, expected) => found == expected,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(600), failure_persistence: None, ..Default::default() })]

    #[test]
    fn a_beam_finds_the_same_as_a_look_at_everything(
        shape in 0..6_usize,
        is_crooked in any::<bool>(),
        eye in prop::array::uniform3(-4.0_f64..4.0),
        aim in (any::<prop::sample::Index>(), prop::array::uniform3(-0.2_f64..0.2)),
        reach in 0.0..0.3_f64,
        is_flat in any::<bool>(),
        through in any::<bool>(),
    ) {
        let transform = if is_crooked { crooked() } else { Transform::default() };
        let mesh = all_meshes().swap_remove(shape);
        let space = Space::of(transform);
        let place = |point: u32| space.to_world(mesh.points()[point as usize]);
        let aim = place(aim.0.index(mesh.point_count()) as u32) + DVec3::from(aim.1);
        let Some(direction) = (aim - DVec3::from(eye)).try_normalize() else { return Ok(()) };
        let ray = Ray { origin: eye, direction: direction.into() };
        let sight = Sight { eye: (!is_flat).then_some(eye), direction: direction.into(), through };

        let topology = Topology::of(&mesh);
        let blinds = Blinds::new(&topology, space, sight);
        let beam = Beam::new(&mesh, space, ray, reach, sight).unwrap();
        let measure = |place: DVec3| measure(place, ray, reach, sight);
        let points = (0..mesh.point_count() as u32).map(|point| (point, place(point)));
        let expected = first(points, ElementKind::Points, &blinds, measure);
        let found = beam.point();
        prop_assert!(is_same(found.and_then(|(_, place)| measure(place)), expected));
        if let Some((point, at)) = found {
            prop_assert!(at == place(point) && blinds.shows(ElementKind::Points, point, at));
        }

        let edges = (0_u32..).zip(topology.edges()).map(|(edge, ends)| {
            let [a, b] = ends.map(place);
            (edge, nearest_to_line(a, b, eye.into(), direction))
        });
        let expected = first(edges, ElementKind::Edges, &blinds, measure);
        let found = beam.edge();
        prop_assert!(is_same(found.and_then(|(_, place)| measure(place)), expected));
        if let Some((ends, at)) = found {
            let edge = topology.edge_between(ends[0], ends[1]).unwrap();
            prop_assert!(blinds.shows(ElementKind::Edges, edge, at));
        }

        let line = Line {
            origin: space.to_local_exact(eye.into()),
            direction: space.shift(direction),
        };
        let expected = first_face(&mesh, line, f64::INFINITY);
        let found = beam.face();
        prop_assert_eq!(found.map(|(face, _)| face), expected.map(|(_, face)| face));
    }
}
