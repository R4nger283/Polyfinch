//! The selected faces as pieces that move together: which corners stay joined, where the rim is.
//! Shared by the tools that lift faces off the rest.

use glam::DVec3;

use super::draft::Draft;
use super::space::area_normal;
use super::topology::Sets;
use super::{Outcome, Work};
use crate::error::CoreError;

const NONE: u32 = u32::MAX;

/// Corners of selected faces at one point that hang together through shared edges. They get one
/// new point. Two pieces that only touch in a point have two fans there and come apart.
pub(crate) struct Fan {
    pub point: u32,
    /// In [`Regions::normals`].
    pub region: u32,
    pub corners: Vec<u32>,
}

pub(crate) struct Regions<'a> {
    pub work: &'a Work<'a>,
    /// The selected ones, in rising order.
    pub faces: Vec<u32>,
    /// In the order of their first corners.
    pub fans: Vec<Fan>,
    fan_of_corner: Vec<u32>,
    /// For every corner of a selected face whether its side belongs to the rim.
    rim: Vec<bool>,
    /// For every region the sum of its face normals, each as long as twice the area.
    pub normals: Vec<DVec3>,
    /// The same, but the lengths added up.
    areas: Vec<f64>,
    /// For every region whether it is a loose sheet: it has a rim, and nothing continues there.
    is_sheet: Vec<bool>,
    region_of_face: Vec<u32>,
    /// For every region whether it runs through the mirror.
    is_own_image: Vec<bool>,
}

/// The sides of selected faces along the edge that begins at a corner.
fn selected_sides(work: &Work, corner: u32) -> Vec<u32> {
    let topology = work.topology;
    let sides = topology.sides(topology.edge(corner)).iter().copied();
    let is_meant = |&side: &u32| work.marks.has_face(topology.face(side));
    sides.filter(is_meant).collect()
}

/// Whether as many of these sides of one edge run along it as come back.
fn is_even(work: &Work, sides: &[u32]) -> bool {
    let start = |side: u32| work.topology.point(side);
    let along = sides.iter().filter(|&&side| start(side) == start(sides[0]));
    2 * along.count() == sides.len()
}

impl<'a> Regions<'a> {
    /// With `each`, every face is a region of its own.
    pub fn new(work: &'a Work<'a>, each: bool) -> Self {
        let topology = work.topology;
        let corner_count = topology.mesh.corner_count();
        let faces = work.marks.face_list();
        let mut fans_joined = Sets::new(corner_count);
        let mut faces_joined = Sets::new(topology.mesh.face_count());
        let mut rim = vec![false; corner_count];
        let mut unclear = vec![];
        for corner in faces.iter().flat_map(|&face| topology.corners(face)) {
            let sides = topology.sides(topology.edge(corner));
            let mut others = sides.iter().copied().filter(|&side| {
                !each && side != corner && work.marks.has_face(topology.face(side))
            });
            let Some(other) = others.next() else {
                rim[corner as usize] = true;
                continue;
            };
            if sides.len() > 2 {
                let selected = selected_sides(work, corner);
                if selected.len() < sides.len() && !is_even(work, &selected) {
                    unclear.push(corner);
                    continue;
                }
            }
            // The other selected faces at this edge find each other through their own corners.
            let (mut start, mut end) = (other, topology.next(other));
            if topology.point(start) != topology.point(corner) {
                std::mem::swap(&mut start, &mut end);
            }
            fans_joined.join(corner, start);
            fans_joined.join(topology.next(corner), end);
            faces_joined.join(topology.face(corner), topology.face(other));
        }
        // Bodies touch in this edge, and not as many selected faces run along it as come back: if
        // they all left it, the others would be open there. Only those stay together that are held
        // together by their neighbours anyway.
        for corner in unclear {
            let mut fans = |side: u32| {
                let ends = [side, topology.next(side)];
                let mut fans = ends.map(|end| (topology.point(end), fans_joined.find(end)));
                fans.sort_unstable();
                fans
            };
            let own = fans(corner);
            let mut sides = selected_sides(work, corner);
            sides.retain(|&side| fans(side) == own);
            rim[corner as usize] = !is_even(work, &sides);
        }

        let mut regions = Self {
            work,
            fans: vec![],
            fan_of_corner: vec![NONE; corner_count],
            rim,
            normals: vec![],
            areas: vec![],
            is_sheet: vec![],
            region_of_face: vec![NONE; topology.mesh.face_count()],
            is_own_image: vec![],
            faces: vec![],
        };
        for &face in &faces {
            let first = faces_joined.find(face) as usize;
            if regions.region_of_face[first] == NONE {
                regions.region_of_face[first] = regions.normals.len() as u32;
                regions.normals.push(DVec3::ZERO);
                regions.areas.push(0.0);
                regions.is_sheet.push(false);
            }
            let region = regions.region_of_face[first];
            regions.region_of_face[face as usize] = region;
            let normal = regions.face_normal(face);
            regions.normals[region as usize] += normal;
            regions.areas[region as usize] += normal.length();
            for corner in topology.corners(face) {
                let first = fans_joined.find(corner) as usize;
                if regions.fan_of_corner[first] == NONE {
                    regions.fan_of_corner[first] = regions.fans.len() as u32;
                    regions.fans.push(Fan {
                        point: topology.point(corner),
                        region,
                        corners: vec![],
                    });
                }
                let fan = regions.fan_of_corner[first];
                regions.fan_of_corner[corner as usize] = fan;
                regions.fans[fan as usize].corners.push(corner);
            }
        }
        regions.is_own_image = vec![false; regions.normals.len()];
        if let Some(mirror) = &work.mirror {
            for &face in &faces {
                let region = regions.region_of_face[face as usize];
                let image = mirror.image_of_face(face);
                if image.is_some_and(|image| regions.region_of_face[image as usize] == region) {
                    regions.is_own_image[region as usize] = true;
                }
            }
        }
        regions.faces = faces;
        regions.find_sheets();
        regions
    }

