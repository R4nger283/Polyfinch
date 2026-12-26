//! Everything that is printed together, in the measure of the world and seen from its middle.

use std::ops::Range;
use std::rc::Rc;

use glam::{DVec3, Vec3};

use super::skin::{NOBODY, Skin};
use crate::boxes::{BoxTree, around};
use crate::document::ObjectId;
use crate::edit::Space;
use crate::picking::{Line, crossing};
use crate::transform::Transform;

pub(super) struct Part {
    pub object: ObjectId,
    /// Linked copies share it.
    pub skin: Rc<Skin>,
    points: Vec<Vec3>,
    /// The number that its first triangle has among all of the scene.
    first: u32,
}

pub(super) struct Scene {
    pub parts: Vec<Part>,
    /// For every triangle the number of its part.
    part_of: Vec<u32>,
    tree: BoxTree,
    /// In the world.
    pub middle: DVec3,
    pub size: DVec3,
    /// Surfaces that are nearer to each other than this touch.
    pub touch: f64,
}

/// A slicer closes gaps like this one, in metres, and no printer can leave them.
const TOUCH: f64 = 2e-5;

/// A place where a line goes through the surface of something closed.
#[derive(Debug, Clone, Copy)]
pub(super) struct Hit {
    pub distance: f64,
    /// 1 if the line comes out there, -1 if it goes in.
    pub turns: i32,
    pub triangle: u32,
}

impl Scene {
    /// `None` if there is nothing to be seen.
    pub fn of(parts: Vec<(ObjectId, Rc<Skin>, Transform)>) -> Option<Self> {
        let boxed = |(_, skin, transform): &(ObjectId, Rc<Skin>, Transform)| {
            let space = Space::of(*transform);
            let used = skin.triangles.as_flattened().iter();
            let places = used.map(|&point| skin.points[point as usize]);
            around(places.map(|place| space.to_world_exact(place)))
        };
        let boxes = parts.iter().map(boxed);
        let (min, max) = boxes.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
        let middle = min.midpoint(max);
        let mut part_of = vec![];
        let parts: Vec<_> = (0..)
            .zip(parts)
            .map(|(number, (object, skin, transform))| {
                let space = Space::of(transform);
                let place = |&point: &DVec3| (space.to_world_exact(point) - middle).as_vec3();
                let first = part_of.len() as u32;
                part_of.extend(skin.triangles.iter().map(|_| number));
                Part {
                    object,
                    points: skin.points.iter().map(place).collect(),
                    skin,
                    first,
                }
            })
            .collect();
        let boxes = parts.iter().flat_map(|part| {
            let corners = |triangle: &[u32; 3]| triangle.map(|it| part.place(it));
            let triangles = part.skin.triangles.iter();
            triangles.map(move |triangle| around(corners(triangle)))
        });
        let boxes: Vec<_> = boxes.collect();
        Some(Self {
            tree: BoxTree::of(&boxes),
            touch: TOUCH.max((max - min).max_element() * 1e-6),
            size: max - min,
            middle,
            part_of,
            parts,
        })
    }

    pub fn triangle_count(&self) -> u32 {
        self.part_of.len() as u32
    }

    /// How high the ground lies: the lowest point is put on it.
    pub fn ground(&self) -> f64 {
        -self.size.z / 2.0
    }

    pub fn part_of(&self, triangle: u32) -> usize {
        self.part_of[triangle as usize] as usize
    }

    /// The part, and the number that the triangle has there.
    fn own(&self, triangle: u32) -> (&Part, usize) {
        let part = &self.parts[self.part_of(triangle)];
        (part, (triangle - part.first) as usize)
    }

    pub fn corners(&self, triangle: u32) -> [DVec3; 3] {
        let (part, own) = self.own(triangle);
        part.skin.triangles[own].map(|point| part.place(point))
    }

    pub fn is_closed(&self, triangle: u32) -> bool {
        let (part, own) = self.own(triangle);
        part.skin.is_closed[own]
    }

    /// The one triangle beyond each side, or [`NOBODY`].
    pub fn beyond(&self, triangle: u32) -> [u32; 3] {
        let (part, own) = self.own(triangle);
        part.skin.beyond[own].map(|other| match other {
            NOBODY => NOBODY,
            other => part.first + other,
        })
    }

    pub fn share_a_point(&self, one: u32, other: u32) -> bool {
        let ((part, own), (other_part, other)) = (self.own(one), self.own(other));
        let points = &other_part.skin.triangles[other];
        part.first == other_part.first
            && part.skin.triangles[own]
                .iter()
                .any(|it| points.contains(it))
    }

    /// Where a line goes in and out of closed bodies from `start` on, in this order. The direction
    /// must have the length 1.
    pub fn follow(&self, line: &Line, range: Range<f64>, hits: &mut Vec<Hit>) {
        let across = line.direction.any_orthonormal_pair();
        hits.clear();
        self.tree.any_along(line, &range, |triangle| {
            if self.is_closed(triangle) {
                let corners = self.corners(triangle).map(|corner| corner - line.origin);
                let hit = crossing(&corners, line.direction, across);
                let hit = hit.filter(|(distance, _)| range.contains(distance));
                hits.extend(hit.map(|(distance, turns)| Hit {
                    distance,
                    turns,
                    triangle,
                }));
            }
            false
        });
        hits.sort_unstable_by(|a, b| {
            let order = a.distance.total_cmp(&b.distance);
            order.then(a.triangle.cmp(&b.triangle))
        });
    }

    /// Asks for all triangles of the same part whose boxes touch that of this one, and that come
    /// after it.
    pub fn for_each_near(&self, triangle: u32, mut visit: impl FnMut(u32)) {
        let part = self.part_of(triangle);
        self.tree
            .for_each_near(around(self.corners(triangle)), |other| {
                if other > triangle && self.part_of(other) == part {
                    visit(other);
                }
            });
    }
}

impl Part {
    pub fn place(&self, point: u32) -> DVec3 {
        self.points[point as usize].as_dvec3()
    }

    /// The number that one of its triangles has among all of the scene.
    pub fn number_of(&self, own: u32) -> u32 {
        self.first + own
    }
}
