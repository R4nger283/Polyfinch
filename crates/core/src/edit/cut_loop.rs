//! Cuts a row of quads lengthwise: new lines of edges run around the body.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::draft::Draft;
use super::loops::Ring;
use super::mirror::Mirror;
use super::sight::Sight;
use super::slide::SlideRail;
use super::space::{Space, exact};
use super::subdivide::{Cutter, MAX_CUTS, MAX_FACES};
use super::topology::Topology;
use super::{ElementKind, Outcome, Work};
use crate::document::Document;
use crate::error::CoreError;
use crate::mesh::FaceLook;
use crate::picking::Ray;

/// Where a cut around the object would run. All places are in the world.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CutHit {
    /// For the command: the edge that is meant.
    pub edge: [u32; 2],
    /// From the middle of that edge to both of its ends.
    pub rail: SlideRail,
    /// Two places for each piece of the line through the middle of the row; empty if there are
    /// no quads to cut.
    pub line: Vec<[f64; 3]>,
}

/// Through the row that `edge` crosses, or through those of all selected edges. `slide` moves
/// the new lines along the edges that they cut: at 1 the last one would reach the second end.
pub(crate) fn cut_loop(
    work: &Work,
    edge: Option<[u32; 2]>,
    cuts: u32,
    slide: f32,
) -> Result<Outcome, CoreError> {
    let topology = work.topology;
    if !(1..=MAX_CUTS).contains(&cuts) {
        return Err(CoreError::CutsOutOfRange { max: MAX_CUTS });
    }
    if !(slide > -1.0 && slide < 1.0) {
        return Err(CoreError::SlideOutOfRange);
    }
    let starts: Vec<[u32; 2]> = match edge {
        Some([a, b]) => {
            let exists = topology.edge_between(a, b).is_some();
            exists.then_some(()).ok_or(CoreError::NoSuchElement)?;
            let image = work.mirror.as_ref();
            let image = image.and_then(|mirror| mirror.image_of_edge([a, b]));
            [[a, b]].into_iter().chain(image).collect()
        }
        None => {
            let starts = work.starts(&work.marks.edge_list()).into_iter();
            starts.map(|(ends, _)| ends).collect()
        }
    };
    if starts.is_empty() {
        return Err(CoreError::NeedsEdges);
    }

    let mut cutter = Cutter {
        work,
        draft: Draft::with_edges(topology),
        cuts: cuts as usize,
        points_on: HashMap::new(),
    };
    let parts = f64::from(cuts + 1);
    let shares: Vec<f64> = (1..=cuts)
        .map(|cut| (f64::from(cut) + f64::from(slide)) / parts)
        .collect();
    let mut faces = 0;
    for start in starts {
        let is_cut = |[a, b]: [u32; 2]| {
            let edge = topology.edge_between(a, b);
            edge.is_none_or(|edge| cutter.points_on.contains_key(&edge))
        };
        if is_cut(start) {
            continue;
        }
        let ring = Ring::through(topology, start);
        let rungs: HashSet<_> = ring.rungs.iter().copied().collect();
        let comes_back = |rung: &[u32; 2]| {
            let image = work.mirror.as_ref().and_then(|it| it.image_of_edge(*rung));
            image.is_some_and(|[a, b]| rungs.contains(&[b, a]))
        };
        let both = on_both_sides(&shares);
        let shares = match comes_back(&start) {
            // The row runs through the mirror, so the lines need images in the same row.
            true => both,
            // It ends at an edge with more than two faces, and so does its image, from the other
            // side: each of them would cut that edge in another place.
            false if both.len() != shares.len() && ring.rungs.iter().any(comes_back) => {
                return Err(CoreError::NotWithMirror);
            }
            false => shares.clone(),
        };
        faces += ring.faces.len() as u64 * (shares.len() as u64 + 1).pow(2);
        if faces > MAX_FACES {
            return Err(CoreError::TooManyFaces);
        }
        if ring.faces.is_empty() {
            continue;
        }
        for [from, to] in ring.rungs {
            let Some(edge) = topology.edge_between(from, to) else {
                continue;
            };
            // Both sides of a quad need the same number of points. Only rows through the mirror
            // have more of them than others.
            let before = cutter.points_on.get(&edge);
            if before.is_some_and(|points| points.len() != shares.len()) {
                return Err(CoreError::NotWithMirror);
            }
            let [start, end] = [from, to].map(|point| exact(cutter.draft.point(point)));
            let places = shares.iter().map(|&share| start.lerp(end, share));
            let ends = topology.ends(edge);
            let points = places.map(|it| cutter.draft.add_point_on(ends, it.as_vec3().into()));
            let mut points: Vec<_> = points.collect();
            if from > to {
                points.reverse();
            }
            cutter.points_on.insert(edge, points);
        }
    }
    if cutter.points_on.is_empty() {
        return Err(CoreError::NoQuads);
    }

    let mut lines = vec![];
    for face in 0..topology.mesh.face_count() as u32 {
        cut_face(&mut cutter, face, &mut lines);
    }
    // Lines cannot be shown as selected faces.
    let kind = match work.kind {
        ElementKind::Faces => ElementKind::Edges,
        kind => kind,
    };
    Ok(Outcome::with_edges(cutter.draft.finish()?, &lines, kind))
}

fn on_both_sides(shares: &[f64]) -> Vec<f64> {
    let mut both: Vec<f64> = shares
        .iter()
        .flat_map(|share| [*share, 1.0 - share])
        .collect();
    both.sort_by(f64::total_cmp);
    // Those that nearly meet are meant to.
    both.dedup_by(|next, share| {
        let is_same = *next - *share < 1e-3;
        if is_same {
            *share = share.midpoint(*next);
        }
        is_same
    });
    both
}

