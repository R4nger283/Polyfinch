//! Mirror editing: whatever is done on one side of the object also happens on the other one. The
//! mirror stands in the object's origin, upright and facing its X axis.
//!
//! The document keeps only one half of what is selected, that on the leading side, along with
//! everything that has no mirror image. The tools get both halves and work on both at once; what
//! goes in some direction does so on the leading side, and its mirror image on the other one.

use std::sync::Arc;

use glam::DVec3;

use super::elements::{Edit, Elements, SelectHow};
use super::pairs::{Pairs, ROUNDING};
use super::space::exact;
use super::topology::Topology;
use super::{Work, elements::Marks, space::Space};
use crate::document::Document;
use crate::error::CoreError;
use crate::mesh::MeshData;

pub(super) struct Mirror<'a> {
    topology: &'a Topology<'a>,
    /// For every point its mirror image; itself if it lies in the mirror.
    images: Vec<Option<u32>>,
    near: f64,
    /// 1 if the side towards +X leads, otherwise -1.
    side: f64,
}

pub(super) fn flipped(place: DVec3) -> DVec3 {
    DVec3::new(-place.x, place.y, place.z)
}

/// Whether the mirror stands somewhere else, and not only because of rounding, once the origin of
/// an object has been moved along its X axis.
pub(super) fn moves_mirror(mesh: &MeshData, by: f32) -> bool {
    let size = mesh.bounds().unwrap_or_default().size();
    f64::from(by.abs()) > f64::from(size.into_iter().fold(0.0, f32::max)) * ROUNDING
}

impl<'a> Mirror<'a> {
    pub fn of(topology: &'a Topology<'a>) -> Self {
        let Pairs { images, near } = Pairs::of(topology);
        Self {
            topology,
            images,
            near,
            side: 1.0,
        }
    }

