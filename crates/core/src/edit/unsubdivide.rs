//! Taking cuts out again, the reverse of `subdivide`: of the lines that divide the faces evenly
//! only every second one stays, or every third one, and so on.
//!
//! Every side of a face lies on some line, and begins at some place along it. From one side the
//! others follow, and from a face its neighbours, so a whole piece depends on two numbers: the
//! column and the row of its first face. Only some of them fit everywhere, for example around the
//! corner of a cube; of those the one that takes out the most is chosen, and of several that take
//! out as much the one that keeps the corners: what a cut has added lies on a straight line.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::dissolve::{Joined, join_faces};
use super::merge::sorted;
use super::subdivide::MAX_CUTS;
use super::topology::{Sets, Topology};
use super::{Outcome, Work};
use crate::error::CoreError;
use crate::mesh::MeshData;

/// Takes out `cuts` lines between every two that stay, where the selected faces are a grid of
/// quads or triangles. Rows that are left over stay narrower.
pub(crate) fn unsubdivide(work: &Work, cuts: u32) -> Result<Outcome, CoreError> {
    let (topology, marks) = (work.topology, &work.marks);
    if !(1..=MAX_CUTS).contains(&cuts) {
        return Err(CoreError::CutsOutOfRange { max: MAX_CUTS });
    }
    let faces = marks.face_list();
    if faces.is_empty() {
        return Err(CoreError::NeedsFaces);
    }
    let mut grid = Grid::new(work, cuts as i32 + 1);
    let mut out = vec![];
    for face in faces {
        if let Some(piece) = grid.piece_from(face) {
            out.extend(grid.lines_out(&piece));
        }
    }
    out.sort_unstable();
    // Of a face that crosses itself in the mirror only one side may agree with its neighbour.
    let goes_twice = |&edge: &u32| {
        let mirror = work.mirror.as_ref();
        let image = mirror.and_then(|mirror| mirror.image_of_edge(topology.ends(edge)));
        let image = image.and_then(|[a, b]| topology.edge_between(a, b));
        image.is_none_or(|image| out.binary_search(&image).is_ok())
    };
    let mut groups = Sets::new(topology.mesh.face_count());
    let mut points = vec![];
    for &edge in out.iter().filter(|edge| goes_twice(edge)) {
        if let Some([a, b]) = topology.joined_sides(edge) {
            groups.join(topology.face(a), topology.face(b));
            points.extend(topology.ends(edge));
        }
    }
    points.sort_unstable();
    points.dedup();
    let joined = match join_faces(work, &mut groups, &points, None) {
        Err(CoreError::CannotDissolve) => return Err(CoreError::NotDivided),
        joined => joined?,
    };
    let Joined {
        mesh,
        faces,
        is_stuck,
    } = joined;
    // Lines that end in others all around belong to no division, and a body with too few of them
    // would fall flat, fold around the points that it cannot do without, or hang together at
    // edges that were two before.
    let is_smaller = mesh.point_count() < topology.mesh.point_count();
    if !is_smaller
        || is_stuck
        || doubles(&mesh) > doubles(topology.mesh)
        || crowded(&Topology::of(&mesh)) > crowded(topology)
    {
        return Err(CoreError::NotDivided);
    }
    let is_meant = |&(_, old): &(u32, u32)| marks.has_face(old);
    let faces = faces.into_iter().filter(is_meant).map(|(new, _)| new);
    Ok(Outcome::with_faces(mesh, faces.collect(), work.kind))
}

/// How many faces lie on another one with the same points.
fn doubles(mesh: &MeshData) -> usize {
    let mut seen = HashSet::new();
    mesh.faces()
        .filter(|face| !seen.insert(sorted(face)))
        .count()
}

/// How many edges have more than two faces.
fn crowded(topology: &Topology) -> usize {
    let edges = 0..topology.edge_count() as u32;
    edges.filter(|&edge| topology.sides(edge).len() > 2).count()
}

/// `column` times the column of the first face, `row` times its row, and `add`. Counts only up to
/// the next line that stays, where it is 0 again.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
struct Count {
    column: i32,
    row: i32,
    add: i32,
}

impl Count {
    fn plus(self, other: Self, every: i32) -> Self {
        Self {
            column: (self.column + other.column) % every,
            row: (self.row + other.row) % every,
            add: (self.add + other.add) % every,
        }
    }

    fn negative(self, every: i32) -> Self {
        let negative = |value: i32| (every - value) % every;
        Self {
            column: negative(self.column),
            row: negative(self.row),
            add: negative(self.add),
        }
    }

