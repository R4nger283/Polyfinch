use std::cmp::Reverse;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use thiserror::Error;

use crate::coat::{BARE, Coat, cleaned, mixed, over};
use crate::edit::Links;
use crate::material::Color;
use crate::text::Text;
use crate::unwrap::Laid;

/// Compact mesh storage: what the document keeps and what display code reads.
///
/// A face is a run of corners, a corner names a point. Faces may have any number of corners
/// (n-gons).
///
/// The fields are private so that every `MeshData` in the program has passed [`validate`].
/// Each array is its own `Arc`, so changing one later does not copy the others.
///
/// [`validate`]: MeshData::validate
#[derive(Debug, Clone)]
pub struct MeshData {
    points: Arc<Vec<[f32; 3]>>,
    /// One entry per face plus a final one equal to the corner count:
    /// face `f` owns the corners `face_starts[f]..face_starts[f + 1]`.
    face_starts: Arc<Vec<u32>>,
    /// Point index of every corner.
    corners: Arc<Vec<u32>>,
    /// Edges that belong to no face: the lower point first, sorted, each once.
    loose_edges: Arc<Vec<[u32; 2]>>,
    /// For every face whether it is shown as part of a curved surface. Empty when none is, so
    /// that equal meshes have equal arrays.
    smooth: Arc<Vec<bool>>,
    /// For every face which of the materials of the object it has. Empty when all have the first.
    slots: Arc<Vec<u16>>,
    /// One more than the highest of them.
    slot_count: usize,
    /// Edges of faces with a look of their own: the lower point first, sorted, each once.
    edge_marks: Arc<Vec<MarkedEdge>>,
    /// For every corner its place in the picture that a face may show: 0 to 1 is once across it,
    /// from the left and from below. Empty when nobody has laid it out.
    uvs: Arc<Vec<[f32; 2]>>,
    /// How these places have come about. `None` if there are none.
    laid: Option<Laid>,
    /// For every point what has been painted there by hand. Empty when nothing has.
    coats: Arc<Vec<Coat>>,
    /// What it was written from. Every other change makes it a shape like any other, so all that
    /// builds or changes a mesh leaves this out.
    text: Option<Arc<Text>>,
    /// Kept because every list of objects asks for it.
    bounds: Option<Bounds>,
    links: KnownLinks,
}

/// Who is next to whom, which is the same for all meshes with these faces and edges. Known as
/// long as somebody keeps it: the table is larger than the mesh.
#[derive(Debug, Clone, Default)]
struct KnownLinks(Arc<Mutex<Weak<Links>>>);

/// Costs nothing for copies, which share their arrays, however large they are.
impl PartialEq for MeshData {
    fn eq(&self, other: &Self) -> bool {
        same(&self.points, &other.points)
            && self.has_same_parts(other)
            && self.looks_like(other)
            && self.laid == other.laid
            && self.text == other.text
    }
}

fn same<T: PartialEq>(a: &Arc<Vec<T>>, b: &Arc<Vec<T>>) -> bool {
    Arc::ptr_eq(a, b) || a == b
}

impl KnownLinks {
    fn lock(&self) -> MutexGuard<'_, Weak<Links>> {
        // Nothing in there can be left half done.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// How the surface goes on across an edge between two smooth faces. Edges without a look of their
/// own go by the angle there (see `render.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Look {
    Sharp,
    Soft,
}

/// An edge, as the two points that it joins, and its look.
pub type EdgeLook = ([u32; 2], Look);

/// Everything that can be said about an edge. Tools carry it along as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct EdgeMark {
    /// `None` if the angle decides.
    pub look: Option<Look>,
    /// The surface is cut open here when it is laid out flat for a picture (`unwrap.rs`).
    pub is_seam: bool,
}

/// An edge, as the two points that it joins, and what is said about it.
pub type MarkedEdge = ([u32; 2], EdgeMark);

impl From<Look> for EdgeMark {
    fn from(look: Look) -> Self {
        Self {
            look: Some(look),
            is_seam: false,
        }
    }
}

impl EdgeMark {
    pub(crate) const SEAM: Self = Self {
        look: None,
        is_seam: true,
    };

    /// For two edges that have become one: sharp if one of them was.
    pub(crate) fn joined(self, other: Self) -> Self {
        Self {
            look: self.look.into_iter().chain(other.look).min(),
            is_seam: self.is_seam || other.is_seam,
        }
    }

    /// The same, but where the looks differ this one counts.
    pub(crate) fn or(self, other: Self) -> Self {
        Self {
            look: self.look.or(other.look),
            is_seam: self.is_seam || other.is_seam,
        }
    }

    /// For edges in a row that have become one: only what is said about all of them.
    pub(crate) fn in_common(self, other: Self) -> Self {
        Self {
            look: self.look.filter(|_| self.look == other.look),
            is_seam: self.is_seam && other.is_seam,
        }
    }

    pub(crate) fn says_nothing(self) -> bool {
        self == Self::default()
    }
}

/// Sorts them, and joins those of the same edge.
pub(crate) fn sort_marks(marks: &mut Vec<MarkedEdge>) {
    marks.sort_unstable();
    marks.dedup_by(|(edge, mark), (kept, all)| {
        let is_same = edge == kept;
        if is_same {
            *all = all.joined(*mark);
        }
        is_same
    });
}

