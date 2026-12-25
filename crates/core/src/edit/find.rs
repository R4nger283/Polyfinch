//! Chooses parts of a mesh by what they are like: by a trait of their own, or like those that are
//! selected already.

use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

use glam::DVec3;
use serde::{Deserialize, Serialize};

use super::inside::faces_inside;
use super::places::Places;
use super::topology::Topology;
use super::{Edit, ElementKind, Elements, Work};
use crate::document::Document;
use crate::error::CoreError;

/// What sets some points, edges or faces apart from the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum ElementTrait {
    /// Edges with only one face.
    OpenEdges,
    /// Edges with three or more faces.
    CrowdedEdges,
    /// Edges without a face, and points without an edge.
    Loose,
    /// Faces inside of a closed body, such as walls between its rooms. Nobody sees them from
    /// outside. Where a hole leads into a room, its walls do not count.
    InteriorFaces,
    /// Faces with three corners.
    Triangles,
    /// Faces with more than four corners.
    ManySided,
    /// Edges between two faces that bend by more than `angle`.
    SharpEdges,
}

/// In what respect parts are alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum SimilarBy {
    /// The area of faces, the length of edges. Not for points.
    Size,
    /// Where faces look, which way edges run. Not for points.
    Direction,
    /// How many edges a point has, how many faces an edge, how many corners a face.
    Count,
}

/// Differences that are only rounding: of angles in radians, of sizes as a part of them.
pub(super) const ROUNDING: f64 = 1e-4;

impl Document {
    /// Selects what `find` answers. It gets all that is selected as marks, and the leading half
    /// of it as elements.
    pub(super) fn choose(
        &mut self,
        find: impl FnOnce(&Work, &Elements) -> Result<Elements, CoreError>,
    ) -> Result<(), CoreError> {
        let edit = self.editing()?.clone();
        let mesh = Arc::clone(self.mesh(self.object(edit.object)?.mesh)?);
        let topology = Topology::of(&mesh);
        let work = self.work(&edit, &topology)?;
        let found = find(&work, &edit.elements)?.tidied();
        if found.is_empty() {
            return Err(CoreError::NothingFound);
        }
        let elements = match &work.mirror {
            Some(mirror) => mirror.leading(mirror.both(&found)),
            None => found,
        };
        if elements == *edit.elements {
            return Err(CoreError::NothingChanges);
        }
        let elements = Arc::new(elements);
        self.set_edit(Some(Edit { elements, ..edit }));
        Ok(())
    }

    /// `angle` in radians, only for sharp edges.
    pub(crate) fn select_trait(
        &mut self,
        which: ElementTrait,
        angle: f32,
    ) -> Result<(), CoreError> {
        let angle = checked_angle(angle)?;
        self.choose(|work, _| Ok(with_trait(work, which, angle)))
    }

    /// `difference` is for sizes and a part of them, `angle` for directions and in radians.
    pub(crate) fn select_similar(
        &mut self,
        by: SimilarBy,
        difference: f32,
        angle: f32,
    ) -> Result<(), CoreError> {
        let angle = checked_angle(angle)?;
        let difference = checked_value(difference, 0.0, 1.0)?;
        self.choose(|work, _| similar(work, by, difference, angle))
    }
}

pub(super) fn checked_angle(angle: f32) -> Result<f64, CoreError> {
    let angle = f64::from(angle);
    match (0.0..=FRAC_PI_2 + 1e-6).contains(&angle) {
        true => Ok(angle),
        false => Err(CoreError::AngleOutOfRange),
    }
}

/// Both ends of the range are allowed.
pub(super) fn checked_value(value: f32, min: f32, max: f32) -> Result<f64, CoreError> {
    match (min..=max).contains(&value) {
        true => Ok(f64::from(value)),
        false => Err(CoreError::ValueOutOfRange { min, max }),
    }
}

/// Keeps the kind of selection where that can show the result.
fn with_trait(work: &Work, which: ElementTrait, angle: f64) -> Elements {
    let topology = work.topology;
    let edges = |fits: &dyn Fn(u32) -> bool| {
        let all = 0..topology.edge_count() as u32;
        let edges = all.filter(|&edge| fits(edge));
        let edges = Elements::Edges(edges.map(|edge| topology.ends(edge)).collect());
        match work.kind {
            ElementKind::Points => edges.turned_into(ElementKind::Points, topology),
            _ => edges,
        }
    };
    let faces = |fits: &dyn Fn(usize) -> bool| {
        let all = 0..topology.mesh.face_count() as u32;
        Elements::Faces(
            all.filter(|&face| fits(topology.points(face).len()))
                .collect(),
        )
    };
    match which {
        ElementTrait::OpenEdges => edges(&|edge| topology.sides(edge).len() == 1),
        ElementTrait::CrowdedEdges => edges(&|edge| topology.sides(edge).len() > 2),
        ElementTrait::SharpEdges => {
            let normals = work.face_normals();
            let bend = |edge| work.bend_between(edge, |face| normals[face as usize]);
            edges(&|edge| bend(edge).is_some_and(|bend| bend > angle + ROUNDING))
        }
        ElementTrait::Triangles => faces(&|corners| corners == 3),
        ElementTrait::ManySided => faces(&|corners| corners > 4),
        ElementTrait::InteriorFaces => Elements::Faces(faces_inside(work)),
        ElementTrait::Loose => {
            let wires = topology.mesh.loose_edges();
            let all = 0..topology.mesh.point_count() as u32;
            let points = all.filter(|&point| topology.corners_at(point).is_empty());
            let points: Vec<_> = points.collect();
            // Ends that belong to a face as well are not loose, so points cannot show a wire
            // between two of them.
            match wires.is_empty() || (work.kind == ElementKind::Points && !points.is_empty()) {
                true => Elements::Points(points),
                false => Elements::Edges(wires.to_vec()),
            }
        }
    }
}