    fn find_sheets(&mut self) {
        let topology = self.work.topology;
        let mut goes_on = vec![false; self.normals.len()];
        for &face in &self.faces {
            let region = self.region_of_face[face as usize] as usize;
            for corner in topology.corners(face) {
                if self.is_rim(corner) {
                    self.is_sheet[region] = true;
                    goes_on[region] |= topology.sides(topology.edge(corner)).len() > 1;
                }
            }
        }
        for (is_sheet, goes_on) in self.is_sheet.iter_mut().zip(goes_on) {
            *is_sheet &= !goes_on;
        }
    }

    /// Whether nothing selected continues beyond the side that begins at this corner.
    pub fn is_rim(&self, corner: u32) -> bool {
        self.rim[corner as usize]
    }

    pub fn has_rim(&self) -> bool {
        self.rim.contains(&true)
    }

    pub fn fan(&self, corner: u32) -> usize {
        self.fan_of_corner[corner as usize] as usize
    }

    pub fn place(&self, point: u32) -> DVec3 {
        let point = self.work.topology.mesh.points()[point as usize];
        self.work.space.to_world(point)
    }

    /// Twice the area long.
    pub fn face_normal(&self, face: u32) -> DVec3 {
        self.work.face_normal(face)
    }

    /// Where a region faces as a whole; `None` if it faces everywhere, like a ring of walls. One
    /// that runs through the mirror goes along it, even if a face in there looks to one side.
    pub fn direction(&self, region: u32) -> Option<DVec3> {
        let mut sum = self.normals[region as usize];
        if self.is_own_image[region as usize] {
            sum = self.work.along_mirror(sum);
        }
        (sum.length() > self.areas[region as usize] * 1e-4).then(|| sum.normalize())
    }

    /// For every fan the way that keeps its faces parallel while they move by 1.
    pub fn even_ways(&self) -> Vec<DVec3> {
        self.fans
            .iter()
            .map(|fan| self.work.even_way(&fan.corners))
            .collect()
    }

