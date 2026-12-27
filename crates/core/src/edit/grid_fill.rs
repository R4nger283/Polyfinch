//! Fills a closed line of edges with a grid of faces with four corners instead of one face.

use std::collections::HashSet;

use glam::DVec3;

use super::Work;
use super::draft::Draft;
use super::merge::sorted;
use super::space::exact;
use super::subdivide::MAX_FACES;
use crate::error::CoreError;
use crate::mesh::FaceLook;

/// The new faces run along the outline in its order. If there is another one, it is the mirror
/// image of the first and gets the image of its grid. `seen` are the points of the faces that
/// are there already.
pub(super) fn fill_with_grid(
    work: &Work,
    draft: &mut Draft,
    outlines: &[Vec<u32>],
    look: FaceLook,
    seen: &mut HashSet<Vec<u32>>,
) -> Result<(), CoreError> {
    let Some(outline) = outlines.first() else {
        return Ok(());
    };
    if outline.len() < 4 || !outline.len().is_multiple_of(2) {
        return Err(CoreError::NeedsEvenLine);
    }
    let half = outline.len() / 2;
    let (start, width) = match images_along(work, outline) {
        Some(sum) if outlines.len() == 1 => even_corners(work, outline, sum),
        _ => corners(work, outline),
    };
    let faces = (width * (half - width) * outlines.len()) as u64;
    if faces > MAX_FACES {
        return Err(CoreError::TooManyFaces);
    }
    if half == 2 {
        outlines
            .iter()
            .for_each(|outline| draft.push(outline, look));
        return Ok(());
    }
    // The image runs backwards: from its end on the points follow each other as in the first.
    let turned = outlines.get(1).map(|image| image.iter().rev().copied());
    let lines = [Some(outline.clone()), turned.map(Iterator::collect)];
    for (outline, is_turned) in lines.into_iter().flatten().zip([false, true]) {
        for mut corners in grid(draft, &outline, start, width) {
            if seen.insert(sorted(&corners)) {
                if is_turned {
                    corners.reverse();
                }
                draft.push(&corners, look);
            }
        }
    }
    Ok(())
}

/// Adds the points inside. The faces run along the outline.
fn grid(draft: &mut Draft, outline: &[u32], start: usize, width: usize) -> Vec<[u32; 4]> {
    let half = outline.len() / 2;
    let height = half - width;
    let at = |step: usize| outline[(start + step) % outline.len()];
    let bottom: Vec<_> = (0..=width).map(at).collect();
    let right: Vec<_> = (width..=half).map(at).collect();
    let top: Vec<_> = (half..=half + width).rev().map(at).collect();
    let left: Vec<_> = (half + width..=2 * half).rev().map(at).collect();

    let mut faces = vec![];
    let mut before = bottom.clone();
    for row in 1..=height {
        let v = row as f64 / height as f64;
        let mut line = Vec::with_capacity(width + 1);
        for column in 0..=width {
            line.push(match column {
                _ if row == height => top[column],
                0 => left[row],
                _ if column == width => right[row],
                _ => {
                    // Coons' patch: a point inside follows all four sides.
                    let u = column as f64 / width as f64;
                    let place = |point: u32| exact(draft.point(point));
                    let [below, above] = [bottom[column], top[column]].map(place);
                    let [west, east] = [left[row], right[row]].map(place);
                    let ends = [bottom[0], bottom[width], top[0], top[width]].map(place);
                    let flat = ends[0].lerp(ends[1], u).lerp(ends[2].lerp(ends[3], u), v);
                    let inside: DVec3 = below.lerp(above, v) + west.lerp(east, u) - flat;
                    draft.add_point(inside.as_vec3().into())
                }
            });
        }
        let pairs = before.windows(2).zip(line.windows(2));
        faces.extend(pairs.map(|(low, high)| [low[0], low[1], high[1], high[0]]));
        before = line;
    }
    faces
}

/// For an outline that is its own mirror image: point `step` has its image at this number less
/// `step`, counted around. `None` for others.
fn images_along(work: &Work, outline: &[u32]) -> Option<usize> {
    let count = outline.len();
    let first = work.image(*outline.first()?)?;
    let sum = outline.iter().position(|&point| point == first)?;
    let mut steps = outline.iter().enumerate();
    let is_image = steps
        .all(|(step, &point)| work.image(point) == Some(outline[(sum + count - step) % count]));
    is_image.then_some(sum)
}

/// Like [`corners`], but only grids that are their own mirror image.
fn even_corners(work: &Work, outline: &[u32], sum: usize) -> (usize, usize) {
    let (count, half) = (outline.len(), outline.len() / 2);
    let bends = bends(work, outline);
    // Either the first corner lies in the mirror and the grid stands on it, or its image is one
    // of the two corners beside it.
    let from = |start: usize| (sum + 2 * count - 2 * start) % count;
    let grids = (0..half).flat_map(|start| {
        let stands = from(start) % half == 0 && half.is_multiple_of(2);
        let beside = [from(start), (from(start) + half) % count];
        let beside = beside.map(|width| (0 < width && width < half).then_some(width));
        let widths = [stands.then_some(half / 2), beside[0], beside[1]];
        widths
            .into_iter()
            .flatten()
            .map(move |width| (start, width))
    });
    let rank = |&(start, width): &(usize, usize)| {
        let bend = bends[start] + bends[(start + width) % half];
        (-bend, (2 * width).abs_diff(half), start, width)
    };
    grids.min_by_key(rank).unwrap_or((0, 1))
}

/// How much the outline bends in each point together with the one opposite, where a grid always
/// has another corner. Rounded, so that equal bends really are equal.
fn bends(work: &Work, outline: &[u32]) -> Vec<i64> {
    let (count, half) = (outline.len(), outline.len() / 2);
    let place = |step: usize| work.place(outline[step % count]);
    let bend = |step: usize| {
        let to = (place(step + 1) - place(step)).normalize_or_zero();
        let from = (place(step) - place(step + count - 1)).normalize_or_zero();
        from.dot(to).clamp(-1.0, 1.0).acos()
    };
    (0..half)
        .map(|step| ((bend(step) + bend(step + half)) * 1e4).round() as i64)
        .collect()
}

/// Where the grid begins and how wide it is. Its four corners lie where the outline bends most;
/// if it bends evenly, the grid is as square as it can be.
fn corners(work: &Work, outline: &[u32]) -> (usize, usize) {
    let half = outline.len() / 2;
    let bends = bends(work, outline);
    let mut order: Vec<_> = (0..half).collect();
    order.sort_by_key(|&step| (-bends[step], step));
    let like = |rank: usize| -> Vec<usize> {
        let bend = order.get(rank).map(|&step| bends[step]);
        (0..half)
            .filter(|&step| Some(bends[step]) == bend)
            .collect()
    };
    let others = like(1);
    let mut best = (usize::MAX, 0, 1);
    for start in like(0) {
        // The nearest ones to half way round.
        let goal = (start + half / 2) % half;
        let next = others.partition_point(|&step| step < goal) + others.len();
        for near in next.saturating_sub(2)..next + 2 {
            let width = (others[near % others.len()] + half - start) % half;
            if width > 0 {
                best = best.min(((2 * width).abs_diff(half), start, width));
            }
        }
    }
    (best.1, best.2)
}