fn similar(work: &Work, by: SimilarBy, difference: f64, angle: f64) -> Result<Elements, CoreError> {
    let topology = work.topology;
    let (marked, count) = match work.kind {
        ElementKind::Points => (work.marks.point_list(), topology.mesh.point_count()),
        ElementKind::Edges => (work.marks.edge_list(), topology.edge_count()),
        ElementKind::Faces => (work.marks.face_list(), topology.mesh.face_count()),
    };
    if marked.is_empty() {
        return Err(CoreError::NoElements);
    }
    if work.kind == ElementKind::Points && by != SimilarBy::Count {
        return Err(CoreError::NeedsEdges);
    }
    let all = 0..count as u32;
    let found: Vec<u32> = match by {
        SimilarBy::Count => {
            let number = |it: u32| match work.kind {
                ElementKind::Points => topology.edges_at(it).len(),
                ElementKind::Edges => topology.sides(it).len(),
                ElementKind::Faces => topology.points(it).len(),
            };
            let mut wanted: Vec<_> = marked.iter().map(|&it| number(it)).collect();
            wanted.sort_unstable();
            wanted.dedup();
            all.filter(|&it| wanted.binary_search(&number(it)).is_ok())
                .collect()
        }
        SimilarBy::Size => {
            let size = |it: u32| match work.kind {
                ElementKind::Faces => work.face_normal(it).length(),
                _ => work.edge_way(it).length(),
            };
            let mut wanted: Vec<_> = marked.iter().map(|&it| size(it)).collect();
            wanted.sort_unstable_by(f64::total_cmp);
            let (more, less) = (1.0 + difference + ROUNDING, 1.0 - difference - ROUNDING);
            // Is there one of which this is at most that much more and at most that much less?
            all.filter(|&it| {
                let size = size(it);
                let first = wanted.partition_point(|&other| other * more < size);
                wanted.get(first).is_some_and(|other| other * less <= size)
            })
            .collect()
        }
        SimilarBy::Direction => {
            let way = |it: u32| match work.kind {
                ElementKind::Faces => work.face_normal(it).normalize_or_zero(),
                _ => work.edge_way(it).normalize_or_zero(),
            };
            let ways = marked.iter().map(|&it| way(it));
            let ways: Vec<_> = ways.filter(|&way| way != DVec3::ZERO).collect();
            let wanted = Places::new(ways);
            // Directions as places on a ball: how far apart they are there says the angle.
            let reach = 2.0 * (f64::midpoint(angle, ROUNDING)).sin();
            let is_wanted = |way: DVec3| wanted.nearest(way, reach).is_some();
            let mut is_found = vec![false; count];
            for &it in &marked {
                is_found[it as usize] = true;
            }
            all.filter(|&it| {
                let way = way(it);
                // An edge runs both ways.
                let turned = work.kind == ElementKind::Edges && is_wanted(-way);
                is_found[it as usize] || (way != DVec3::ZERO && (turned || is_wanted(way)))
            })
            .collect()
        }
    };
    Ok(match work.kind {
        ElementKind::Points => Elements::Points(found),
        ElementKind::Faces => Elements::Faces(found),
        ElementKind::Edges => {
            let edges = found.into_iter().map(|edge| topology.ends(edge));
            Elements::Edges(edges.collect())
        }
    })
}

impl Work<'_> {
    /// From the lower end of an edge to the higher one, in the world.
    pub(super) fn edge_way(&self, edge: u32) -> DVec3 {
        let [a, b] = self.topology.ends(edge);
        self.place(b) - self.place(a)
    }

    /// The angle in radians between the two faces of an edge, 0 where they lie in one plane.
    /// `None` if there are not two of them, or one has no area.
    pub(super) fn bend(&self, edge: u32) -> Option<f64> {
        self.bend_between(edge, |face| self.face_normal(face))
    }

    /// The same with normals that are known already.
    fn bend_between(&self, edge: u32, normal: impl Fn(u32) -> DVec3) -> Option<f64> {
        let &[a, b] = self.topology.sides(edge) else {
            return None;
        };
        let [one, other] = [a, b].map(|side| normal(self.topology.face(side)));
        if one == DVec3::ZERO || other == DVec3::ZERO {
            return None;
        }
        // Whether they agree on which side is the front makes no difference to the shape.
        match self.topology.point(a) == self.topology.point(b) {
            true => Some(one.angle_between(-other)),
            false => Some(one.angle_between(other)),
        }
    }
}

/// 30 degrees.
pub(crate) fn usual_sharpness() -> f32 {
    std::f32::consts::FRAC_PI_6
}

/// One in a hundred.
pub(crate) fn usual_difference() -> f32 {
    0.01
}

/// One degree.
pub(crate) fn usual_angle() -> f32 {
    std::f32::consts::PI / 180.0
}
