//! What hides the places near a line of sight. To look at every face for each of these places
//! would take far too long: the faces near the line are gathered once and sorted into a grid.

use std::ops::Range;

use glam::{DVec2, DVec3};

use crate::picking::face_distance;

/// Closer to a place than this part of the way to it, a face touches it and does not hide it.
const TOUCHING: f64 = 1e-4;
/// The same in the flat view, where that way has no meaning: as a part of the reach.
const TOUCHING_FLAT: f64 = 1e-2;
/// From one side of the grid to the other. More squares take longer to fill than they save.
const MOST_SQUARES: f64 = 128.0;
/// Rounding must not put a place beside the face in front of it. As a part of the reach.
const SLACK: f64 = 1e-6;

/// A line of sight, and how far beside it something still counts.
#[derive(Clone, Copy)]
pub(super) struct View {
    /// In perspective the eye.
    pub origin: DVec3,
    /// Of length 1.
    pub direction: DVec3,
    /// At right angles to the line and to each other.
    across: (DVec3, DVec3),
    /// In metres in the flat view, otherwise for every metre along the line.
    reach: f64,
    is_flat: bool,
}

/// A place as it is seen along that line.
#[derive(Clone, Copy)]
pub(super) struct Seen {
    pub place: DVec3,
    aside: DVec2,
    pub along: f64,
}

impl View {
    pub fn new(origin: DVec3, direction: DVec3, reach: f64, is_flat: bool) -> Self {
        Self {
            origin,
            direction,
            across: direction.any_orthonormal_pair(),
            reach,
            is_flat,
        }
    }

    pub fn see(&self, place: DVec3) -> Seen {
        let way = place - self.origin;
        Seen {
            place,
            aside: DVec2::new(way.dot(self.across.0), way.dot(self.across.1)),
            along: way.dot(self.direction),
        }
    }

    /// How far away from the line something within reach may be.
    fn room(&self, along: f64) -> f64 {
        match self.is_flat {
            true => self.reach,
            false => self.reach * along,
        }
    }

    /// How far beside the line it looks, if it is within reach: measured as the reach is.
    pub fn nearness(&self, seen: &Seen) -> Option<f64> {
        let aside = match self.is_flat {
            true => seen.aside.length(),
            false => seen.aside.length() / seen.along,
        };
        (seen.along > 0.0 && aside <= self.reach).then_some(aside)
    }

    /// Whether all of these lie beyond the same side of what is within reach. Then whatever is
    /// between them does, too. Asked for every edge and face, so it stops as early as it can.
    pub fn is_beside<'a>(&self, places: impl Iterator<Item = &'a Seen> + Clone) -> bool {
        let room = |it: &Seen| self.room(it.along);
        places.clone().all(|it| it.aside.x > room(it))
            || places.clone().all(|it| -it.aside.x > room(it))
            || places.clone().all(|it| it.aside.y > room(it))
            || places.clone().all(|it| -it.aside.y > room(it))
            || places.clone().all(|it| it.along <= 0.0)
    }
}

/// The faces that can hide something within reach.
pub(super) struct Blinds {
    view: View,
    /// Of all these faces, one after the other.
    corners: Vec<Seen>,
    faces: Vec<Range<usize>>,
    /// How many squares the grid has from side to side. It covers all that is within reach.
    side: usize,
    /// For every square the number of its last link, counted from 1; 0 if there is none.
    squares: Vec<usize>,
    /// A face that may be seen in a square, and the number of the link before it.
    links: Vec<(usize, usize)>,
    /// The face that hid the last place. A large one hides nearly all of them.
    last: usize,
}

impl Blinds {
    pub fn new<'a, Face>(view: View, all: impl Iterator<Item = Face>) -> Self
    where
        Face: Iterator<Item = &'a Seen> + Clone,
    {
        let (mut corners, mut faces): (Vec<Seen>, _) = (vec![], vec![]);
        for face in all {
            if !view.is_beside(face.clone()) {
                let start = corners.len();
                corners.extend(face);
                faces.push(start..corners.len());
            }
        }
        let side = (faces.len() as f64).sqrt().clamp(1.0, MOST_SQUARES) as usize;
        let mut blinds = Self {
            view,
            corners,
            faces,
            side,
            squares: vec![0; side * side],
            links: vec![],
            last: 0,
        };
        for number in 0..blinds.faces.len() {
            let [columns, rows] = blinds.span(&blinds.corners[blinds.faces[number].clone()]);
            for square in rows.flat_map(|row| columns.clone().map(move |it| row * side + it)) {
                blinds.links.push((number, blinds.squares[square]));
                blinds.squares[square] = blinds.links.len();
            }
        }
        blinds
    }

    /// The columns and rows of the grid in which a face may be seen.
    fn span(&self, corners: &[Seen]) -> [std::ops::RangeInclusive<usize>; 2] {
        // Of what reaches behind the eye it cannot be said where it ends.
        if corners.iter().any(|corner| corner.along <= 0.0) {
            return [0, 0].map(|first| first..=self.side - 1);
        }
        let parts = corners.iter().map(|corner| self.part(corner));
        let min = parts.clone().fold(DVec2::INFINITY, DVec2::min);
        let max = parts.fold(DVec2::NEG_INFINITY, DVec2::max);
        let (first, last) = (self.square_at(min - SLACK), self.square_at(max + SLACK));
        [first[0]..=last[0], first[1]..=last[1]]
    }

    /// Where something is seen: from −1 to 1 as far as the reach goes.
    fn part(&self, seen: &Seen) -> DVec2 {
        seen.aside / self.view.room(seen.along)
    }

    fn square_at(&self, part: DVec2) -> [usize; 2] {
        let last = self.side as f64 - 1.0;
        let number = (part + 1.0) / 2.0 * self.side as f64;
        [number.x, number.y].map(|number| number.clamp(0.0, last) as usize)
    }

    /// Whether one of them is before a place within reach.
    pub fn hide(&mut self, seen: &Seen) -> bool {
        let View {
            origin,
            direction,
            reach,
            ..
        } = self.view;
        let (eye, end) = match self.view.is_flat {
            true => {
                let eye = seen.place - direction * seen.along;
                (eye, 1.0 - TOUCHING_FLAT * reach / seen.along)
            }
            false => (origin, 1.0 - TOUCHING),
        };
        let way = seen.place - eye;
        let across = way.normalize_or_zero().any_orthonormal_pair();
        let mut corners = vec![];
        let mut hides = |face: usize| {
            let Some(face) = self.faces.get(face) else {
                return false;
            };
            corners.clear();
            corners.extend(self.corners[face.clone()].iter().map(|it| it.place - eye));
            let distance = face_distance(&corners, way, across);
            distance.is_some_and(|distance| distance > 0.0 && distance < end)
        };
        if hides(self.last) {
            return true;
        }
        let [column, row] = self.square_at(self.part(seen));
        let mut link = self.squares[row * self.side + column];
        while link > 0 {
            let (face, before) = self.links[link - 1];
            if hides(face) {
                self.last = face;
                return true;
            }
            link = before;
        }
        false
    }
}