/// How a face is shown. Whoever makes a face says where it has this from: a tool that asks its
/// neighbours for one half of it and forgets the other does not compile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct FaceLook {
    /// As part of a curved surface.
    pub smooth: bool,
    /// Which of the materials of the object it has, counted from 0. What that one looks like is
    /// up to the object, so linked copies can have the same shape in other colours.
    pub slot: u16,
}

impl FaceLook {
    /// Of new shapes: a flat face, and one of a curved surface.
    pub(crate) const FLAT: Self = Self::plain(false);
    pub(crate) const CURVED: Self = Self::plain(true);

    const fn plain(smooth: bool) -> Self {
        Self { smooth, slot: 0 }
    }

    /// For a face that comes to lie between these: smooth if one of them is.
    pub(crate) fn between(faces: impl IntoIterator<Item = Self>) -> Self {
        Self::like_most(faces, |all, smooth| all || smooth, false)
    }

    /// For a face that takes the place of all these: smooth if every one of them is.
    pub(crate) fn instead_of(faces: impl IntoIterator<Item = Self>) -> Self {
        let mut faces = faces.into_iter().peekable();
        let has_any = faces.peek().is_some();
        Self::like_most(faces, |all, smooth| all && smooth, has_any)
    }

    /// In the material that most of them have. If there are several such ones it is that with the
    /// lowest number: the two halves of a mirrored object come by here in different orders, and
    /// must look the same.
    fn like_most(
        faces: impl IntoIterator<Item = Self>,
        both: impl Fn(bool, bool) -> bool,
        mut smooth: bool,
    ) -> Self {
        let mut votes: Vec<(u16, usize)> = vec![];
        for face in faces {
            smooth = both(smooth, face.smooth);
            match votes.iter_mut().find(|(slot, _)| *slot == face.slot) {
                Some((_, count)) => *count += 1,
                None => votes.push((face.slot, 1)),
            }
        }
        let most = votes
            .iter()
            .max_by_key(|&&(slot, count)| (count, Reverse(slot)));
        Self {
            smooth,
            slot: most.map_or(0, |(slot, _)| *slot),
        }
    }
}

/// Why arrays do not form a mesh.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum MeshError {
    #[error("the mesh has more points or corners than a 32-bit index can address")]
    TooLarge,
    #[error("point {point} has a coordinate that is not a finite number")]
    PointNotFinite { point: usize },
    #[error("face starts must begin with 0 and end with the corner count")]
    FaceStartsMismatch,
    #[error("face {face} has fewer than three corners")]
    FaceTooSmall { face: usize },
    #[error("face {face} uses point {point}, which does not exist")]
    PointOutOfRange { face: usize, point: u32 },
    #[error("face {face} uses point {point} more than once")]
    RepeatedPoint { face: usize, point: u32 },
    #[error("loose edge {edge} does not join two existing points or comes twice")]
    WrongEdge { edge: usize },
    #[error("there must be one smooth mark and one material for each face")]
    SmoothMismatch,
    #[error("the look number {number} belongs to no edge of a face or comes twice")]
    WrongLook { number: usize },
    #[error("there must be one place in the picture for each corner, all of them finite numbers")]
    WrongUvs,
    #[error("there must be paint for each point or for none")]
    WrongCoats,
}

impl MeshError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::TooLarge => "mesh.tooLarge",
            Self::PointNotFinite { .. } => "mesh.pointNotFinite",
            Self::FaceStartsMismatch => "mesh.faceStartsMismatch",
            Self::FaceTooSmall { .. } => "mesh.faceTooSmall",
            Self::PointOutOfRange { .. } => "mesh.pointOutOfRange",
            Self::RepeatedPoint { .. } => "mesh.repeatedPoint",
            Self::WrongEdge { .. } => "mesh.wrongEdge",
            Self::SmoothMismatch => "mesh.smoothMismatch",
            Self::WrongLook { .. } => "mesh.wrongLook",
            Self::WrongUvs => "mesh.wrongUvs",
            Self::WrongCoats => "mesh.wrongCoats",
        }
    }
}

/// Axis-aligned box in metres.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Bounds {
    pub fn around(point: [f32; 3]) -> Self {
        Self {
            min: point,
            max: point,
        }
    }

    #[must_use]
    pub fn including(self, point: [f32; 3]) -> Self {
        Self {
            min: std::array::from_fn(|axis| self.min[axis].min(point[axis])),
            max: std::array::from_fn(|axis| self.max[axis].max(point[axis])),
        }
    }

    #[must_use]
    pub fn joined(self, other: Self) -> Self {
        self.including(other.min).including(other.max)
    }

    /// `None` when there are no points.
    pub fn of(points: &[[f32; 3]]) -> Option<Self> {
        let (&first, rest) = points.split_first()?;
        let start = Self::around(first);
        Some(rest.iter().fold(start, |all, &point| all.including(point)))
    }

    pub fn size(&self) -> [f32; 3] {
        std::array::from_fn(|axis| self.max[axis] - self.min[axis])
    }
}