    /// For a step that is walked the other way, the place where it begins.
    fn reversed(self, every: i32) -> Self {
        let one = Self {
            add: 1,
            ..Self::default()
        };
        self.plus(one, every).negative(every)
    }

    fn at(self, [column, row]: [i32; 2], every: i32) -> i32 {
        (self.column * column + self.row * row + self.add) % every
    }
}

/// Where one side of a face lies, walked with the face on the left.
#[derive(Clone, Copy)]
struct Spot {
    /// Where on its line it begins.
    along: Count,
    /// Which line it is, counted to the left. 0 stays.
    line: Count,
}

/// How the lines run through a face.
#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Quad,
    Triangle,
    /// A triangle that is a quad without its far side: there the lines of a grid meet, as at the
    /// poles of a ball. With the number of the side opposite to that point.
    Fan(u32),
}

impl Cell {
    /// How many turns it takes from the first side of the pattern to this side of the face, and
    /// how many once around.
    fn turns(self, side: u32) -> (u32, u32) {
        match self {
            Self::Quad => (side, 4),
            Self::Triangle => (side, 3),
            Self::Fan(first) => match (side + 3 - first) % 3 {
                2 => (3, 4),
                side => (side, 4),
            },
        }
    }

    /// The next side, counted around the face, and so on.
    fn turned(self, mut spot: Spot, times: u32, every: i32) -> Spot {
        for _ in 0..times {
            let Spot { along, line } = spot;
            let behind = match self {
                Self::Triangle => along.plus(line, every),
                _ => along,
            };
            spot = Spot {
                along: line,
                line: behind.reversed(every),
            };
        }
        spot
    }

    /// The same side in a mirror that stands upright on it.
    fn mirrored(self, Spot { along, line }: Spot, every: i32) -> Spot {
        let along = match self {
            Self::Triangle => along.plus(line, every),
            _ => along,
        };
        Spot {
            along: along.reversed(every),
            line,
        }
    }
}

/// Faces that hang together, and what is known about their lines.
#[derive(Default)]
struct Piece {
    faces: Vec<u32>,
    /// All of these have to be 0.
    rules: BTreeSet<Count>,
    /// How many edges between two faces lie on each line.
    lines: BTreeMap<Count, u32>,
    /// The corners at points where a grid is not regular.
    knots: BTreeMap<(Count, Count), u32>,
    /// For every line and the places along it, how far the points there lie from the straight way
    /// between their neighbours on the line.
    bends: BTreeMap<Count, BTreeMap<Count, f64>>,
    /// How far these ways go in all.
    length: f64,
}

impl Piece {
    /// How much the lines that stay bend at the points that they lose.
    fn bend(&self, place: [i32; 2], every: i32) -> f64 {
        let lines = self.bends.iter();
        let staying = lines.filter(|(line, _)| line.at(place, every) == 0);
        let points = staying.flat_map(|(_, points)| points);
        let lost = points.filter(|(along, _)| along.at(place, every) != 0);
        lost.map(|(_, bend)| bend).sum()
    }
}

struct Grid<'a> {
    work: &'a Work<'a>,
    /// Every how many lines one stays.
    every: i32,
    /// Only for selected faces with three or four corners.
    cells: Vec<Option<Cell>>,
    /// For every face the first side of its pattern, once it is known.
    spots: Vec<Option<Spot>>,
    is_knot: Vec<bool>,
}

impl<'a> Grid<'a> {
    fn new(work: &'a Work<'a>, every: i32) -> Self {
        let topology = work.topology;
        let points = 0..topology.mesh.point_count() as u32;
        let is_triangle =
            |face: u32| work.marks.has_face(face) && topology.corners(face).len() == 3;
        let is_pole = |point: u32| {
            let corners = topology.corners_at(point);
            let is_fan = |&corner: &u32| {
                let beyond = across(topology, topology.next(corner));
                is_triangle(topology.face(corner))
                    && !beyond.is_some_and(|side| is_triangle(topology.face(side)))
            };
            corners.len() > 2 && corners.iter().all(is_fan)
        };
        let is_pole: Vec<_> = points.clone().map(is_pole).collect();
        let cell = |face: u32| {
            let mut corners = topology.corners(face);
            match (work.marks.has_face(face), corners.len()) {
                (true, 4) => Some(Cell::Quad),
                (true, 3) => {
                    let pole = corners.position(|it| is_pole[topology.point(it) as usize]);
                    Some(pole.map_or(Cell::Triangle, |pole| Cell::Fan((pole as u32 + 1) % 3)))
                }
                _ => None,
            }
        };
        let faces = 0..topology.mesh.face_count() as u32;
        let cells: Vec<_> = faces.map(cell).collect();

        let is_knot = |point: u32| {
            let corners = topology.corners_at(point).iter();
            let mut around = corners.map(|&corner| cells[topology.face(corner) as usize]);
            let usual = match around.clone().all(|cell| cell == Some(Cell::Triangle)) {
                true => 6,
                false => 4,
            };
            let mut edges = topology.edges_at(point).iter();
            !is_pole[point as usize]
                && topology.edges_at(point).len() != usual
                && around.all(|cell| cell.is_some())
                && edges.all(|&edge| topology.joined_sides(edge).is_some())
        };
        Self {
            is_knot: points.map(is_knot).collect(),
            spots: vec![None; cells.len()],
            work,
            every,
            cells,
        }
    }

