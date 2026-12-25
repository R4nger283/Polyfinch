//! Finds what is nearest among many places.

use glam::DVec3;

/// Finds the nearest of many places quickly: a k-d tree (J. L. Bentley, 1975) without pointers.
/// The middle of every part of the list divides the rest of it into two sides.
///
/// Each with its number in the list that it comes from.
pub(super) struct Places(Vec<(DVec3, u32)>);

/// Parts as small as this are searched one by one.
const FEW: usize = 8;

impl Places {
    pub fn new(places: Vec<DVec3>) -> Self {
        let mut places: Vec<_> = places.into_iter().zip(0..).collect();
        let mut open = vec![(0, places.len(), 0)];
        while let Some((start, end, axis)) = open.pop() {
            if end - start <= FEW {
                continue;
            }
            let middle = (start + end) / 2;
            places[start..end].select_nth_unstable_by(middle - start, |(a, _), (b, _)| {
                a[axis].total_cmp(&b[axis])
            });
            open.push((start, middle, (axis + 1) % 3));
            open.push((middle + 1, end, (axis + 1) % 3));
        }
        Self(places)
    }

    /// How far away the nearest one is, and its number, if it is nearer than `reach`.
    pub fn nearest(&self, place: DVec3, reach: f64) -> Option<(f64, u32)> {
        let mut best = reach * reach;
        let mut found = None;
        // With how far it is at least, squared: worth nothing once something nearer is found.
        let mut open = vec![(0, self.0.len(), 0, 0.0)];
        while let Some((start, end, axis, at_least)) = open.pop() {
            if at_least >= best {
                continue;
            }
            let mut look = |(other, number): (DVec3, u32)| {
                let away = other.distance_squared(place);
                if away < best {
                    best = away;
                    found = Some(number);
                }
            };
            if end - start <= FEW {
                self.0[start..end].iter().copied().for_each(look);
                continue;
            }
            let middle = (start + end) / 2;
            look(self.0[middle]);
            let aside = place[axis] - self.0[middle].0[axis];
            let (below, above) = ((start, middle), (middle + 1, end));
            let (near, far) = if aside < 0.0 {
                (below, above)
            } else {
                (above, below)
            };
            let axis = (axis + 1) % 3;
            open.push((far.0, far.1, axis, aside * aside));
            open.push((near.0, near.1, axis, at_least));
        }
        found.map(|number| (best.sqrt(), number))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_place_is_found_among_many() {
        // Spread without any order, but the same every time.
        let place = |index: u32| {
            let along = |step: u32| f64::from(index * step % 1009) / 1009.0;
            DVec3::new(along(331), along(757), along(97))
        };
        let all: Vec<_> = (0..1009).map(place).collect();
        let places = Places::new(all.clone());
        for index in 0..200 {
            let from = place(5 * index + 3) * 1.5 - 0.2;
            let away = all.iter().map(|other| other.distance(from));
            let nearest = away.min_by(f64::total_cmp).unwrap();
            let (found, number) = places.nearest(from, 10.0).unwrap();
            assert!((found - nearest).abs() < 1e-12);
            assert!((all[number as usize].distance(from) - nearest).abs() < 1e-12);
            assert_eq!(places.nearest(from, nearest * 0.999), None);
        }
        assert_eq!(Places::new(vec![]).nearest(DVec3::ZERO, 1.0), None);
    }
}