impl MeshData {
    pub fn new(
        points: Vec<[f32; 3]>,
        face_starts: Vec<u32>,
        corners: Vec<u32>,
    ) -> Result<Self, MeshError> {
        let mesh = Self {
            bounds: Bounds::of(&points),
            points: Arc::new(points),
            face_starts: Arc::new(face_starts),
            corners: Arc::new(corners),
            loose_edges: Arc::default(),
            smooth: Arc::default(),
            slots: Arc::default(),
            slot_count: 1,
            edge_marks: Arc::default(),
            uvs: Arc::default(),
            laid: None,
            coats: Arc::default(),
            text: None,
            links: KnownLinks::default(),
        };
        mesh.validate()?;
        Ok(mesh)
    }

    /// Adds edges that belong to no face, in any order. Those that a face has anyway are left
    /// out.
    pub fn with_loose_edges(mut self, edges: Vec<[u32; 2]>) -> Result<Self, MeshError> {
        let mut edges: Vec<_> = edges
            .into_iter()
            .map(|[a, b]| [a.min(b), a.max(b)])
            .collect();
        edges.sort_unstable();
        edges.dedup();
        if !edges.is_empty() {
            let mut of_faces = HashSet::new();
            for side in self.faces().flat_map(sides) {
                if edges.binary_search(&side).is_ok() {
                    of_faces.insert(side);
                }
            }
            edges.retain(|edge| !of_faces.contains(edge));
        }
        self.loose_edges = Arc::new(edges);
        self.links = KnownLinks::default();
        self.text = None;
        self.validate_extras()?;
        Ok(self)
    }

    /// The same faces and edges with their points elsewhere; there must be as many as before.
    pub fn with_points(&self, points: Vec<[f32; 3]>) -> Result<Self, MeshError> {
        let mut mesh = Self {
            bounds: Bounds::of(&points),
            points: Arc::new(points),
            text: None,
            ..self.clone()
        };
        if mesh.point_count() == self.point_count() {
            // Everything else has been checked.
            mesh.validate_points()?;
        } else {
            mesh.links = KnownLinks::default();
            mesh.validate()?;
        }
        Ok(mesh)
    }

    /// One mark for each face. For a mesh whose faces are new there is
    /// [`with_face_looks`](Self::with_face_looks).
    pub fn with_smooth(mut self, smooth: Vec<bool>) -> Result<Self, MeshError> {
        if smooth.len() != self.face_count() {
            return Err(MeshError::SmoothMismatch);
        }
        let has_any = smooth.contains(&true);
        self.smooth = Arc::new(if has_any { smooth } else { vec![] });
        self.text = None;
        Ok(self)
    }

    /// The slot of each face.
    pub fn with_slots(mut self, slots: Vec<u16>) -> Result<Self, MeshError> {
        if slots.len() != self.face_count() {
            return Err(MeshError::SmoothMismatch);
        }
        self.slot_count = slots.iter().max().map_or(1, |&slot| usize::from(slot) + 1);
        self.slots = Arc::new(if self.slot_count > 1 { slots } else { vec![] });
        self.text = None;
        Ok(self)
    }

    /// Everything that there is to say about each face.
    pub fn with_face_looks(self, looks: Vec<FaceLook>) -> Result<Self, MeshError> {
        let slots = looks.iter().map(|look| look.slot).collect();
        self.with_smooth(looks.into_iter().map(|look| look.smooth).collect())?
            .with_slots(slots)
    }

    /// Everything that is said about its edges, in any order. Those that no face has are left out;
    /// one that comes twice is sharp if it is said once, and a seam likewise.
    pub fn with_edge_marks(mut self, marks: Vec<MarkedEdge>) -> Result<Self, MeshError> {
        let sorted = |([a, b], mark): MarkedEdge| ([a.min(b), a.max(b)], mark);
        let mut marks: Vec<_> = marks.into_iter().map(sorted).collect();
        sort_marks(&mut marks);
        marks.retain(|(_, mark)| !mark.says_nothing());
        let is_wrong = |([a, b], _): &MarkedEdge| a == b || *b as usize >= self.points.len();
        if let Some(number) = marks.iter().position(is_wrong) {
            return Err(MeshError::WrongLook { number });
        }
        let mut exists = self.are_edges_of_faces(&marks).into_iter();
        marks.retain(|_| exists.next() == Some(true));
        self.edge_marks = Arc::new(marks);
        self.text = None;
        Ok(self)
    }

    /// Edges that look sharp or soft whatever the angle there is; all others go by their angle.
    /// Seams stay.
    pub fn with_edge_looks(self, looks: Vec<EdgeLook>) -> Result<Self, MeshError> {
        let looks = looks.into_iter().map(|(edge, look)| (edge, look.into()));
        let seams = self.seams().map(|edge| (edge, EdgeMark::SEAM));
        let marks = looks.chain(seams).collect();
        self.with_edge_marks(marks)
    }

    /// Edges at which the surface is cut open when it is laid out, and no others. Looks stay.
    pub fn with_seams(self, seams: Vec<[u32; 2]>) -> Result<Self, MeshError> {
        let seams = seams.into_iter().map(|edge| (edge, EdgeMark::SEAM));
        let looks = self.edge_looks().map(|(edge, look)| (edge, look.into()));
        let marks = looks.chain(seams).collect();
        self.with_edge_marks(marks)
    }