    pub fn topology(&self) -> &Topology<'a> {
        self.topology
    }

    /// Follows the side on which most of these are.
    pub fn led_by(mut self, elements: &Elements) -> Self {
        self.side = self.side_of(elements).unwrap_or(self.side);
        self
    }

    /// 1 if the side towards +X leads, otherwise -1.
    pub fn side(&self) -> f64 {
        self.side
    }

    pub fn with_side(self, side: f64) -> Self {
        Self { side, ..self }
    }

    /// Whether anything at all has a mirror image.
    pub fn finds_images(&self) -> bool {
        let images = self.images.iter().zip(0..);
        images
            .into_iter()
            .any(|(&image, own)| image.is_some_and(|image| image != own))
    }

    /// 0 in the mirror, otherwise 1 on the leading side and -1 on the other one.
    pub fn side_at(&self, place: DVec3) -> f64 {
        match place.x.abs() <= self.near {
            true => 0.0,
            false => place.x.signum() * self.side,
        }
    }

    /// A place on the leading side, or in the mirror if it lies behind it.
    pub fn stopped(&self, place: DVec3) -> DVec3 {
        match place.x * self.side < 0.0 {
            true => DVec3 { x: 0.0, ..place },
            false => place,
        }
    }

    pub fn image(&self, point: u32) -> Option<u32> {
        self.images[point as usize]
    }

    pub fn image_of_edge(&self, [a, b]: [u32; 2]) -> Option<[u32; 2]> {
        let image = [self.image(a)?, self.image(b)?];
        let exists = self.topology.edge_between(image[0], image[1]).is_some();
        exists.then_some(image)
    }

    /// Of two faces back to back the one that looks the same way in the mirror.
    pub fn image_of_face(&self, face: u32) -> Option<u32> {
        let points = self.topology.points(face);
        // Around the point with the fewest faces: around others there may be very many.
        let mut near: Option<(u32, &[u32])> = None;
        for &point in points {
            let there = self.topology.corners_at(self.image(point)?);
            let least = near.filter(|(_, it)| it.len() <= there.len());
            near = least.or(Some((point, there)));
        }
        let (point, near) = near?;
        let around = |corners: &'a [u32]| corners.iter().map(|&corner| self.topology.face(corner));
        let mut near = around(near).filter(|&it| self.topology.points(it).len() == points.len());
        let mut alike = near.clone().filter(|&image| self.looks_alike(face, image));
        if let Some(first) = alike.next() {
            let Some(second) = alike.next() else {
                return Some(first);
            };
            // Of several that lie on each other and look the same way, the second one belongs to
            // the second one.
            let own = around(self.topology.corners_at(point));
            let before = own.filter(|&it| it < face && self.looks_alike(it, first));
            let mut alike = [first, second].into_iter().chain(alike);
            return alike.nth(before.count()).or(Some(first));
        }
        let images = points.iter().filter_map(|&point| self.image(point));
        let images = super::merge::sorted(&images.collect::<Vec<_>>());
        near.find(|&it| super::merge::sorted(self.topology.points(it)) == images)
    }

    /// Whether the points of the one follow each other like the images of those of the other. In
    /// a mirror the order runs backwards.
    pub fn looks_alike(&self, face: u32, image: u32) -> bool {
        let (points, there) = (self.topology.points(face), self.topology.points(image));
        let first = points.first().and_then(|&point| self.image(point));
        let first = there.iter().position(|&point| Some(point) == first);
        first.is_some_and(|first| {
            let (until, after) = there.split_at(first + 1);
            let backwards = until.iter().rev().chain(after.iter().rev());
            let mut pairs = points.iter().zip(backwards);
            points.len() == there.len()
                && pairs.all(|(&point, &image)| self.image(point) == Some(image))
        })
    }

    /// Along with their mirror images.
    pub fn both(&self, elements: &Elements) -> Elements {
        match elements {
            Elements::Points(list) => {
                let images = list.iter().filter_map(|&point| self.image(point));
                Elements::Points(list.iter().copied().chain(images).collect())
            }
            Elements::Faces(list) => {
                let images = list.iter().filter_map(|&face| self.image_of_face(face));
                Elements::Faces(list.iter().copied().chain(images).collect())
            }
            Elements::Edges(list) => {
                let images = list.iter().filter_map(|&edge| self.image_of_edge(edge));
                Elements::Edges(list.iter().copied().chain(images).collect())
            }
        }
        .tidied()
    }

    /// Without the mirror images on the side that follows.
    pub fn leading(&self, elements: Elements) -> Elements {
        let is_image = |points: &[u32], has_image: bool| {
            has_image && self.middle(points) * self.side < -self.near
        };
        match elements {
            Elements::Points(mut list) => {
                list.retain(|&point| !is_image(&[point], self.image(point).is_some()));
                Elements::Points(list)
            }
            Elements::Edges(mut list) => {
                list.retain(|&edge| !is_image(&edge, self.image_of_edge(edge).is_some()));
                Elements::Edges(list)
            }
            Elements::Faces(mut list) => {
                list.retain(|&face| {
                    let points = self.topology.points(face);
                    !is_image(points, self.image_of_face(face).is_some())
                });
                Elements::Faces(list)
            }
        }
    }

    /// 1 or -1; `None` if they are in the middle. Those without a mirror image do not count as
    /// long as there are others.
    fn side_of(&self, elements: &Elements) -> Option<f64> {
        let places: Vec<(f64, bool)> = match elements {
            Elements::Points(list) => {
                let points = list.iter();
                points
                    .map(|&point| (self.middle(&[point]), self.image(point).is_some()))
                    .collect()
            }
            Elements::Edges(list) => {
                let edges = list.iter();
                edges
                    .map(|&edge| (self.middle(&edge), self.image_of_edge(edge).is_some()))
                    .collect()
            }
            Elements::Faces(list) => {
                let faces = list.iter();
                faces
                    .map(|&face| {
                        let points = self.topology.points(face);
                        (self.middle(points), self.image_of_face(face).is_some())
                    })
                    .collect()
            }
        };
        let sum = |of: &dyn Fn(bool) -> bool| {
            let beside = places
                .iter()
                .filter(|(x, has_image)| x.abs() > self.near && of(*has_image));
            beside.map(|(x, _)| x).sum::<f64>()
        };
        let sum = Some(sum(&|has_image| has_image))
            .filter(|sum| sum.abs() > self.near)
            .unwrap_or_else(|| sum(&|has_image| !has_image));
        (sum.abs() > self.near).then(|| sum.signum())
    }

    fn middle(&self, points: &[u32]) -> f64 {
        let points = points.iter();
        let count = points.len() as f64;
        let x = |&point: &u32| f64::from(self.topology.mesh.points()[point as usize][0]);
        points.map(x).sum::<f64>() / count
    }
}

