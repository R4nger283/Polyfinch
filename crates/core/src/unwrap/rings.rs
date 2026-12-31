//! The borders of a piece. One that lies flat has a single one around it, and more only where there
//! are holes in it, as in a washer. A sleeve has one at each end: it lies flat only when it is
//! opened from the one to the other as well.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use glam::DVec3;

use crate::edit::{Sets, Topology};

const NONE: u32 = u32::MAX;

/// Some faces, and which of their corners are at one place in the picture.
pub(super) struct Piece<'a, F> {
    pub topology: &'a Topology<'a>,
    pub faces: &'a [u32],
    pub is_joined: &'a [bool],
    /// The place of a corner. All are below `place_count`.
    pub place_of: F,
    pub place_count: usize,
}

impl<F: Fn(u32) -> u32> Piece<'_, F> {
    /// The sides of faces along each border, one after the other.
    pub fn borders(&self) -> Vec<Vec<u32>> {
        let mut leaving = vec![NONE; self.place_count];
        for side in self.sides() {
            if !self.is_joined[self.topology.edge(side) as usize] {
                leaving[(self.place_of)(side) as usize] = side;
            }
        }
        let mut borders = vec![];
        for start in 0..self.place_count {
            let mut border = vec![];
            let mut at = start;
            loop {
                let side = std::mem::replace(&mut leaving[at], NONE);
                if side == NONE {
                    break;
                }
                border.push(side);
                at = (self.place_of)(self.topology.next(side)) as usize;
            }
            if !border.is_empty() {
                borders.push(border);
            }
        }
        borders
    }

    /// Where to cut to get from the longest border to each of the others, the longest first: the
    /// shortest ways along the edges.
    pub fn ways_open(&self) -> Vec<Vec<u32>> {
        let mut borders: Vec<(f64, Vec<u32>)> = self
            .borders()
            .into_iter()
            .map(|border| (border.iter().map(|&side| self.length(side)).sum(), border))
            .collect();
        // The first of equals stays the first.
        borders.sort_by(|a, b| b.0.total_cmp(&a.0));
        let Some(((_, longest), others)) = borders.split_first() else {
            return vec![];
        };
        if others.is_empty() {
            return vec![];
        }
        // A border counts as one place. So the ways are the branches of one tree, and cutting along
        // them never parts the piece.
        let mut spots = Sets::new(self.place_count);
        for (_, border) in &borders {
            for pair in border.windows(2) {
                let [a, b] = [pair[0], pair[1]].map(&self.place_of);
                spots.join(a, b);
            }
        }
        let mut spot_of = |border: &[u32]| {
            let place = border.first().map_or(0, |&side| (self.place_of)(side));
            spots.find(place)
        };
        let start = spot_of(longest);
        let ends: Vec<u32> = others.iter().map(|(_, border)| spot_of(border)).collect();
        let came_by = self.reached_from(start, &mut spots);
        let way = |mut at: u32| {
            let mut way = vec![];
            while let Some((from, edge)) = came_by[at as usize] {
                way.push(edge);
                at = from;
            }
            way
        };
        ends.into_iter().map(way).collect()
    }

    /// For each spot the one before it on the shortest way, and the edge between them.
    fn reached_from(&self, start: u32, spots: &mut Sets) -> Vec<Option<(u32, u32)>> {
        let mut links = vec![];
        for side in self.sides() {
            if self.is_joined[self.topology.edge(side) as usize] {
                let ends = [side, self.topology.next(side)];
                let [a, b] = ends.map(|corner| spots.find((self.place_of)(corner)));
                links.extend([(a, b, side), (b, a, side)]);
            }
        }
        links.sort_unstable();
        let mut came_by = vec![None; self.place_count];
        let mut distances = vec![f64::INFINITY; self.place_count];
        // Numbers that are not negative have the same order as their bits.
        let mut waiting = BinaryHeap::new();
        distances[start as usize] = 0.0;
        waiting.push(Reverse((0.0_f64.to_bits(), start)));
        while let Some(Reverse((bits, spot))) = waiting.pop() {
            let distance = f64::from_bits(bits);
            if distance > distances[spot as usize] {
                continue;
            }
            let first = links.partition_point(|link| link.0 < spot);
            for &(_, next, side) in links[first..].iter().take_while(|link| link.0 == spot) {
                let there = distance + self.length(side);
                if there < distances[next as usize] {
                    distances[next as usize] = there;
                    came_by[next as usize] = Some((spot, self.topology.edge(side)));
                    waiting.push(Reverse((there.to_bits(), next)));
                }
            }
        }
        came_by
    }

    fn sides(&self) -> impl Iterator<Item = u32> {
        let faces = self.faces.iter();
        faces.flat_map(|&face| self.topology.corners(face))
    }

    fn length(&self, side: u32) -> f64 {
        let [a, b] = [side, self.topology.next(side)].map(|corner| {
            let point = self.topology.point(corner) as usize;
            DVec3::from(self.topology.mesh.points()[point].map(f64::from))
        });
        a.distance(b)
    }
}