    /// Where the corners are in a picture: one place for each of them, or none at all. For places
    /// of which nobody knows how they have come about; what is made of a mesh that has some goes
    /// on with [`with_uvs_laid`](Self::with_uvs_laid).
    pub fn with_uvs(mut self, uvs: Vec<[f32; 2]>) -> Result<Self, MeshError> {
        self.laid = Laid::seen(&uvs);
        self.uvs = Arc::new(uvs);
        self.validate_uvs()?;
        Ok(self)
    }

    /// The same if that is known. Without any places there is nothing to know.
    pub(crate) fn with_uvs_laid(
        self,
        uvs: Vec<[f32; 2]>,
        laid: Option<Laid>,
    ) -> Result<Self, MeshError> {
        let mut mesh = self.with_uvs(uvs)?;
        mesh.laid = mesh.laid.map(|seen| laid.unwrap_or(seen));
        Ok(mesh)
    }

    /// Somebody has put the pieces where they are.
    pub(crate) fn laid_by_hand(mut self) -> Self {
        self.laid = self.laid.map(|laid| Laid {
            by_hand: true,
            ..laid
        });
        self
    }

    /// What has been painted on each point, or nothing at all.
    pub fn with_coats(mut self, coats: Vec<Coat>) -> Result<Self, MeshError> {
        if !coats.is_empty() && coats.len() != self.points.len() {
            return Err(MeshError::WrongCoats);
        }
        let coats: Vec<_> = coats.into_iter().map(cleaned).collect();
        let is_bare = coats.iter().all(|&coat| coat == BARE);
        self.coats = Arc::new(if is_bare { vec![] } else { coats });
        self.text = None;
        Ok(self)
    }

    /// Remembers what it was written from. The last thing to say about a mesh: whatever comes
    /// later forgets it.
    pub(crate) fn with_text(mut self, text: Option<Arc<Text>>) -> Self {
        self.text = text;
        self
    }

    /// The same from two lists.
    pub(crate) fn with_looks(
        self,
        sharp: Vec<[u32; 2]>,
        soft: Vec<[u32; 2]>,
    ) -> Result<Self, MeshError> {
        let sharp = sharp.into_iter().map(|edge| (edge, Look::Sharp));
        let soft = soft.into_iter().map(|edge| (edge, Look::Soft));
        self.with_edge_looks(sharp.chain(soft).collect())
    }

    /// For sorted ones whose points exist: whether a face has that edge.
    fn are_edges_of_faces(&self, marks: &[MarkedEdge]) -> Vec<bool> {
        let mut found = vec![false; marks.len()];
        if marks.is_empty() {
            return found;
        }
        // Most edges have no mark, and few points are enough to tell.
        let mut is_end = vec![false; self.points.len()];
        for &point in marks.iter().flat_map(|(edge, _)| edge) {
            is_end[point as usize] = true;
        }
        for side in self.faces().flat_map(sides) {
            if side.iter().all(|&point| is_end[point as usize])
                && let Ok(number) = marks.binary_search_by_key(&side, |(edge, _)| *edge)
            {
                found[number] = true;
            }
        }
        found
    }

    /// Checks that the arrays fit together. Holes, edges shared by more than two faces and
    /// unused points are allowed: imported files contain them.
    pub fn validate(&self) -> Result<(), MeshError> {
        if u32::try_from(self.points.len()).is_err() || u32::try_from(self.corners.len()).is_err() {
            return Err(MeshError::TooLarge);
        }
        self.validate_points()?;
        let ends_match = self.face_starts.first() == Some(&0)
            && self.face_starts.last().map(|&end| end as usize) == Some(self.corners.len());
        if !ends_match {
            return Err(MeshError::FaceStartsMismatch);
        }

        // Remembers the last face that used each point, which finds repeats in one pass.
        let mut last_face = vec![usize::MAX; self.points.len()];
        for (face, range) in self.face_starts.windows(2).enumerate() {
            let &[start, end] = range else { continue };
            if end < start.saturating_add(3) {
                return Err(MeshError::FaceTooSmall { face });
            }
            let corners = self
                .corners
                .get(start as usize..end as usize)
                .ok_or(MeshError::FaceStartsMismatch)?;
            for &point in corners {
                let last = last_face
                    .get_mut(point as usize)
                    .ok_or(MeshError::PointOutOfRange { face, point })?;
                if *last == face {
                    return Err(MeshError::RepeatedPoint { face, point });
                }
                *last = face;
            }
        }
        self.validate_extras()
    }

    fn validate_points(&self) -> Result<(), MeshError> {
        let is_wrong = |point: &[f32; 3]| point.iter().any(|value| !value.is_finite());
        match self.points.iter().position(is_wrong) {
            Some(point) => Err(MeshError::PointNotFinite { point }),
            None => Ok(()),
        }
    }