    /// Lifts the selected faces off: every fan goes the way given for it, `None` leaves it where
    /// it is, and walls close the gap along the rim. Loose sheets become closed bodies if
    /// `close` says so.
    pub fn lift(&self, ways: &[Option<DVec3>], close: bool) -> Result<Outcome, CoreError> {
        let (topology, space) = (self.work.topology, self.work.space);
        let mesh = topology.mesh;
        let mut draft = Draft::with_edges(topology);
        let mut lifted = Vec::with_capacity(self.fans.len());
        for (fan, way) in self.fans.iter().zip(ways) {
            lifted.push(match way {
                Some(way) => {
                    let place = space.moved(mesh.points()[fan.point as usize], *way);
                    draft.add_copy(fan.point, place)
                }
                None => fan.point,
            });
        }
        // A sheet that is pushed to its back becomes a body as well, but with the sheet as the
        // side that faces forwards.
        let mut goes_back = vec![0.0; self.normals.len()];
        for (fan, way) in self.fans.iter().zip(ways) {
            let region = fan.region as usize;
            goes_back[region] -= way.unwrap_or_default().dot(self.normals[region]);
        }
        let is_closed = |region: usize| close && self.is_sheet[region];
        let is_turned = |region: usize| is_closed(region) && goes_back[region] > 0.0;

        let turned = |corners: &[u32]| corners.iter().rev().copied().collect::<Vec<_>>();
        let top = |corner: u32| lifted[self.fan(corner)];
        for face in 0..mesh.face_count() as u32 {
            if !self.work.marks.has_face(face) {
                draft.keep_face(face);
                continue;
            }
            let mut corners: Vec<_> = topology.corners(face).map(top).collect();
            if is_turned(self.region_of_face[face as usize] as usize) {
                corners = turned(&corners);
            }
            draft.push(&corners, mesh.is_smooth(face as usize));
        }
        for &face in &self.faces {
            let region = self.region_of_face[face as usize] as usize;
            let smooth = mesh.is_smooth(face as usize);
            for corner in topology.corners(face).filter(|&c| self.is_rim(c)) {
                let next = topology.next(corner);
                let (a, b) = (topology.point(corner), topology.point(next));
                let wall = [a, b, top(next), top(corner)];
                match is_turned(region) {
                    true => draft.push(&turned(&wall), smooth),
                    false => draft.push(&wall, smooth),
                }
            }
            if is_closed(region) {
                match is_turned(region) {
                    true => draft.push(topology.points(face), smooth),
                    false => draft.push(&turned(topology.points(face)), smooth),
                }
            }
        }
        let mesh = draft.finish()?.mesh;
        // Faces keep their numbers, the walls come after them.
        Ok(Outcome::with_faces(
            mesh,
            self.faces.clone(),
            self.work.kind,
        ))
    }
}

impl Work<'_> {
    pub(super) fn place(&self, point: u32) -> DVec3 {
        self.space
            .to_world(self.topology.mesh.points()[point as usize])
    }

    /// Of all faces, for tools that need them more than once.
    pub(super) fn face_normals(&self) -> Vec<DVec3> {
        let faces = 0..self.topology.mesh.face_count() as u32;
        faces.map(|face| self.face_normal(face)).collect()
    }

    /// In the world, twice the area long. Zero for a face without an area: what is left of it
    /// then are rounding errors, which point anywhere.
    pub(super) fn face_normal(&self, face: u32) -> DVec3 {
        let corners = self.topology.points(face).iter();
        let corners: Vec<_> = corners.map(|&point| self.place(point)).collect();
        let normal = area_normal(&corners);
        let origin = self.space.to_world([0.0; 3]);
        let longest = |lengths: &mut dyn Iterator<Item = f64>| lengths.fold(0.0, f64::max);
        let width = longest(&mut corners.iter().map(|place| place.distance(corners[0])));
        let away = longest(&mut corners.iter().map(|place| place.distance(origin)));
        match normal.length() > width * (width + away) * 1e-6 {
            true => normal,
            false => DVec3::ZERO,
        }
    }

    /// The way of a point that keeps the faces at these corners parallel while they move by 1.
    /// Wide angles count more, so that it makes no difference whether a face is cut in two.
    pub(super) fn even_way(&self, corners: &[u32]) -> DVec3 {
        let topology = self.topology;
        let parts: Vec<_> = corners
            .iter()
            .map(|&corner| {
                let here = self.place(topology.point(corner));
                let next = self.place(topology.point(topology.next(corner))) - here;
                let previous = self.place(topology.point(topology.previous(corner))) - here;
                let angle = match next.length_squared() * previous.length_squared() > 0.0 {
                    true => next.angle_between(previous),
                    false => 0.0,
                };
                let normal = self.face_normal(topology.face(corner));
                (normal.normalize_or_zero(), angle)
            })
            .collect();
        let sum: DVec3 = parts.iter().map(|&(normal, angle)| normal * angle).sum();
        let angles: f64 = parts.iter().map(|(_, angle)| angle).sum();
        // Between two faces back to back only rounding errors are left, which point anywhere.
        let way = match sum.length() > angles * 1e-5 {
            true => sum.normalize(),
            false => DVec3::ZERO,
        };
        let lean = parts
            .iter()
            .map(|(n, angle)| n.dot(way) * angle)
            .sum::<f64>();
        // A spike would fly off without a limit.
        match angles > 0.0 {
            true => way / (lean / angles).max(0.2),
            false => way,
        }
    }
}