    /// The side of a face that begins at this corner. Only for faces that have been reached.
    fn spot(&self, corner: u32) -> Option<Spot> {
        let face = self.work.topology.face(corner);
        let (cell, first) = (self.cells[face as usize]?, self.spots[face as usize]?);
        let side = corner - self.work.topology.corners(face).start;
        Some(cell.turned(first, cell.turns(side).0, self.every))
    }

    /// Everything that hangs together with this face; `None` if it has been part of another piece
    /// or is no part of a grid.
    fn piece_from(&mut self, face: u32) -> Option<Piece> {
        let topology = self.work.topology;
        if self.cells[face as usize].is_none() || self.spots[face as usize].is_some() {
            return None;
        }
        let mut piece = Piece::default();
        let unknown = |column, row| Count {
            column,
            row,
            add: 0,
        };
        let first = Spot {
            along: unknown(1, 0),
            line: unknown(0, 1),
        };
        self.reach(topology.corners(face).start, first, &mut piece);
        let mut done = 0;
        while let Some(&face) = piece.faces.get(done) {
            done += 1;
            let is_triangle = |face: u32| self.cells[face as usize] == Some(Cell::Triangle);
            let is_triangular = is_triangle(face);
            for corner in topology.corners(face) {
                let Some(spot) = self.spot(corner) else {
                    continue;
                };
                if self.is_knot[topology.point(corner) as usize] {
                    *piece.knots.entry((spot.along, spot.line)).or_default() += 1;
                }
                if let Some([bend, length]) = self.bend(corner) {
                    let line = piece.bends.entry(spot.line).or_default();
                    *line.entry(spot.along).or_default() += bend;
                    piece.length += length;
                }
                let Some(other) = across(topology, corner) else {
                    continue;
                };
                let beyond = topology.face(other);
                if beyond == face || self.cells[beyond as usize].is_none() {
                    continue;
                }
                if corner < other {
                    *piece.lines.entry(spot.line).or_default() += 1;
                }
                // The lines of triangles go on in triangles only.
                if is_triangular != (self.cells[beyond as usize] == Some(Cell::Triangle)) {
                    piece.rules.insert(spot.line);
                }
                let seen = Spot {
                    along: spot.along.reversed(self.every),
                    line: spot.line.negative(self.every),
                };
                self.reach(other, seen, &mut piece);
            }
            if let Some((corner, spot)) = self.image(face) {
                self.reach(corner, spot, &mut piece);
            }
        }
        Some(piece)
    }

    /// How far the point at this corner lies from the straight way between its two neighbours on
    /// the line of this side, and how long that way is; `None` where the line ends.
    fn bend(&self, corner: u32) -> Option<[f64; 2]> {
        let topology = self.work.topology;
        let cell_at = |corner: u32| {
            let face = topology.face(corner);
            let cell = self.cells[face as usize]?;
            // At a pole all lines end.
            let side = corner - topology.corners(face).start;
            (!matches!(cell, Cell::Fan(first) if side == (first + 2) % 3)).then_some(cell)
        };
        // Around the point, over the lines that cross this one there.
        let crossing = match cell_at(corner)? {
            Cell::Triangle => 2,
            _ => 1,
        };
        let mut beyond = corner;
        for _ in 0..crossing {
            beyond = across(topology, topology.previous(beyond))?;
            cell_at(beyond)?;
        }
        let place = |corner: u32| self.work.place(topology.point(corner));
        let here = place(corner);
        let [back, on] = [topology.previous(beyond), topology.next(corner)].map(place);
        let way = on - back;
        let share = (here - back).dot(way) / way.length_squared().max(f64::MIN_POSITIVE);
        let nearest = back + way * share.clamp(0.0, 1.0);
        Some([
            here.distance(nearest),
            back.distance(here) + here.distance(on),
        ])
    }