    fn validate_uvs(&self) -> Result<(), MeshError> {
        let is_whole = self.uvs.is_empty() || self.uvs.len() == self.corners.len();
        let is_wrong = |uv: &[f32; 2]| uv.iter().any(|value| !value.is_finite());
        if !is_whole || self.uvs.iter().any(is_wrong) {
            return Err(MeshError::WrongUvs);
        }
        Ok(())
    }

    fn validate_coats(&self) -> Result<(), MeshError> {
        let is_whole = self.coats.len() == self.points.len();
        let is_clean = || self.coats.iter().all(|&coat| cleaned(coat) == coat);
        let has_any = || self.coats.iter().any(|&coat| coat != BARE);
        match self.coats.is_empty() || (is_whole && is_clean() && has_any()) {
            true => Ok(()),
            false => Err(MeshError::WrongCoats),
        }
    }

    fn validate_extras(&self) -> Result<(), MeshError> {
        self.validate_uvs()?;
        self.validate_coats()?;
        let mut last = None;
        for (edge, &[a, b]) in self.loose_edges.iter().enumerate() {
            if a >= b || b as usize >= self.points.len() || last >= Some([a, b]) {
                return Err(MeshError::WrongEdge { edge });
            }
            last = Some([a, b]);
        }
        let is_canonical = self.smooth.is_empty()
            || (self.smooth.len() == self.face_count() && self.smooth.contains(&true));
        let most = self
            .slots
            .iter()
            .max()
            .map_or(1, |&slot| usize::from(slot) + 1);
        let has_slots = self.slots.len() == self.face_count() && most > 1;
        if !is_canonical || !(self.slots.is_empty() || has_slots) || most != self.slot_count {
            return Err(MeshError::SmoothMismatch);
        }
        let mut last = None;
        for (number, &([a, b], mark)) in self.edge_marks.iter().enumerate() {
            let is_edge = a < b && (b as usize) < self.points.len();
            if !is_edge || last >= Some([a, b]) || mark.says_nothing() {
                return Err(MeshError::WrongLook { number });
            }
            last = Some([a, b]);
        }
        let exists = self.are_edges_of_faces(&self.edge_marks);
        match exists.iter().position(|exists| !exists) {
            None => Ok(()),
            Some(number) => Err(MeshError::WrongLook { number }),
        }
    }

    pub fn points(&self) -> &[[f32; 3]] {
        &self.points
    }

    /// Where each face starts in [`corners`] and, as one more entry, where the last one ends.
    ///
    /// [`corners`]: MeshData::corners
    pub(crate) fn face_starts(&self) -> &[u32] {
        &self.face_starts
    }

    /// The point index of every corner, face after face.
    pub fn corners(&self) -> &[u32] {
        &self.corners
    }

    /// The point indices of every face, in face order.
    pub fn faces(&self) -> impl Iterator<Item = &[u32]> {
        self.face_starts.windows(2).map(|range| match *range {
            [start, end] => self
                .corners
                .get(start as usize..end as usize)
                .unwrap_or_default(),
            _ => &[],
        })
    }

    /// The points around one face.
    pub fn face(&self, face: usize) -> Option<&[u32]> {
        let start = *self.face_starts.get(face)?;
        let end = *self.face_starts.get(face + 1)?;
        self.corners.get(start as usize..end as usize)
    }

    /// Edges that belong to no face: the lower point first, in rising order.
    pub fn loose_edges(&self) -> &[[u32; 2]] {
        &self.loose_edges
    }

    /// Whether a face is shown as part of a curved surface.
    pub fn is_smooth(&self, face: usize) -> bool {
        self.smooth.get(face).copied().unwrap_or(false)
    }

    pub fn has_smooth_faces(&self) -> bool {
        !self.smooth.is_empty()
    }

    /// Which of the materials of its object a face has.
    pub fn slot(&self, face: usize) -> u16 {
        self.slots.get(face).copied().unwrap_or(0)
    }

    /// One more than the highest slot of a face, and at least one.
    pub fn slot_count(&self) -> usize {
        self.slot_count
    }

    pub fn face_look(&self, face: usize) -> FaceLook {
        FaceLook {
            smooth: self.is_smooth(face),
            slot: self.slot(face),
        }
    }

    pub(crate) fn face_looks(&self) -> impl Iterator<Item = FaceLook> {
        (0..self.face_count()).map(|face| self.face_look(face))
    }

    /// Everything that is said about edges: the lower point first, in rising order. Whoever makes
    /// a mesh out of this one carries it along.
    pub fn edge_marks(&self) -> &[MarkedEdge] {
        &self.edge_marks
    }

    pub(crate) fn edge_mark(&self, a: u32, b: u32) -> EdgeMark {
        mark_in(&self.edge_marks, a, b).unwrap_or_default()
    }

    /// Edges that look sharp or soft whatever the angle there is, in the same order.
    pub fn edge_looks(&self) -> impl Iterator<Item = EdgeLook> {
        let marks = self.edge_marks.iter();
        marks.filter_map(|&(edge, mark)| Some((edge, mark.look?)))
    }

    /// Those with one of the two looks.
    pub(crate) fn edges_that_look(&self, look: Look) -> impl Iterator<Item = [u32; 2]> {
        let looks = self.edge_looks();
        looks.filter_map(move |(edge, own)| (own == look).then_some(edge))
    }

