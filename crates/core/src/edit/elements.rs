//! Points, edges and faces that are selected, and what else is selected along with them.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::loops::{with_loops, with_rings};
use super::topology::{Sets, Topology};
use crate::document::ObjectId;
use crate::error::CoreError;
use crate::mesh::MeshData;

/// What is selected while editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum ElementKind {
    Points,
    Edges,
    Faces,
}

/// Parts of one mesh, all of the same kind. The numbers belong to the mesh as it is now: most
/// commands that change it number its parts anew.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Elements {
    /// Counted from 0.
    Points(Vec<u32>),
    /// Each as the two points that it joins.
    Edges(Vec<[u32; 2]>),
    /// Counted from 0.
    Faces(Vec<u32>),
}

/// How a new choice goes together with what is selected already.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum SelectHow {
    #[default]
    Replace,
    Add,
    Remove,
    /// Selected ones are removed, the others added.
    Toggle,
}

/// How a selection grows out of the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum SelectBy {
    All,
    Nothing,
    /// What was not selected.
    Invert,
    /// Everything that hangs together with it.
    Linked,
    /// One row more around it.
    More,
    /// One row less.
    Less,
    /// The whole line of edges that runs on through each selected edge, for example around a
    /// body. With faces: the row of quads through two selected neighbours.
    Loop,
    /// The edges that lie side by side with each selected one, like the rungs of a ladder.
    Ring,
}

/// The object that is being edited, and which of its parts are selected.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    pub object: ObjectId,
    /// If `mirror`, only the leading half of what is selected.
    pub elements: Arc<Elements>,
    /// Everything also happens on the other side of the object.
    pub mirror: bool,
}

impl Elements {
    pub fn none(kind: ElementKind) -> Self {
        match kind {
            ElementKind::Points => Self::Points(vec![]),
            ElementKind::Edges => Self::Edges(vec![]),
            ElementKind::Faces => Self::Faces(vec![]),
        }
    }

