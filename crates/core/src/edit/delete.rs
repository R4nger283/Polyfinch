use super::draft::Draft;
use super::{ElementKind, Outcome, Work};
use crate::error::CoreError;

/// Removes what is selected and everything that cannot exist without it: faces lose their edges
/// and points unless something else needs them, and a face goes with each of its edges and
/// points.
pub(crate) fn delete(work: &Work) -> Result<Outcome, CoreError> {
    let (topology, marks) = (work.topology, &work.marks);
    if !marks.points.contains(&true) {
        return Err(CoreError::NoElements);
    }
    let is_hit = |corner: u32| match work.kind {
        ElementKind::Points => marks.has_point(topology.point(corner)),
        ElementKind::Edges => marks.has_edge(topology.edge(corner)),
        ElementKind::Faces => marks.has_face(topology.face(corner)),
    };
    let mut draft = Draft::new(topology);
    for face in 0..topology.mesh.face_count() as u32 {
        if !topology.corners(face).any(is_hit) {
            draft.keep_face(face);
        }
    }
    for &[a, b] in topology.mesh.loose_edges() {
        let edge = topology.edge_between(a, b);
        let is_hit = match work.kind {
            ElementKind::Points => marks.has_point(a) || marks.has_point(b),
            ElementKind::Edges => edge.is_some_and(|edge| marks.has_edge(edge)),
            ElementKind::Faces => false,
        };
        if !is_hit {
            draft.add_edge(a, b);
        }
    }
    if work.kind == ElementKind::Points {
        for point in marks.point_list() {
            draft.forget_point(point);
        }
    }
    Ok(Outcome::with_nothing(draft.finish()?.mesh, work.kind))
}