    /// `None` if the angle decides.
    pub fn edge_look(&self, a: u32, b: u32) -> Option<Look> {
        self.edge_mark(a, b).look
    }

    /// Edges at which the surface is cut open when it is laid out, in the same order.
    pub fn seams(&self) -> impl Iterator<Item = [u32; 2]> {
        let marks = self.edge_marks.iter();
        marks.filter_map(|&(edge, mark)| mark.is_seam.then_some(edge))
    }

    /// The places of all corners in a picture; empty if nobody has laid the mesh out.
    pub fn uvs(&self) -> &[[f32; 2]] {
        &self.uvs
    }

    /// How they have come about.
    pub fn laid(&self) -> Option<Laid> {
        self.laid
    }

    /// The same if nobody could see it: this has to be written down with the places.
    pub(crate) fn laid_unseen(&self) -> Option<Laid> {
        self.laid.filter(|_| self.laid != Laid::seen(&self.uvs))
    }

    /// Those of one face; none if the mesh has none.
    pub(crate) fn uvs_of(&self, face: usize) -> &[[f32; 2]] {
        let range = self
            .face_starts
            .get(face)
            .zip(self.face_starts.get(face + 1));
        let uvs = range.and_then(|(&start, &end)| self.uvs.get(start as usize..end as usize));
        uvs.unwrap_or_default()
    }

    /// What has been painted on every point; empty if nothing has.
    pub fn coats(&self) -> &[Coat] {
        &self.coats
    }

    pub(crate) fn coat(&self, point: usize) -> Coat {
        self.coats.get(point).copied().unwrap_or(BARE)
    }

    /// What can be seen in the middle of a triangle of these points if that colour is below the
    /// paint.
    pub fn color_between(&self, points: [u32; 3], below: Color) -> Color {
        let coats = points.map(|point| (self.coat(point as usize), 1.0));
        match self.coats.is_empty() {
            true => below,
            false => Color(over(below.0, mixed(coats))),
        }
    }

    pub fn point_count(&self) -> usize {
        self.points.len()
    }

    pub fn face_count(&self) -> usize {
        self.face_starts.len().saturating_sub(1)
    }

    pub fn corner_count(&self) -> usize {
        self.corners.len()
    }

    /// A face with n corners is drawn as n - 2 triangles.
    pub fn triangle_count(&self) -> usize {
        self.corner_count().saturating_sub(2 * self.face_count())
    }

    /// The words that it was written from, if nothing else has changed it since.
    pub fn text(&self) -> Option<&Arc<Text>> {
        self.text.as_ref()
    }

    /// `None` when the mesh has no points.
    pub fn bounds(&self) -> Option<Bounds> {
        self.bounds
    }

    /// The same faces and edges, compared one by one if need be.
    pub(crate) fn has_same_parts(&self, other: &Self) -> bool {
        self.point_count() == other.point_count()
            && same(&self.face_starts, &other.face_starts)
            && same(&self.corners, &other.corners)
            && same(&self.loose_edges, &other.loose_edges)
    }

    /// The very same points and faces in memory, whatever they look like.
    pub(crate) fn shares_shape(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.points, &other.points)
            && Arc::ptr_eq(&self.face_starts, &other.face_starts)
            && Arc::ptr_eq(&self.corners, &other.corners)
    }

    /// Its faces and edges are smooth or sharp like those of the other one, in the same slots, show
    /// the same parts of a picture and have the same paint.
    pub(crate) fn looks_like(&self, other: &Self) -> bool {
        self.looks_like_below_paint(other) && same(&self.coats, &other.coats)
    }

    pub(crate) fn looks_like_below_paint(&self, other: &Self) -> bool {
        same(&self.smooth, &other.smooth)
            && same(&self.slots, &other.slots)
            && same(&self.edge_marks, &other.edge_marks)
            && same(&self.uvs, &other.uvs)
    }

    /// The table of [`Topology`](crate::edit::Topology), if somebody has it.
    pub(crate) fn links(&self) -> Option<Arc<Links>> {
        self.links.lock().upgrade()
    }

    pub(crate) fn remember_links(&self, links: &Arc<Links>) {
        *self.links.lock() = Arc::downgrade(links);
    }

    /// Bytes that this mesh needs and `other` does not already hold.
    pub(crate) fn bytes_beyond(&self, other: Option<&Self>) -> usize {
        fn size<T>(own: &Arc<Vec<T>>, other: Option<&Arc<Vec<T>>>) -> usize {
            let shared = other.is_some_and(|other| Arc::ptr_eq(own, other));
            if shared {
                0
            } else {
                std::mem::size_of_val(&own[..])
            }
        }
        size(&self.points, other.map(|mesh| &mesh.points))
            + size(&self.face_starts, other.map(|mesh| &mesh.face_starts))
            + size(&self.corners, other.map(|mesh| &mesh.corners))
            + size(&self.loose_edges, other.map(|mesh| &mesh.loose_edges))
            + size(&self.smooth, other.map(|mesh| &mesh.smooth))
            + size(&self.slots, other.map(|mesh| &mesh.slots))
            + size(&self.edge_marks, other.map(|mesh| &mesh.edge_marks))
            + size(&self.uvs, other.map(|mesh| &mesh.uvs))
            + size(&self.coats, other.map(|mesh| &mesh.coats))
    }
}