    pub fn kind(&self) -> ElementKind {
        match self {
            Self::Points(_) => ElementKind::Points,
            Self::Edges(_) => ElementKind::Edges,
            Self::Faces(_) => ElementKind::Faces,
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Points(list) | Self::Faces(list) => list.len(),
            Self::Edges(list) => list.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether all of those are among these; never if they are of another kind.
    pub(super) fn has_all(&self, those: &Self) -> bool {
        match (self, those) {
            (Self::Points(list), Self::Points(those)) | (Self::Faces(list), Self::Faces(those)) => {
                those.iter().all(|it| list.binary_search(it).is_ok())
            }
            (Self::Edges(list), Self::Edges(those)) => {
                those.iter().all(|it| list.binary_search(it).is_ok())
            }
            _ => false,
        }
    }

    /// Sorted, each once; refused if one of them does not exist.
    pub(crate) fn checked(self, topology: &Topology) -> Result<Self, CoreError> {
        let within = |list: Vec<u32>, count: usize| match tidy(list) {
            list if list.last().is_none_or(|&last| (last as usize) < count) => Ok(list),
            _ => Err(CoreError::NoSuchElement),
        };
        let mesh = topology.mesh;
        Ok(match self {
            Self::Points(list) => Self::Points(within(list, mesh.point_count())?),
            Self::Faces(list) => Self::Faces(within(list, mesh.face_count())?),
            Self::Edges(list) => {
                let exists = |&[a, b]: &[u32; 2]| topology.edge_between(a, b).is_some();
                if !list.iter().all(exists) {
                    return Err(CoreError::NoSuchElement);
                }
                let list = list.into_iter().map(|[a, b]| [a.min(b), a.max(b)]);
                Self::Edges(tidy(list.collect()))
            }
        })
    }

    pub(super) fn tidied(self) -> Self {
        match self {
            Self::Points(list) => Self::Points(tidy(list)),
            Self::Faces(list) => Self::Faces(tidy(list)),
            Self::Edges(list) => {
                let list = list.into_iter().map(|[a, b]| [a.min(b), a.max(b)]);
                Self::Edges(tidy(list.collect()))
            }
        }
    }

    /// Whether they can belong to this mesh. For what was stored; edges are only checked for
    /// their ends, because nothing breaks if one is not there.
    pub(crate) fn fit(&self, mesh: &MeshData) -> bool {
        let rises = |list: &[u32], count: usize| {
            list.is_sorted_by(|a, b| a < b) && list.last().is_none_or(|&it| (it as usize) < count)
        };
        match self {
            Self::Points(list) => rises(list, mesh.point_count()),
            Self::Faces(list) => rises(list, mesh.face_count()),
            Self::Edges(list) => {
                let exists = |&[a, b]: &[u32; 2]| a < b && (b as usize) < mesh.point_count();
                list.is_sorted_by(|a, b| a < b) && list.iter().all(exists)
            }
        }
    }

    /// Both must be of the same kind and tidy.
    pub(crate) fn combined(&self, new: Self, how: SelectHow) -> Self {
        match (self, new) {
            (Self::Points(old), Self::Points(new)) => Self::Points(combined(old, new, how)),
            (Self::Edges(old), Self::Edges(new)) => Self::Edges(combined(old, new, how)),
            (Self::Faces(old), Self::Faces(new)) => Self::Faces(combined(old, new, how)),
            (_, new) => new,
        }
    }

    pub(crate) fn changed(&self, by: SelectBy, topology: &Topology) -> Result<Self, CoreError> {
        let kind = self.kind();
        let mut marks = Marks::new(self, topology);
        match by {
            SelectBy::Nothing => return Ok(Self::none(kind)),
            SelectBy::All => marks.of_kind(kind).fill(true),
            SelectBy::Invert => marks
                .of_kind(kind)
                .iter_mut()
                .for_each(|mark| *mark ^= true),
            SelectBy::Linked => {
                let mut pieces = Sets::new(topology.mesh.point_count());
                for &[a, b] in topology.edges() {
                    pieces.join(a, b);
                }
                let mut is_hit = vec![false; topology.mesh.point_count()];
                for point in marks.point_list() {
                    is_hit[pieces.find(point) as usize] = true;
                }
                marks.set_touching(kind, topology, |point| is_hit[pieces.find(point) as usize]);
            }
            SelectBy::More => {
                let near = match kind {
                    ElementKind::Points => {
                        let points = marks.point_list().into_iter();
                        let edges = points.flat_map(|point| topology.edges_at(point));
                        let mut near = marks.points.clone();
                        for end in edges.flat_map(|&edge| topology.ends(edge)) {
                            near[end as usize] = true;
                        }
                        near
                    }
                    _ => marks.points.clone(),
                };
                marks.set_touching(kind, topology, |point| near[point as usize]);
            }
            // What touches anything that is not selected leaves the selection.
            SelectBy::Less => {
                let mut rest = self.changed(SelectBy::Invert, topology)?;
                rest = rest.changed(SelectBy::More, topology)?;
                return rest.changed(SelectBy::Invert, topology);
            }
            SelectBy::Loop => return with_loops(&marks, kind, topology),
            SelectBy::Ring => return with_rings(&marks, kind, topology),
        }
        Ok(marks.elements(kind, topology))
    }

    /// Everything of this kind that is selected along with these elements.
    pub(crate) fn turned_into(&self, kind: ElementKind, topology: &Topology) -> Self {
        Marks::new(self, topology).elements(kind, topology)
    }
}

fn tidy<T: Ord>(mut list: Vec<T>) -> Vec<T> {
    list.sort_unstable();
    list.dedup();
    list
}

fn combined<T: Ord + Copy>(old: &[T], new: Vec<T>, how: SelectHow) -> Vec<T> {
    let is_in = |list: &[T], item: &T| list.binary_search(item).is_ok();
    let old_ones = |stays: &dyn Fn(&T) -> bool| -> Vec<T> {
        old.iter().copied().filter(|item| stays(item)).collect()
    };
    match how {
        SelectHow::Replace => new,
        SelectHow::Remove => old_ones(&|item| !is_in(&new, item)),
        SelectHow::Add => tidy([old, &new].concat()),
        SelectHow::Toggle => {
            let mut all = old_ones(&|item| !is_in(&new, item));
            all.extend(new.iter().copied().filter(|item| !is_in(old, item)));
            tidy(all)
        }
    }
}

/// What a selection means for every point, edge and face. With points, whatever has all of its
/// points selected is selected too; an edge brings its ends along, a face its edges.
pub(crate) struct Marks {
    pub points: Vec<bool>,
    pub edges: Vec<bool>,
    pub faces: Vec<bool>,
}

impl Marks {
    pub fn new(elements: &Elements, topology: &Topology) -> Self {
        let mesh = topology.mesh;
        let mut marks = Self {
            points: vec![false; mesh.point_count()],
            edges: vec![false; topology.edge_count()],
            faces: vec![false; mesh.face_count()],
        };
        match elements {
            Elements::Points(list) => {
                for &point in list {
                    marks.points[point as usize] = true;
                }
                for (mark, ends) in marks.edges.iter_mut().zip(topology.edges()) {
                    *mark = ends.iter().all(|&end| marks.points[end as usize]);
                }
                for (mark, corners) in marks.faces.iter_mut().zip(mesh.faces()) {
                    *mark = corners.iter().all(|&point| marks.points[point as usize]);
                }
            }
            Elements::Edges(list) => {
                for &[a, b] in list {
                    if let Some(edge) = topology.edge_between(a, b) {
                        marks.edges[edge as usize] = true;
                        marks.points[a as usize] = true;
                        marks.points[b as usize] = true;
                    }
                }
                for (mark, face) in marks.faces.iter_mut().zip(0..) {
                    let mut sides = topology.corners(face);
                    *mark = sides.all(|side| marks.edges[topology.edge(side) as usize]);
                }
            }
            Elements::Faces(list) => {
                for &face in list {
                    marks.faces[face as usize] = true;
                    for corner in topology.corners(face) {
                        marks.edges[topology.edge(corner) as usize] = true;
                        marks.points[topology.point(corner) as usize] = true;
                    }
                }
            }
        }
        marks
    }

    pub fn elements(&self, kind: ElementKind, topology: &Topology) -> Elements {
        match kind {
            ElementKind::Points => Elements::Points(marked(&self.points).collect()),
            ElementKind::Faces => Elements::Faces(marked(&self.faces).collect()),
            ElementKind::Edges => {
                let edges = marked(&self.edges).map(|edge| topology.ends(edge));
                Elements::Edges(edges.collect())
            }
        }
    }

    fn of_kind(&mut self, kind: ElementKind) -> &mut [bool] {
        match kind {
            ElementKind::Points => &mut self.points,
            ElementKind::Edges => &mut self.edges,
            ElementKind::Faces => &mut self.faces,
        }
    }

    /// Selects everything of a kind that has one of these points.
    fn set_touching(
        &mut self,
        kind: ElementKind,
        topology: &Topology,
        mut is_hit: impl FnMut(u32) -> bool,
    ) {
        match kind {
            ElementKind::Points => {
                for (mark, point) in self.points.iter_mut().zip(0..) {
                    *mark = is_hit(point);
                }
            }
            ElementKind::Edges => {
                for (mark, ends) in self.edges.iter_mut().zip(topology.edges()) {
                    *mark = ends.iter().any(|&end| is_hit(end));
                }
            }
            ElementKind::Faces => {
                for (mark, corners) in self.faces.iter_mut().zip(topology.mesh.faces()) {
                    *mark = corners.iter().any(|&point| is_hit(point));
                }
            }
        }
    }

    pub fn has_face(&self, face: u32) -> bool {
        self.faces[face as usize]
    }

    pub fn has_edge(&self, edge: u32) -> bool {
        self.edges[edge as usize]
    }

    pub fn has_point(&self, point: u32) -> bool {
        self.points[point as usize]
    }

    /// The selected ones.
    pub fn face_list(&self) -> Vec<u32> {
        marked(&self.faces).collect()
    }

    pub fn edge_list(&self) -> Vec<u32> {
        marked(&self.edges).collect()
    }

    pub fn point_list(&self) -> Vec<u32> {
        marked(&self.points).collect()
    }
}

fn marked(marks: &[bool]) -> impl Iterator<Item = u32> {
    let marks = marks.iter().zip(0_u32..);
    marks.filter(|(mark, _)| **mark).map(|(_, index)| index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::cube;

    #[test]
    fn a_selection_can_change_its_kind() {
        let mesh = cube(1.0).unwrap();
        let topology = Topology::of(&mesh);
        let face = topology.points(2).to_vec();
        let points = Elements::Points(face.clone()).checked(&topology).unwrap();
        assert_eq!(
            points.turned_into(ElementKind::Faces, &topology),
            Elements::Faces(vec![2])
        );
        let edges = points.turned_into(ElementKind::Edges, &topology);
        assert_eq!(edges.len(), 4);
        assert_eq!(edges.turned_into(ElementKind::Points, &topology), points);
        // Three of four edges are no face, but still four points.
        let Elements::Edges(mut list) = edges else {
            panic!("edges expected")
        };
        list.pop();
        let edges = Elements::Edges(list);
        let faces = edges.turned_into(ElementKind::Faces, &topology);
        assert!(faces.is_empty());
        assert_eq!(edges.turned_into(ElementKind::Points, &topology), points);
    }

    #[test]
    fn choices_are_combined() {
        let old = Elements::Faces(vec![1, 3, 5]);
        for (how, expected) in [
            (SelectHow::Replace, vec![3, 4]),
            (SelectHow::Add, vec![1, 3, 4, 5]),
            (SelectHow::Remove, vec![1, 5]),
            (SelectHow::Toggle, vec![1, 4, 5]),
        ] {
            let new = Elements::Faces(vec![3, 4]);
            assert_eq!(old.combined(new, how), Elements::Faces(expected), "{how:?}");
        }
    }

    #[test]
    fn what_does_not_exist_cannot_be_selected() {
        let mesh = cube(1.0).unwrap();
        let topology = Topology::of(&mesh);
        for wrong in [
            Elements::Points(vec![8]),
            Elements::Faces(vec![0, 6]),
            Elements::Edges(vec![[0, 6]]),
            Elements::Edges(vec![[0, 99]]),
        ] {
            assert_eq!(wrong.checked(&topology), Err(CoreError::NoSuchElement));
        }
        let messy = Elements::Faces(vec![5, 0, 5]).checked(&topology);
        assert_eq!(messy, Ok(Elements::Faces(vec![0, 5])));
    }
}