impl Document {
    /// Which row of quads is meant by a line of sight. The arguments are those of
    /// `element_query`.
    pub fn cut_query(
        &self,
        ray: Ray,
        reach: f64,
        sight: Sight,
    ) -> Result<Option<CutHit>, CoreError> {
        let Some((edge, _)) = self.edge_meant(ray, reach, sight)? else {
            return Ok(None);
        };
        let edit = self.editing()?;
        let object = self.object(edit.object)?;
        let (mesh, space) = (self.mesh(object.mesh)?, Space::of(object.transform));
        let topology = Topology::of(mesh);
        let [back, forward] = edge.map(|point| space.to_world(mesh.points()[point as usize]));
        let image = edit
            .mirror
            .then(|| Mirror::of(&topology).image_of_edge(edge));
        let mut line: Vec<[f64; 3]> = vec![];
        for edge in [edge].into_iter().chain(image.flatten()) {
            let ring = Ring::through(&topology, edge);
            let middles = ring.rungs.iter().map(|ends| {
                let [a, b] = ends.map(|point| space.to_world(mesh.points()[point as usize]));
                a.midpoint(b).into()
            });
            let mut middles: Vec<[f64; 3]> = middles.collect();
            if ring.is_closed {
                middles.extend(middles.first().copied());
            }
            line.extend(middles.windows(2).flatten());
        }
        Ok(Some(CutHit {
            edge,
            rail: SlideRail {
                from: back.midpoint(forward).into(),
                forward: forward.into(),
                back: back.into(),
            },
            line,
        }))
    }
}

fn cut_face(cutter: &mut Cutter, face: u32, lines: &mut Vec<[u32; 2]>) {
    let topology = cutter.work.topology;
    let look = topology.mesh.face_look(face as usize);
    let sides: Vec<_> = topology.corners(face).map(|it| cutter.side(it)).collect();
    let cut: Vec<_> = sides.iter().map(|side| side.len() > 2).collect();
    match (&sides[..], &cut[..]) {
        (_, cut) if !cut.contains(&true) => cutter.draft.keep_face(face),
        ([a, b, c, d], [true, true, true, true]) => cross(cutter, [a, b, c, d], face, lines),
        ([a, b, c, d], [true, _, true, _]) => strips(cutter, [a, b, c, d], look, lines),
        ([a, b, c, d], [_, true, _, true]) => strips(cutter, [b, c, d, a], look, lines),
        // The row ends here; the face only gets more corners.
        _ => cutter.outline(&sides, look),
    }
}

/// From side `a` to side `c`. The others may have points of a row that ends here.
fn strips(
    cutter: &mut Cutter,
    [a, b, c, d]: [&[u32]; 4],
    look: FaceLook,
    lines: &mut Vec<[u32; 2]>,
) {
    let across: Vec<_> = c.iter().rev().copied().collect();
    let last = a.len() - 1;
    for part in 0..last {
        let mut corners = vec![a[part], a[part + 1]];
        if part + 1 == last {
            corners.extend(&b[1..b.len() - 1]);
        } else {
            lines.push([a[part + 1], across[part + 1]]);
        }
        corners.extend([across[part + 1], across[part]]);
        if part == 0 {
            corners.extend(&d[1..d.len() - 1]);
        }
        cutter.draft.push(&corners, look);
    }
}

/// Two rows cross in this quad, or one crosses itself.
fn cross(cutter: &mut Cutter, [a, b, c, d]: [&[u32]; 4], face: u32, lines: &mut Vec<[u32; 2]>) {
    let look = cutter.work.topology.mesh.face_look(face as usize);
    let (last, rows) = (a.len() - 1, b.len() - 1);
    let place = |cutter: &Cutter, point: u32| exact(cutter.draft.point(point));
    // How far along its side a point is.
    let share = |cutter: &Cutter, side: &[u32], at: usize| {
        let [start, here, end] =
            [side[0], side[at], side[side.len() - 1]].map(|point| place(cutter, point));
        match start.distance(end) {
            0.0 => at as f64 / (side.len() - 1) as f64,
            length => start.distance(here) / length,
        }
    };
    let (across, beside): (Vec<_>, Vec<_>) = (
        c.iter().rev().copied().collect(),
        d.iter().rev().copied().collect(),
    );
    let mut before = a.to_vec();
    for row in 1..=rows {
        let mut line = across.clone();
        if row < rows {
            let ends = [beside[row], b[row]];
            let [left, right] = ends.map(|point| place(cutter, point));
            let up = share(cutter, b, row).midpoint(share(cutter, &beside, row));
            for (column, point) in line.iter_mut().enumerate() {
                *point = if column == 0 {
                    ends[0]
                } else if column == last {
                    ends[1]
                } else {
                    // Both lines count the same: in a twisted row they need not meet.
                    let [low, high] = [a[column], across[column]].map(|point| place(cutter, point));
                    let along = share(cutter, a, column).midpoint(share(cutter, &across, column));
                    let inside = left.lerp(right, along).midpoint(low.lerp(high, up));
                    cutter.draft.add_point_in(face, inside.as_vec3().into())
                };
            }
            lines.extend(line.windows(2).map(|pair| [pair[0], pair[1]]));
        }
        for column in 0..last {
            let (low, high) = (&before[column..column + 2], &line[column..column + 2]);
            cutter.draft.push(&[low[0], low[1], high[1], high[0]], look);
            if column > 0 {
                lines.push([low[0], high[0]]);
            }
        }
        before = line;
    }
}