    /// Notes where a side lies, or what must be true so that it fits what is known already.
    fn reach(&mut self, corner: u32, spot: Spot, piece: &mut Piece) {
        let face = self.work.topology.face(corner);
        let Some(cell) = self.cells[face as usize] else {
            return;
        };
        let (turns, around) = cell.turns(corner - self.work.topology.corners(face).start);
        let spot = cell.turned(spot, (around - turns) % around, self.every);
        if let Some(known) = self.spots[face as usize] {
            for (a, b) in [(known.along, spot.along), (known.line, spot.line)] {
                piece
                    .rules
                    .insert(a.plus(b.negative(self.every), self.every));
            }
        } else {
            self.spots[face as usize] = Some(spot);
            piece.faces.push(face);
        }
    }

    /// One side of the mirror image of a face, which has to be divided like the face itself.
    fn image(&self, face: u32) -> Option<(u32, Spot)> {
        let topology = self.work.topology;
        let mirror = self.work.mirror.as_ref()?;
        let image = mirror.image_of_face(face)?;
        let cell = self.cells[face as usize]?;
        let same_cell = |other: Cell| (other == Cell::Triangle) == (cell == Cell::Triangle);
        self.cells[image as usize].filter(|&other| same_cell(other))?;
        let ends = |corner: u32| [corner, topology.next(corner)].map(|it| topology.point(it));
        let corner = topology.corners(face).start;
        let [a, b] = ends(corner);
        let (a, b) = (mirror.image(a)?, mirror.image(b)?);
        let spot = self.spot(corner)?;
        topology
            .corners(image)
            .find_map(|corner| match ends(corner) {
                it if it == [b, a] => Some((corner, cell.mirrored(spot, self.every))),
                it if it == [a, b] => Some((corner, spot)),
                _ => None,
            })
    }

    /// The edges of a piece that are taken out; none if it is not divided regularly.
    fn lines_out(&self, piece: &Piece) -> Vec<u32> {
        if piece.lines.is_empty() {
            return vec![];
        }
        let every = self.every;
        let places = (0..every).flat_map(|column| (0..every).map(move |row| [column, row]));
        let fits = |place: &[i32; 2]| piece.rules.iter().all(|rule| rule.at(*place, every) == 0);
        let stay = |place: [i32; 2]| {
            let lines = piece.lines.iter();
            let stay = lines.filter(|(line, _)| line.at(place, every) == 0);
            stay.map(|(_, count)| count).sum::<u32>()
        };
        // Where a grid is not regular, lines should meet that stay.
        let met = |place: [i32; 2]| {
            let knots = piece.knots.iter();
            let met = knots.filter(|((along, line), _)| {
                along.at(place, every) == 0 && line.at(place, every) == 0
            });
            met.map(|(_, count)| count).sum::<u32>()
        };
        let places: Vec<_> = places
            .filter(fits)
            .map(|place| ((stay(place), Reverse(met(place))), place))
            .collect();
        let best = places.iter().map(|(value, _)| *value).min();
        let equal = places.iter().filter(|(value, _)| Some(*value) == best);
        // What goes should not have been a corner.
        let bent = equal.map(|&(_, place)| (piece.bend(place, every), place));
        let bent: Vec<_> = bent.collect();
        let least = bent
            .iter()
            .map(|(bend, _)| *bend)
            .fold(f64::INFINITY, f64::min);
        let Some(&(_, place)) = bent
            .iter()
            .find(|(bend, _)| *bend <= least + 1e-6 * piece.length)
        else {
            return vec![];
        };
        let topology = self.work.topology;
        let corners = piece
            .faces
            .iter()
            .flat_map(|&face| topology.corners(face))
            .filter(|&corner| {
                let other = across(topology, corner).filter(|&other| {
                    let beyond = topology.face(other);
                    corner < other
                        && beyond != topology.face(corner)
                        && self.cells[beyond as usize].is_some()
                });
                let spot = other.and_then(|_| self.spot(corner));
                spot.is_some_and(|spot| spot.line.at(place, every) != 0)
            });
        corners.map(|corner| topology.edge(corner)).collect()
    }
}

/// The same edge as the side of the face beyond it, if there is exactly one that looks the same
/// way.
fn across(topology: &Topology, side: u32) -> Option<u32> {
    let [a, b] = topology.joined_sides(topology.edge(side))?;
    Some(if a == side { b } else { a })
}
