use std::collections::HashMap;

use glam::DVec3;

use super::draft::Draft;
use super::topology::{Sets, Topology};
use super::{ElementKind, Outcome, Work};
use crate::error::CoreError;
use crate::mesh::{EdgeMark, FaceLook, MeshData};

/// One face of the result, before points are taken out.
struct Outline {
    corners: Vec<u32>,
    look: FaceLook,
    /// Without the points that are taken out.
    length: usize,
}

/// Removes what is selected without leaving a hole: the faces around it become one. Skips places
/// where one face cannot do that, such as faces around a hole.
pub(crate) fn dissolve(work: &Work) -> Result<Outcome, CoreError> {
    let (topology, marks) = (work.topology, &work.marks);
    if !marks.points.contains(&true) {
        return Err(CoreError::NoElements);
    }
    let mut groups = Sets::new(topology.mesh.face_count());
    for edge in 0..topology.edge_count() as u32 {
        if let Some([a, b]) = topology.joined_sides(edge) {
            let (a, b) = (topology.face(a), topology.face(b));
            let is_hit = match work.kind {
                ElementKind::Faces => marks.has_face(a) && marks.has_face(b),
                ElementKind::Edges => marks.has_edge(edge),
                ElementKind::Points => topology.ends(edge).iter().any(|&p| marks.has_point(p)),
            };
            if is_hit {
                groups.join(a, b);
            }
        }
    }
    let points = match work.kind {
        ElementKind::Faces => vec![],
        _ => marks.point_list(),
    };
    let Joined { mesh, faces, .. } = join_faces(work, &mut groups, &points, None)?;
    Ok(match work.kind {
        ElementKind::Faces => {
            let is_meant = |&(_, old): &(u32, u32)| marks.has_face(old);
            let faces = faces.into_iter().filter(is_meant);
            Outcome::with_faces(mesh, faces.map(|(new, _)| new).collect(), work.kind)
        }
        _ => Outcome::with_nothing(mesh, work.kind),
    })
}

pub(super) struct Joined {
    pub mesh: MeshData,
    /// Every face of the result, and the first one of those that it is made of.
    pub faces: Vec<(u32, u32)>,
    /// Whether a point is left only between two edges, because a face would have had too few
    /// corners without it.
    pub is_stuck: bool,
}

