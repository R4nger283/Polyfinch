use std::collections::BTreeMap;

use glam::DVec3;
use serde::{Deserialize, Serialize};

use super::draft::{Draft, rings};
use super::overlap::{Rest, without_doubles};
use super::space::exact;
use super::topology::{Sets, Topology};
use super::triangles::leader;
use super::{ElementKind, Elements, Outcome, Work};
use crate::error::CoreError;
use crate::mesh::MeshData;

/// Where points end up when they are merged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum MergeAt {
    /// All of them in the middle.
    #[default]
    Center,
    /// Those that hang together through selected edges in their own middle: every selected edge
    /// shrinks to a point.
    EachPiece,
}

/// Makes one point out of several. Faces that lose their area on the way disappear.
pub(crate) fn merge(work: &Work, at: MergeAt) -> Result<Outcome, CoreError> {
    let topology = work.topology;
    let marked = work.marks.point_list();
    let mut sets = Sets::new(topology.mesh.point_count());
    match at {
        MergeAt::Center => {
            // Each side for itself, unless they meet in the mirror.
            let side = |point: u32| match &work.mirror {
                Some(mirror) => mirror.side_at(exact(topology.mesh.points()[point as usize])),
                None => 0.0,
            };
            for of_side in [1.0, -1.0] {
                let points = marked.iter().filter(|&&point| side(point) != -of_side);
                let points: Vec<_> = points.collect();
                for pair in points.windows(2) {
                    sets.join(*pair[0], *pair[1]);
                }
            }
        }
        MergeAt::EachPiece => {
            for edge in work.marks.edge_list() {
                let [a, b] = topology.ends(edge);
                sets.join(a, b);
            }
        }
    }
    let target: Vec<_> = (0..topology.mesh.point_count() as u32)
        .map(|point| sets.find(point))
        .collect();
    if marked.iter().all(|&point| target[point as usize] == point) {
        return Err(CoreError::TooFewPoints { needed: 2 });
    }
    collapse(work, &marked, &target, true)
}

/// Marked points that edges join become one, in the middle of them.
pub(crate) fn merge_linked(mesh: &MeshData, marked: &[bool]) -> Result<MeshData, CoreError> {
    let topology = Topology::of(mesh);
    let mut sets = Sets::new(mesh.point_count());
    for &[a, b] in topology.edges() {
        if marked[a as usize] && marked[b as usize] {
            sets.join(a, b);
        }
    }
    let every = || 0..mesh.point_count() as u32;
    let target: Vec<_> = every().map(|point| sets.find(point)).collect();
    let points: Vec<_> = every().filter(|&point| marked[point as usize]).collect();
    let work = Work::on_all(&topology, [1.0; 3], &Elements::none(ElementKind::Points));
    Ok(collapse(&work, &points, &target, false)?.mesh)
}

/// Every point of `points` moves into the one that `target` names for it, which goes to the
/// middle of all that come together there. If `keeps_points`, that one stays even if nothing is
/// left that needs it.
pub(super) fn collapse(
    work: &Work,
    points: &[u32],
    target: &[u32],
    keeps_points: bool,
) -> Result<Outcome, CoreError> {
    collapse_at(work, points, target, keeps_points, |_| None)
}

/// The same, but where `place` knows one for a target, it goes there and not to the middle.
pub(super) fn collapse_at(
    work: &Work,
    points: &[u32],
    target: &[u32],
    keeps_points: bool,
    place: impl Fn(u32) -> Option<DVec3>,
) -> Result<Outcome, CoreError> {
    struct Meeting {
        sum: DVec3,
        count: u32,
        stays: bool,
    }

    let topology = work.topology;
    let mut draft = Draft::new(topology);
    draft.merge_looks(target);
    let mut meetings: BTreeMap<u32, Meeting> = BTreeMap::new();
    for &point in points {
        let meeting = meetings.entry(target[point as usize]).or_insert(Meeting {
            sum: DVec3::ZERO,
            count: 0,
            stays: keeps_points,
        });
        meeting.sum += exact(draft.point(point));
        meeting.count += 1;
        meeting.stays |= topology.edges_at(point).is_empty();
        draft.forget_point(point);
    }
    let mut merged = vec![];
    for (point, Meeting { sum, count, stays }) in meetings {
        if stays {
            draft.keep_point(point);
        }
        if count > 1 {
            let mut middle = place(point).unwrap_or(sum / f64::from(count));
            let mirror = work.mirror.as_ref();
            if mirror.is_some_and(|mirror| mirror.side_at(middle) == 0.0) {
                middle.x = 0.0;
            }
            draft.move_point(point, middle.as_vec3().into());
            merged.push(point);
        }
    }

    let mut is_met = vec![false; target.len()];
    for &point in &merged {
        is_met[point as usize] = true;
    }
    let faces = || 0..topology.mesh.face_count() as u32;
    let is_hit = |face: u32| {
        let mut old = topology.points(face).iter();
        old.any(|&point| is_met[target[point as usize] as usize])
    };
    let rests = faces().filter(|&face| is_hit(face)).flat_map(|face| {
        // An outline that meets itself comes apart like that of its mirror image.
        let leader = leader(work, face);
        let is_turned = leader.as_ref().is_some_and(|leader| leader.is_turned);
        let old = leader.map_or_else(|| topology.points(face).to_vec(), |leader| leader.images());
        let corners: Vec<_> = old.iter().map(|&point| target[point as usize]).collect();
        let smooth = topology.mesh.is_smooth(face as usize);
        rings(&corners).into_iter().map(move |mut corners| {
            if is_turned {
                corners.reverse();
            }
            Rest {
                face,
                corners,
                smooth,
            }
        })
    });
    let rests = without_doubles(topology, &draft, target, rests.collect());
    let mut rests = rests.into_iter().peekable();
    for face in faces() {
        if !is_hit(face) {
            draft.keep_face(face);
        }
        while let Some(rest) = rests.next_if(|rest| rest.face == face) {
            draft.add_face(&rest.corners, rest.smooth);
        }
    }
    for &[a, b] in topology.mesh.loose_edges() {
        draft.add_edge(target[a as usize], target[b as usize]);
    }
    let finished = draft.finish()?;
    let points = merged.iter().filter_map(|&point| finished.point(point));
    let elements = match work.kind {
        ElementKind::Points => Elements::Points(points.collect()),
        kind => Elements::none(kind),
    };
    Ok(Outcome {
        elements,
        mesh: finished.mesh,
    })
}

pub(super) fn sorted(corners: &[u32]) -> Vec<u32> {
    let mut corners = corners.to_vec();
    corners.sort_unstable();
    corners.dedup();
    corners
}