impl Document {
    /// What the tools work with. The marks include the mirror images.
    pub(super) fn work<'a>(
        &self,
        edit: &Edit,
        topology: &'a Topology<'a>,
    ) -> Result<Work<'a>, CoreError> {
        let mirror = edit
            .mirror
            .then(|| Mirror::of(topology).led_by(&edit.elements));
        let marks = match &mirror {
            Some(mirror) => Marks::new(&mirror.both(&edit.elements), topology),
            None => Marks::new(&edit.elements, topology),
        };
        Ok(Work {
            kind: edit.elements.kind(),
            space: Space::of(self.object(edit.object)?.transform),
            marks,
            topology,
            mirror,
        })
    }

    /// Everything that is selected, also as a mirror image.
    pub(crate) fn all_marked(&self, edit: &Edit, topology: &Topology) -> Arc<Elements> {
        match edit.mirror && !edit.elements.is_empty() {
            true => Arc::new(Mirror::of(topology).both(&edit.elements)),
            false => Arc::clone(&edit.elements),
        }
    }

    pub(crate) fn select_elements(
        &mut self,
        elements: Elements,
        how: SelectHow,
    ) -> Result<(), CoreError> {
        self.change_edit(|edit, topology| {
            let new = elements.checked(topology)?;
            if !edit.mirror {
                return Ok(edit.elements.combined(new, how));
            }
            let mirror = Mirror::of(topology).led_by(&edit.elements).led_by(&new);
            let all = mirror.both(&edit.elements);
            Ok(mirror.leading(all.combined(mirror.both(&new), how)))
        })
    }

    /// Changes which parts are selected.
    pub(crate) fn mark(
        &mut self,
        change: impl FnOnce(&Elements, &Topology) -> Result<Elements, CoreError>,
    ) -> Result<(), CoreError> {
        self.change_edit(|edit, topology| {
            if !edit.mirror {
                return change(&edit.elements, topology);
            }
            let mirror = Mirror::of(topology).led_by(&edit.elements);
            let changed = change(&mirror.both(&edit.elements), topology)?;
            Ok(mirror.leading(mirror.both(&changed)))
        })
    }

    pub(crate) fn set_mirror(&mut self, on: bool) -> Result<(), CoreError> {
        let mut edit = self.editing()?.clone();
        let mesh = Arc::clone(self.mesh(self.object(edit.object)?.mesh)?);
        let topology = Topology::of(&mesh);
        let mirror = Mirror::of(&topology).led_by(&edit.elements);
        if on && !mirror.finds_images() {
            return Err(CoreError::NotSymmetric);
        }
        if edit.mirror || on {
            let all = mirror.both(&edit.elements);
            edit.elements = Arc::new(if on { mirror.leading(all) } else { all });
        }
        edit.mirror = on;
        self.set_edit(Some(edit));
        Ok(())
    }

    fn change_edit(
        &mut self,
        change: impl FnOnce(&Edit, &Topology) -> Result<Elements, CoreError>,
    ) -> Result<(), CoreError> {
        let edit = self.editing()?.clone();
        let mesh = Arc::clone(self.mesh(self.object(edit.object)?.mesh)?);
        let elements = Arc::new(change(&edit, &Topology::of(&mesh))?);
        self.set_edit(Some(Edit { elements, ..edit }));
        Ok(())
    }
}