/// Makes one face out of every group for which that is possible. Then takes out those of
/// `points` that are only the end of two edges: if `most_bend` is given, where the line bends by
/// no more than that (as a cosine), otherwise where an edge has disappeared.
pub(super) fn join_faces(
    work: &Work,
    groups: &mut Sets,
    points: &[u32],
    most_bend: Option<f64>,
) -> Result<Joined, CoreError> {
    let topology = work.topology;
    let group_of: Vec<_> = (0..topology.mesh.face_count() as u32)
        .map(|face| groups.find(face))
        .collect();
    let mut members: Vec<Vec<u32>> = vec![vec![]; group_of.len()];
    for (face, &group) in (0..).zip(&group_of) {
        members[group as usize].push(face);
    }

    let mut outlines = vec![];
    let mut outline_of = vec![0; group_of.len()];
    let mut faces = vec![];
    for (face, &group) in (0_u32..).zip(&group_of) {
        let all = &members[group as usize];
        if let (Some(corners), true) = (outline(work, all, &group_of), all.len() > 1) {
            // The one face takes the place of the first of them.
            if face == group {
                faces.push((outlines.len() as u32, face));
                outline_of[face as usize] = outlines.len();
                let looks = all.iter().map(|&it| topology.mesh.face_look(it as usize));
                let look = FaceLook {
                    smooth: topology.mesh.is_smooth(face as usize),
                    ..FaceLook::between(looks)
                };
                outlines.push(Outline::new(corners, look));
            } else {
                outline_of[face as usize] = outline_of[group as usize];
            }
            continue;
        }
        faces.push((outlines.len() as u32, face));
        outline_of[face as usize] = outlines.len();
        let corners = topology.points(face).to_vec();
        outlines.push(Outline::new(
            corners,
            topology.mesh.face_look(face as usize),
        ));
    }

    let is_gone = |edge: u32| {
        let sides = topology.joined_sides(edge);
        let faces = sides.map(|sides| sides.map(|side| topology.face(side)));
        faces.is_some_and(|[a, b]| outline_of[a as usize] == outline_of[b as usize])
    };
    let mut wires = Wires::new(topology.mesh.loose_edges());
    let mut is_out = vec![false; topology.mesh.point_count()];
    let mut is_stuck = false;
    let is_meant = |point: u32, is_out: &[bool]| {
        let edges = topology.edges_at(point);
        let mut left = edges.iter().copied().filter(|&edge| !is_gone(edge));
        match ((left.next(), left.next(), left.next()), most_bend) {
            ((_, _, Some(_)), _) => false,
            ((Some(a), Some(b), _), Some(most)) => {
                bends_less(work, point, [a, b], &is_gone, is_out, most)
            }
            (_, Some(_)) => false,
            _ => work.kind == ElementKind::Points || edges.iter().any(|&edge| is_gone(edge)),
        }
    };
    for together in work.in_pairs(points) {
        if !together.iter().all(|&point| is_meant(point, &is_out)) {
            continue;
        }
        let mut shorter = vec![];
        for &point in &together {
            let corners = topology.corners_at(point).iter();
            let mut here: Vec<_> = corners
                .map(|&corner| outline_of[topology.face(corner) as usize])
                .collect();
            here.sort_unstable();
            here.dedup();
            here.retain(|&outline| outlines[outline].corners.contains(&point));
            shorter.extend(here);
        }
        if shorter.is_empty() {
            for point in together {
                is_out[point as usize] = wires.straighten(point);
            }
            continue;
        }
        for &outline in &shorter {
            outlines[outline].length -= 1;
        }
        if shorter.iter().all(|&outline| outlines[outline].length >= 3) {
            together
                .iter()
                .for_each(|&point| is_out[point as usize] = true);
        } else {
            is_stuck = true;
            for outline in shorter {
                outlines[outline].length += 1;
            }
        }
    }

    if outlines.len() == group_of.len() && !is_out.contains(&true) {
        return Err(CoreError::CannotDissolve);
    }
    let mut draft = Draft::new(topology);
    for outline in &outlines {
        let stays = |point: &u32| !is_out[*point as usize];
        let corners: Vec<_> = outline.corners.iter().copied().filter(stays).collect();
        draft.push(&corners, outline.look);
        if !topology.mesh.edge_marks().is_empty() && corners.len() < outline.corners.len() {
            straighten_marks(&mut draft, topology, &outline.corners, &stays);
        }
    }
    for [a, b] in wires.edges() {
        draft.add_edge(a, b);
    }
    let mesh = draft.finish()?.mesh;
    Ok(Joined {
        mesh,
        faces,
        is_stuck,
    })
}

/// Where points are taken out of a line, the edge that is left is marked as all of its parts were.
fn straighten_marks(
    draft: &mut Draft,
    topology: &Topology,
    outline: &[u32],
    stays: &dyn Fn(&u32) -> bool,
) {
    let Some(first) = outline.iter().position(stays) else {
        return;
    };
    let around = outline.iter().copied().cycle().skip(first);
    let around: Vec<_> = around.take(outline.len() + 1).collect();
    let (mut start, mut parts) = (around[0], vec![]);
    for pair in around.windows(2) {
        parts.push(topology.mesh.edge_mark(pair[0], pair[1]));
        if !stays(&pair[1]) {
            continue;
        }
        let is_shorter = parts.len() > 1;
        let mark = parts.into_iter().reduce(EdgeMark::in_common);
        if let Some(mark) = mark.filter(|mark| is_shorter && !mark.says_nothing()) {
            draft.set_mark(start, pair[1], mark);
        }
        (start, parts) = (pair[1], vec![]);
    }
}