/// In a sorted list.
pub(crate) fn mark_in(marks: &[MarkedEdge], a: u32, b: u32) -> Option<EdgeMark> {
    let edge = [a.min(b), a.max(b)];
    let found = marks.binary_search_by_key(&edge, |(edge, _)| *edge);
    found.ok().map(|number| marks[number].1)
}

/// The edges around a face, each with its lower point first.
pub(crate) fn sides(corners: &[u32]) -> impl Iterator<Item = [u32; 2]> {
    let next = corners.iter().cycle().skip(1);
    let pairs = corners.iter().zip(next);
    pairs.map(|(&a, &b)| [a.min(b), a.max(b)])
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: [[f32; 3]; 4] = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ];

    fn square(face_starts: &[u32], corners: &[u32]) -> Result<MeshData, MeshError> {
        MeshData::new(SQUARE.to_vec(), face_starts.to_vec(), corners.to_vec())
    }

    #[test]
    fn accepts_triangles_quads_and_an_empty_mesh() {
        let mesh = square(&[0, 4, 7], &[0, 1, 2, 3, 0, 2, 1]).unwrap();
        assert_eq!((mesh.face_count(), mesh.triangle_count()), (2, 3));
        let faces: Vec<_> = mesh.faces().collect();
        assert_eq!(faces, [&[0, 1, 2, 3][..], &[0, 2, 1][..]]);

        let empty = MeshData::new(vec![], vec![0], vec![]).unwrap();
        assert_eq!((empty.face_count(), empty.triangle_count()), (0, 0));
        assert_eq!(empty.bounds(), None);
    }

    #[test]
    fn rejects_face_starts_that_do_not_cover_the_corners() {
        for starts in [&[][..], &[0], &[1, 4], &[0, 3], &[0, 5]] {
            assert_eq!(
                square(starts, &[0, 1, 2, 3]),
                Err(MeshError::FaceStartsMismatch),
                "{starts:?}"
            );
        }
        // The first start is beyond the corners although the last one fits.
        assert_eq!(
            square(&[0, 9, 4], &[0, 1, 2, 3]),
            Err(MeshError::FaceStartsMismatch)
        );
    }

    #[test]
    fn rejects_faces_with_fewer_than_three_corners() {
        assert_eq!(
            square(&[0, 2], &[0, 1]),
            Err(MeshError::FaceTooSmall { face: 0 })
        );
        assert_eq!(
            square(&[0, 3, 3], &[0, 1, 2]),
            Err(MeshError::FaceTooSmall { face: 1 })
        );
    }

    #[test]
    fn rejects_missing_and_repeated_points() {
        assert_eq!(
            square(&[0, 3], &[0, 1, 4]),
            Err(MeshError::PointOutOfRange { face: 0, point: 4 })
        );
        assert_eq!(
            square(&[0, 3, 7], &[0, 1, 2, 0, 1, 2, 1]),
            Err(MeshError::RepeatedPoint { face: 1, point: 1 })
        );
    }

    #[test]
    fn rejects_coordinates_that_are_not_numbers() {
        for bad in [f32::NAN, f32::INFINITY] {
            let mut points = SQUARE.to_vec();
            points[2][1] = bad;
            assert_eq!(
                MeshData::new(points, vec![0, 3], vec![0, 1, 2]),
                Err(MeshError::PointNotFinite { point: 2 })
            );
        }
    }

    #[test]
    fn loose_edges_are_sorted_and_never_those_of_a_face() {
        let mesh = square(&[0, 3], &[0, 1, 2]).unwrap();
        let mesh = mesh.with_loose_edges(vec![[3, 2], [1, 0], [0, 3], [2, 3]]);
        assert_eq!(mesh.unwrap().loose_edges(), [[0, 3], [2, 3]]);
        for wrong in [[0, 4], [1, 1]] {
            let mesh = square(&[0, 3], &[0, 1, 2]).unwrap();
            let error = Err(MeshError::WrongEdge { edge: 0 });
            assert_eq!(mesh.with_loose_edges(vec![wrong]), error);
        }
    }

    #[test]
    fn flat_faces_need_no_marks() {
        let mesh = || square(&[0, 3, 6], &[0, 1, 2, 0, 2, 3]).unwrap();
        assert_eq!(mesh().with_smooth(vec![false; 2]).unwrap(), mesh());
        let smooth = mesh().with_smooth(vec![false, true]).unwrap();
        assert_eq!((smooth.is_smooth(0), smooth.is_smooth(1)), (false, true));
        assert_eq!(
            mesh().with_smooth(vec![true]),
            Err(MeshError::SmoothMismatch)
        );
    }

    #[test]
    fn looks_are_sorted_and_only_on_edges_of_faces() {
        use Look::{Sharp, Soft};
        let mesh = || square(&[0, 3, 6], &[0, 1, 2, 0, 2, 3]).unwrap();
        let looks = vec![
            ([3, 2], Soft),
            ([2, 0], Soft),
            ([1, 3], Sharp),
            ([0, 2], Sharp),
        ];
        let marked = mesh().with_edge_looks(looks).unwrap();
        // 1 to 3 is no edge, and one that is both is sharp.
        let looks: Vec<_> = marked.edge_looks().collect();
        assert_eq!(looks, [([0, 2], Sharp), ([2, 3], Soft)]);
        assert_eq!(marked.edge_look(2, 0), Some(Sharp));
        assert_eq!(marked.edge_look(0, 1), None);
        assert_eq!(marked.validate(), Ok(()));
        assert_eq!(marked.with_edge_looks(vec![]).unwrap(), mesh());
        let wire = square(&[0, 3], &[0, 1, 2]).unwrap();
        let wire = wire.with_loose_edges(vec![[2, 3]]).unwrap();
        let none = wire.clone().with_edge_looks(vec![([2, 3], Sharp)]);
        assert_eq!(none.unwrap(), wire);
        for wrong in [[0, 4], [1, 1]] {
            let error = Err(MeshError::WrongLook { number: 0 });
            assert_eq!(mesh().with_edge_looks(vec![(wrong, Sharp)]), error);
        }
        // What only a mistake in the program could make.
        for looks in [
            vec![([1, 3], Sharp)],
            vec![([2, 0], Sharp)],
            vec![([0, 2], Sharp), ([0, 2], Soft)],
            vec![([2, 9], Sharp)],
        ] {
            let marks = looks.into_iter().map(|(edge, look)| (edge, look.into()));
            let mesh = MeshData {
                edge_marks: Arc::new(marks.collect()),
                ..mesh()
            };
            assert!(matches!(mesh.validate(), Err(MeshError::WrongLook { .. })));
        }
    }

    #[test]
    fn seams_and_looks_do_not_disturb_each_other() {
        use Look::{Sharp, Soft};
        let mesh = || square(&[0, 3, 6], &[0, 1, 2, 0, 2, 3]).unwrap();
        // 1 to 3 is no edge.
        let cut = mesh().with_seams(vec![[2, 0], [3, 1], [0, 1]]).unwrap();
        assert_eq!(cut.seams().collect::<Vec<_>>(), [[0, 1], [0, 2]]);
        assert_eq!(cut.edge_looks().count(), 0);
        assert_eq!(cut.validate(), Ok(()));
        let looks = vec![([0, 2], Sharp), ([2, 3], Soft)];
        let both = cut.clone().with_edge_looks(looks.clone()).unwrap();
        assert_eq!(both.seams().count(), 2);
        let look = Some(Sharp);
        assert_eq!(
            both.edge_mark(2, 0),
            EdgeMark {
                look,
                is_seam: true
            }
        );
        assert_eq!(both.clone().with_edge_looks(vec![]).unwrap(), cut);
        let marked = mesh().with_edge_looks(looks).unwrap();
        assert_eq!(both.with_seams(vec![]).unwrap(), marked);
        // One that says nothing is none.
        let nothing = vec![([0, 2], EdgeMark::default())];
        assert_eq!(mesh().with_edge_marks(nothing).unwrap(), mesh());
    }

    #[test]
    fn marks_of_edges_that_become_one() {
        const SEAM: EdgeMark = EdgeMark::SEAM;
        let [sharp, soft] = [Look::Sharp, Look::Soft].map(EdgeMark::from);
        let sharp_seam = EdgeMark {
            is_seam: true,
            ..sharp
        };
        assert_eq!(soft.joined(SEAM).joined(sharp), sharp_seam);
        assert_eq!((soft.or(sharp), SEAM.or(sharp)), (soft, sharp_seam));
        assert_eq!(sharp_seam.in_common(sharp), sharp);
        assert_eq!(sharp_seam.in_common(SEAM), SEAM);
        assert!(sharp.in_common(soft).says_nothing());
    }

    #[test]
    fn paint_is_there_for_each_point_or_for_none() {
        let mesh = || square(&[0, 4], &[0, 1, 2, 3]).unwrap();
        let red = [255, 0, 0, 9];
        let painted = mesh().with_coats(vec![red, BARE, [1, 2, 3, 0], BARE]);
        let painted = painted.unwrap();
        assert_eq!(painted.coats(), [red, BARE, BARE, BARE]);
        assert_eq!((painted.coat(0), painted.coat(9)), (red, BARE));
        assert_eq!(painted.validate(), Ok(()));
        assert_ne!(painted, mesh());
        // What covers nothing is no paint.
        assert_eq!(painted.with_coats(vec![[1, 2, 3, 0]; 4]).unwrap(), mesh());
        let error = Err(MeshError::WrongCoats);
        assert_eq!(mesh().with_coats(vec![red; 3]), error);
        for wrong in [
            vec![red; 3],
            vec![BARE; 4],
            vec![red, red, red, [1, 0, 0, 0]],
        ] {
            let coats = Arc::new(wrong);
            assert_eq!(
                MeshData { coats, ..mesh() }.validate(),
                Err(MeshError::WrongCoats)
            );
        }
    }

    #[test]
    fn a_clone_shares_its_arrays() {
        let mesh = square(&[0, 4], &[0, 1, 2, 3]).unwrap();
        assert!(Arc::ptr_eq(&mesh.points, &mesh.clone().points));
    }
}
