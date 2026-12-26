//! Where an object passes through itself.

use glam::DVec3;

use super::scene::Scene;

/// Two triangles that cut each other, and the line in which they do.
pub(super) struct Cut {
    pub triangles: [u32; 2],
    pub line: [DVec3; 2],
}

/// Whoever passes through itself more often than this does so everywhere.
const MOST_CUTS: usize = 50_000;

/// Surfaces that go into each other by less than this part of the size of everything only touch.
const SLACK: f64 = 1e-5;

/// Only within one object: slicers make one body out of several that stand in each other.
pub(super) fn cuts(scene: &Scene, tell: &dyn Fn(f32)) -> Vec<Cut> {
    let slack = scene.size.max_element() * SLACK;
    let mut cuts = vec![];
    let count = scene.triangle_count();
    for one in 0..count {
        if one % 4096 == 0 {
            tell(one as f32 / count as f32);
        }
        if cuts.len() > MOST_CUTS {
            break;
        }
        let corners = scene.corners(one);
        scene.for_each_near(one, |other| {
            let line = cut(&corners, &scene.corners(other), slack);
            cuts.extend(line.map(|line| Cut {
                triangles: [one, other],
                line,
            }));
        });
    }
    cuts
}

/// The line in which two triangles cut each other, longer than `slack`. `None` if they only touch,
/// as neighbours do.
fn cut(one: &[DVec3; 3], other: &[DVec3; 3], slack: f64) -> Option<[DVec3; 2]> {
    let plane = |[a, b, c]: &[DVec3; 3]| Some((*a, (b - a).cross(c - a).try_normalize()?));
    let (own, others) = (plane(one)?, plane(other)?);
    let [a, b] = ends(one, others, slack)?;
    let [c, d] = ends(other, own, slack)?;
    // All four lie on the line in which the two planes meet.
    let way = own.1.cross(others.1).try_normalize()?;
    let along = |place: DVec3| (place - a).dot(way);
    let in_order = |a: DVec3, b: DVec3| if along(a) < along(b) { [a, b] } else { [b, a] };
    let ([a, b], [c, d]) = (in_order(a, b), in_order(c, d));
    let start = if along(a) > along(c) { a } else { c };
    let end = if along(b) < along(d) { b } else { d };
    (along(end) - along(start) > slack).then_some([start, end])
}

/// Where a plane cuts the outline of a triangle; `None` unless there are corners on both sides.
fn ends(corners: &[DVec3; 3], (origin, normal): (DVec3, DVec3), slack: f64) -> Option<[DVec3; 2]> {
    let heights = corners.map(|corner| {
        let height = (corner - origin).dot(normal);
        if height.abs() > slack { height } else { 0.0 }
    });
    let is_through = heights.iter().any(|it| *it > 0.0) && heights.iter().any(|it| *it < 0.0);
    if !is_through {
        return None;
    }
    let mut found = [DVec3::ZERO; 2];
    let mut count = 0;
    for corner in 0..3 {
        let next = (corner + 1) % 3;
        let ((from, height), (to, end)) = (
            (corners[corner], heights[corner]),
            (corners[next], heights[next]),
        );
        let place = if height == 0.0 {
            from
        } else if height * end < 0.0 {
            from.lerp(to, height / (height - end))
        } else {
            continue;
        };
        found[count] = place;
        count += 1;
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LYING: [DVec3; 3] = [
        DVec3::new(-1.0, -1.0, 0.0),
        DVec3::new(3.0, -1.0, 0.0),
        DVec3::new(-1.0, 3.0, 0.0),
    ];

    fn length(other: [[f64; 3]; 3]) -> Option<f64> {
        let other = other.map(DVec3::from);
        let found = cut(&LYING, &other, 1e-5);
        // Either way around, and the line lies in both.
        assert_eq!(found.is_some(), cut(&other, &LYING, 1e-5).is_some());
        found.map(|[a, b]| {
            assert!(a.z.abs() < 1e-9 && b.z.abs() < 1e-9);
            a.distance(b)
        })
    }

    #[test]
    fn triangles_that_only_touch_do_not_cut_each_other() {
        // Through the middle, half of it past the rim, and through a corner of the other one.
        assert_eq!(
            length([[0.0, 0.0, -1.0], [1.0, 0.0, -1.0], [0.5, 0.0, 1.0]]),
            Some(0.5)
        );
        assert_eq!(
            length([[-2.0, 0.0, -1.0], [0.0, 0.0, -1.0], [-1.0, 0.0, 1.0]]),
            Some(0.5)
        );
        assert_eq!(
            length([[-1.0, -1.0, 0.0], [1.0, 1.0, 1.0], [1.0, 1.0, -1.0]]).map(|it| it > 2.0),
            Some(true)
        );
        for apart in [
            // Beside it, above it, standing on it with a corner or an edge, and in the same plane.
            [[4.0, 4.0, -1.0], [5.0, 4.0, -1.0], [4.5, 4.0, 1.0]],
            [[0.0, 0.0, 0.1], [1.0, 0.0, 0.1], [0.5, 0.0, 1.0]],
            [[0.0, 0.0, 0.0], [1.0, 0.0, 1.0], [0.5, 0.0, 1.0]],
            [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.5, 0.0, 1.0]],
            [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.5, 0.5, 0.0]],
            // Neighbours: one side in common, and one corner.
            [[-1.0, -1.0, 0.0], [3.0, -1.0, 0.0], [1.0, -1.0, -2.0]],
            [[-1.0, -1.0, 0.0], [-3.0, -1.0, 1.0], [-3.0, -1.0, -1.0]],
        ] {
            assert_eq!(length(apart), None, "{apart:?}");
        }
    }
}