impl Work<'_> {
    /// 1 on the leading side, 0 in the mirror, otherwise -1. Without a mirror all points lead.
    fn side_of(&self, point: u32) -> f64 {
        let place = exact(self.topology.mesh.points()[point as usize]);
        let mirror = self.mirror.as_ref();
        mirror.map_or(1.0, |mirror| mirror.side_at(place))
    }

    /// A direction in the world as it is at one of the points: the mirror image of it on the side
    /// that follows, and without leaving the mirror in there.
    pub(super) fn way_at(&self, point: u32, way: DVec3) -> DVec3 {
        self.way_on(self.side_of(point), way)
    }

    fn way_on(&self, side: f64, way: DVec3) -> DVec3 {
        if side > 0.0 {
            return way;
        }
        let mut own = self.space.shift(way);
        own.x *= side;
        self.space.shift_out(own)
    }

    /// Where something goes that has no direction of its own: up, and on the side that follows
    /// where the mirror shows that. What is in the mirror, or `runs_through` it, stays in there.
    pub(super) fn upwards(&self, point: u32, runs_through: bool) -> DVec3 {
        let side = if runs_through {
            0.0
        } else {
            self.side_of(point)
        };
        let way = self.way_on(side, DVec3::Z);
        // The mirror of an object that has been tipped over lies flat.
        match way.length() > 1e-3 {
            true => way.normalize(),
            false => self.space.shift_out(DVec3::Z).normalize_or(DVec3::Z),
        }
    }

    /// The mirror image of a point, if there is a mirror and it has one.
    pub(super) fn image(&self, point: u32) -> Option<u32> {
        self.mirror.as_ref()?.image(point)
    }

    /// For tools that do something on one side and then repeat it on the other one: for every
    /// face its mirror image, and whether it is the one of the two that is repeated. Those
    /// without an image stand for themselves.
    pub(super) fn face_images(&self) -> Vec<(Option<u32>, bool)> {
        let faces = 0..self.topology.mesh.face_count() as u32;
        let Some(mirror) = &self.mirror else {
            return faces.map(|_| (None, true)).collect();
        };
        let images: Vec<_> = faces.map(|face| mirror.image_of_face(face)).collect();
        let leads = |face: u32| self.leads(self.topology.points(face));
        let part = |(face, image): (u32, &Option<u32>)| {
            let image = image.filter(|&image| images[image as usize] == Some(face));
            let first = image.is_none_or(|image| match (leads(face), leads(image)) {
                (one, other) if one == other => face <= image,
                (one, _) => one,
            });
            (image, first)
        };
        (0..).zip(&images).map(part).collect()
    }

    /// Without what leads away from the mirror.
    pub(super) fn along_mirror(&self, way: DVec3) -> DVec3 {
        let own = self.space.shift(way);
        self.space.shift_out(DVec3 { x: 0.0, ..own })
    }

    /// Whether these points belong to the side that the hand is on, or to both.
    pub(super) fn leads(&self, points: &[u32]) -> bool {
        let mirror = self.mirror.as_ref();
        mirror.is_none_or(|it| it.middle(points) * it.side >= -it.near)
    }

    /// The place in the world of the point in the mirror that is nearest to this one.
    pub(super) fn place_in_mirror(&self, point: u32) -> DVec3 {
        let place = exact(self.topology.mesh.points()[point as usize]);
        self.space.to_world_exact(DVec3 { x: 0.0, ..place })
    }

    /// Whether a point is on the side that follows.
    pub(super) fn follows(&self, point: u32) -> bool {
        self.side_of(point) < 0.0
    }

    /// The same way, but in the mirror without leaving it.
    pub(super) fn way_in_mirror(&self, point: u32, way: DVec3) -> DVec3 {
        let place = exact(self.topology.mesh.points()[point as usize]);
        match &self.mirror {
            Some(mirror) if mirror.side_at(place) == 0.0 => self.way_at(point, way),
            _ => way,
        }
    }

    /// The ends of these edges, each followed by its mirror image with the ends in the same
    /// order: whatever depends on the order then comes out alike. Along with whether it is an
    /// image.
    pub(super) fn starts(&self, edges: &[u32]) -> Vec<([u32; 2], bool)> {
        let ends = edges.iter().map(|&edge| self.topology.ends(edge));
        let Some(mirror) = &self.mirror else {
            return ends.map(|ends| (ends, false)).collect();
        };
        let image = |ends: [u32; 2]| {
            let image = mirror.image_of_edge(ends);
            image.filter(|image| !image.iter().all(|point| ends.contains(point)))
        };
        let is_image = |ends: &[u32; 2]| {
            mirror.middle(ends) * mirror.side < -mirror.near && image(*ends).is_some()
        };
        let originals = ends.filter(|ends| !is_image(ends));
        originals
            .flat_map(|ends| [Some((ends, false)), image(ends).map(|image| (image, true))])
            .flatten()
            .collect()
    }

    /// Only what is selected on the leading side and in the mirror, for tools that would take both
    /// halves for one thing. `None` if something runs through the mirror and joins them.
    pub(super) fn leading_half(&self) -> Option<Work<'_>> {
        let mirror = self.mirror.as_ref()?;
        let runs_through = |edge: u32| {
            let ends = self.topology.ends(edge).map(|end| self.side_of(end));
            ends[0] * ends[1] < 0.0
        };
        if self.marks.edge_list().into_iter().any(runs_through) {
            return None;
        }
        let half = mirror.leading(self.marks.elements(self.kind, self.topology));
        let marks = Marks::new(&half, self.topology);
        let is_half = !marks.point_list().iter().any(|&point| self.follows(point));
        is_half.then_some(Work {
            marks,
            mirror: None,
            ..*self
        })
    }

    /// The other way around, so that it faces the same way seen in the mirror. `None` if there is
    /// none or if it is the same again.
    pub(super) fn image_of_outline(&self, outline: &[u32]) -> Option<Vec<u32>> {
        let mirror = self.mirror.as_ref()?;
        let images = outline.iter().rev().map(|&point| mirror.image(point));
        let images: Vec<_> = images.collect::<Option<_>>()?;
        (super::merge::sorted(&images) != super::merge::sorted(outline)).then_some(images)
    }

    /// Whether an outline runs from side to side in another way than its mirror image does, though
    /// both go through the same points. Then it has no image, and no face there is even.
    pub(super) fn is_uneven(&self, outline: &[u32]) -> bool {
        let images = outline.iter().rev().map(|&point| self.image(point));
        let Some(images) = images.collect::<Option<Vec<_>>>() else {
            return false;
        };
        let lies_in_mirror = images.iter().eq(outline.iter().rev());
        let count = outline.len();
        let is_same = |start: usize| {
            images
                .iter()
                .eq(outline.iter().cycle().skip(start).take(count))
        };
        self.image_of_outline(outline).is_none() && !lies_in_mirror && !(0..count).any(is_same)
    }

    /// These points, in rising order, one by one; or together with their mirror images, for tools
    /// where the next one depends on what has become of the last.
    pub(super) fn in_pairs(&self, points: &[u32]) -> Vec<Vec<u32>> {
        let image = |point: u32| {
            let image = self.mirror.as_ref()?.image(point)?;
            (image != point && points.binary_search(&image).is_ok()).then_some(image)
        };
        let pairs = points.iter().filter_map(|&point| match image(point) {
            Some(image) if image < point => None,
            Some(image) => Some(vec![point, image]),
            None => Some(vec![point]),
        });
        pairs.collect()
    }

    /// Whether these faces around a point in the mirror have to stay in it. They need not if
    /// their mirror images come apart from them there.
    pub(super) fn stays_in_mirror(&self, point: u32, faces: &[u32]) -> bool {
        let Some(mirror) = &self.mirror else {
            return false;
        };
        // Any of them: which one is the first is not the same on both sides.
        let is_held = |&face: &u32| {
            let image = mirror.image_of_face(face);
            image.is_none_or(|image| faces.contains(&image))
        };
        let place = exact(self.topology.mesh.points()[point as usize]);
        mirror.side_at(place) == 0.0 && faces.iter().any(is_held)
    }
}