/// Whether the line through this point stays where it was, more or less, if the point is taken
/// out as well. Those that have been taken out beside it count too: many small bends make a
/// large one.
fn bends_less(
    work: &Work,
    point: u32,
    edges: [u32; 2],
    is_gone: &dyn Fn(u32) -> bool,
    is_out: &[bool],
    most: f64,
) -> bool {
    let topology = work.topology;
    let beyond = |edge: u32, from: u32| {
        let [a, b] = topology.ends(edge);
        if a == from { b } else { a }
    };
    let mut between = vec![point];
    let ends = edges.map(|edge| {
        let (mut edge, mut end) = (edge, beyond(edge, point));
        while is_out[end as usize] && end != point {
            between.push(end);
            let mut on = topology.edges_at(end).iter().copied();
            let Some(next) = on.find(|&other| other != edge && !is_gone(other)) else {
                break;
            };
            (edge, end) = (next, beyond(next, end));
        }
        work.place(end)
    });
    between.iter().all(|&point| {
        let here = work.place(point);
        let ways = [here - ends[0], ends[1] - here].map(DVec3::normalize_or_zero);
        ways[0].dot(ways[1]) >= most
    })
}

impl Outline {
    fn new(corners: Vec<u32>, look: FaceLook) -> Self {
        Self {
            length: corners.len(),
            corners,
            look,
        }
    }
}

/// Once around all of these faces; `None` if that is not a single line without crossings.
fn outline(work: &Work, faces: &[u32], group_of: &[u32]) -> Option<Vec<u32>> {
    let topology = work.topology;
    let corners = faces.iter().flat_map(|&face| topology.corners(face));
    let is_outside = |&corner: &u32| {
        let sides = topology.joined_sides(topology.edge(corner));
        let groups = sides.map(|sides| sides.map(|side| group_of[topology.face(side) as usize]));
        groups.is_none_or(|[a, b]| a != b)
    };
    let mut next = HashMap::new();
    let mut start = None;
    for corner in corners.filter(is_outside) {
        let (a, b) = (
            topology.point(corner),
            topology.point(topology.next(corner)),
        );
        start.get_or_insert(a);
        if next.insert(a, b).is_some() {
            return None;
        }
    }
    let start = start?;
    let mut outline = vec![start];
    let mut point = *next.get(&start)?;
    while point != start {
        outline.push(point);
        point = *next.get(&point)?;
        if outline.len() > next.len() {
            return None;
        }
    }
    (outline.len() == next.len() && outline.len() > 2).then_some(outline)
}

/// Loose edges from which points can be taken out.
struct Wires(HashMap<u32, Vec<u32>>);

impl Wires {
    fn new(edges: &[[u32; 2]]) -> Self {
        let mut wires = Self(HashMap::new());
        for &[a, b] in edges {
            wires.0.entry(a).or_default().push(b);
            wires.0.entry(b).or_default().push(a);
        }
        wires
    }

    /// Joins the two edges at a point into one, if there are exactly two.
    fn straighten(&mut self, point: u32) -> bool {
        let Some(&[a, b]) = self.0.get(&point).map(Vec::as_slice) else {
            return false;
        };
        self.0.remove(&point);
        for (end, other) in [(a, b), (b, a)] {
            if let Some(ends) = self.0.get_mut(&end) {
                ends.retain(|&end| end != point && end != other);
                ends.push(other);
            }
        }
        true
    }

    fn edges(&self) -> Vec<[u32; 2]> {
        let ends = self.0.iter();
        let edges = ends.flat_map(|(&a, ends)| ends.iter().map(move |&b| [a, b]));
        let mut edges: Vec<_> = edges.filter(|[a, b]| a < b).collect();
        edges.sort_unstable();
        edges
    }
}
