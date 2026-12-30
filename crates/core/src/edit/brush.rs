//! Painting an object by hand: `object.paint`.
//!
//! A stroke is a way over the screen, and paints the points of the object that are seen under it.
//! However often it comes by, a point is painted once, by how near the middle of the brush has
//! come to it: going back and forth does not make the paint thicker.
//!
//! While the brush moves the command is carried out again and again with a longer way. What does
//! not change in between is kept in the [`Canvas`]; the result is the same without it.

use std::fmt;
use std::mem;
use std::sync::Arc;

use glam::{DVec2, Vec2};

use super::sight::Shade;
use super::space::Space;
use crate::coat::{BARE, Coat, painted, wiped};
use crate::document::{Document, ObjectId};
use crate::error::CoreError;
use crate::image::ImageError;
use crate::material::Color;
use crate::mesh::MeshData;
use crate::screen::{Screen, ScreenView, nearest_on, spot};
use crate::transform::Transform;

/// In so many places a stroke may turn.
const MAX_TURNS: usize = 4096;
/// So far from the middle, as a part of its radius, a brush paints with its whole strength.
const FULL: f64 = 0.5;
/// The view is divided into so many columns and rows, to look only at points near the brush.
const CELLS: usize = 64;

pub(crate) struct Stroke<'a> {
    pub view: ScreenView,
    pub path: &'a [[f64; 2]],
    pub radius: f64,
    pub strength: f32,
    /// `None` takes paint off.
    pub color: Option<Color>,
}

/// The object that is being painted as it is seen, for the next movement of the brush.
#[derive(Clone, Default)]
pub(crate) struct Canvas(Option<Arc<Sheet>>);

impl fmt::Debug for Canvas {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Canvas")
    }
}

/// It says nothing about the document that has it at hand.
impl PartialEq for Canvas {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Canvas {
    /// Lets go of it when the points it knows are nowhere any more.
    pub fn forget_old(&mut self, document: &Document) {
        self.0.take_if(|sheet| {
            let mesh = document.object(sheet.object);
            let mesh = mesh.and_then(|object| document.mesh(object.mesh));
            !mesh.is_ok_and(|mesh| mesh.shares_shape(&sheet.mesh))
        });
    }
}

struct Sheet {
    object: ObjectId,
    /// Only its shape counts, not its paint.
    mesh: Arc<MeshData>,
    transform: Transform,
    view: ScreenView,
    shade: Shade,
    /// Where each point is on the screen; no numbers for one that is not in front of the eye.
    spots: Vec<Vec2>,
    /// The points by the cell of the view that they are in, or that is nearest to them.
    points: Vec<u32>,
    /// Where the points of each cell begin, and where the last ones end.
    cells: Vec<u32>,
    /// A face on which each point can be seen, unless something is in front of it. Empty if one
    /// can look through.
    faces: Vec<Option<u32>>,
    /// Whether a point can be seen, once somebody has asked.
    seen: Vec<Option<bool>>,
    /// The way so far, and how near it has come to each point.
    path: Vec<DVec2>,
    radius: f64,
    distances: Vec<f32>,
    reached: Vec<u32>,
}

/// Column and row of a place, or of the nearest place in the view.
fn cell(spot: DVec2, size: DVec2) -> [usize; 2] {
    let place = (spot / size * CELLS as f64).to_array();
    // Also in range if it is no number.
    place.map(|it| (it.max(0.0) as usize).min(CELLS - 1))
}

impl Sheet {
    /// `None` if the lines of sight do not form a view.
    fn new(
        object: ObjectId,
        mesh: &Arc<MeshData>,
        transform: Transform,
        view: ScreenView,
        shade: Option<Shade>,
    ) -> Option<Self> {
        let screen = Screen::of(&view)?;
        let space = Space::of(transform);
        let count = mesh.point_count();
        let place = |&point: &[f32; 3]| {
            let spot = spot(screen.seen(space.to_world(point)));
            spot.map_or(Vec2::NAN, |spot| spot.as_vec2())
        };
        let spots: Vec<_> = mesh.points().iter().map(place).collect();
        let size = DVec2::from(view.size);
        let number = |spot: &Vec2| {
            let [column, row] = cell(spot.as_dvec2(), size);
            row * CELLS + column
        };
        let mut cells = vec![0_u32; CELLS * CELLS + 1];
        for spot in spots.iter().filter(|spot| spot.is_finite()) {
            cells[number(spot) + 1] += 1;
        }
        for index in 1..cells.len() {
            cells[index] += cells[index - 1];
        }
        let mut next = cells.clone();
        let mut points = vec![0; cells[CELLS * CELLS] as usize];
        for (point, spot) in (0..).zip(&spots).filter(|(_, spot)| spot.is_finite()) {
            let place = &mut next[number(spot)];
            points[*place as usize] = point;
            *place += 1;
        }
        let shade = match shade {
            Some(shade) => shade.seen_from(mesh, space, view.sight),
            None => Shade::new(mesh, space, view.sight),
        };
        Some(Self {
            object,
            mesh: Arc::clone(mesh),
            transform,
            view,
            faces: shade.faces_shown(mesh),
            shade,
            spots,
            points,
            cells,
            seen: vec![None; count],
            path: vec![],
            radius: 0.0,
            distances: vec![f32::INFINITY; count],
            reached: vec![],
        })
    }

    /// Finds out which points the brush reaches on this way. Quick if the last way was a part of
    /// it.
    fn follow(&mut self, path: &[DVec2], radius: f64) {
        if radius != self.radius || !path.starts_with(&self.path) {
            for point in mem::take(&mut self.reached) {
                self.distances[point as usize] = f32::INFINITY;
            }
            self.path.clear();
            self.radius = radius;
        }
        let done = self.path.len();
        self.path = path.to_vec();
        if let (0, &[only]) = (done, path) {
            self.come_by([only; 2]);
        }
        for piece in path.windows(2).skip(done.saturating_sub(1)) {
            if let &[a, b] = piece {
                self.come_by([a, b]);
            }
        }
    }

    fn come_by(&mut self, [a, b]: [DVec2; 2]) {
        let size = DVec2::from(self.view.size);
        let [left, top] = cell(a.min(b) - self.radius, size);
        let [right, bottom] = cell(a.max(b) + self.radius, size);
        for row in top..=bottom {
            let [start, end] = [left, right + 1].map(|at| self.cells[row * CELLS + at] as usize);
            for &point in &self.points[start..end] {
                let index = point as usize;
                let spot = self.spots[index].as_dvec2();
                let nearest = a + (b - a) * nearest_on(a, b, spot);
                let distance = nearest.distance(spot);
                let known = &mut self.distances[index];
                if distance >= self.radius || distance as f32 >= *known {
                    continue;
                }
                if known.is_infinite() {
                    self.reached.push(point);
                }
                *known = distance as f32;
            }
        }
    }

    /// What is painted on every point afterwards; `None` if that is nothing else than before.
    /// `mesh` is the one that it was made for, or the same with other paint.
    fn paint(&mut self, mesh: &MeshData, strength: f64, color: Option<Color>) -> Option<Vec<Coat>> {
        let mut coats = match mesh.coats() {
            [] => vec![BARE; mesh.point_count()],
            coats => coats.to_vec(),
        };
        let mut is_other = false;
        for &point in &self.reached {
            let index = point as usize;
            let share = strength * fading(f64::from(self.distances[index]) / self.radius);
            let coat = match color {
                Some(Color(color)) => painted(coats[index], color, share),
                None => wiped(coats[index], share),
            };
            if coat == coats[index] {
                continue;
            }
            let is_seen = self.seen[index].get_or_insert_with(|| match self.faces.get(index) {
                None => true,
                Some(&face) => face.is_some_and(|it| self.shade.shows_beside(mesh, it, point)),
            });
            if *is_seen {
                coats[index] = coat;
                is_other = true;
            }
        }
        is_other.then_some(coats)
    }
}

/// How strong a brush is, so far from its middle: 1 is at its rim.
fn fading(place: f64) -> f64 {
    let left = ((1.0 - place) / (1.0 - FULL)).clamp(0.0, 1.0);
    left * left * (3.0 - 2.0 * left)
}

/// No pointer gets as far from the view as this, in pixels.
const FAR: f64 = 1e9;

/// Every object with the same mesh changes with it.
pub(crate) fn paint(
    document: &mut Document,
    id: ObjectId,
    stroke: &Stroke<'_>,
) -> Result<(), CoreError> {
    let out_of_range = |min, max| CoreError::ValueOutOfRange { min, max };
    if !(stroke.strength > 0.0 && stroke.strength <= 1.0) {
        return Err(out_of_range(0.0, 1.0));
    }
    if !(stroke.radius > 0.0 && stroke.radius.is_finite()) {
        return Err(out_of_range(0.0, f32::MAX));
    }
    if stroke.path.is_empty() || stroke.path.len() > MAX_TURNS {
        return Err(out_of_range(1.0, MAX_TURNS as f32));
    }
    let object = document.object(id)?;
    if object.image.is_some() {
        return Err(ImageError::NoGeometry.into());
    }
    let (transform, mesh_id) = (object.transform, object.mesh);
    let mesh = Arc::clone(document.mesh(mesh_id)?);
    let path: Vec<_> = stroke.path.iter().map(|&it| DVec2::from(it)).collect();
    // Also refuses what is no number.
    if !path
        .iter()
        .all(|it| it.abs().cmple(DVec2::splat(FAR)).all())
    {
        return Err(CoreError::NothingChanges);
    }

    let known = document.canvas.0.take().and_then(Arc::into_inner);
    let known = known.filter(|it| it.object == id && it.mesh.shares_shape(&mesh));
    let sheet = match known {
        Some(sheet) if sheet.transform == transform && sheet.view == stroke.view => Some(sheet),
        // What hides what depends on the faces alone, and takes the longest to find out.
        known => {
            let shade = known.map(|it| it.shade);
            Sheet::new(id, &mesh, transform, stroke.view, shade)
        }
    };
    let mut sheet = sheet.ok_or(CoreError::NothingChanges)?;
    sheet.follow(&path, stroke.radius);
    let coats = sheet.paint(&mesh, f64::from(stroke.strength), stroke.color);
    document.canvas = Canvas(Some(Arc::new(sheet)));
    let coats = coats.ok_or(CoreError::NothingChanges)?;
    let mesh = MeshData::clone(&mesh).with_coats(coats)?;
    document.replace_mesh(mesh_id, Arc::new(mesh));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::error::CoreError;
    use crate::screen::tests::{deep_view, flat_view};
    use crate::session::Session;
    use crate::shapes::{Shape, cube, plane_grid};

    const RED: Color = Color([255, 0, 0]);
    const BLUE: Color = Color([0, 0, 255]);

    fn session(mesh: MeshData, place: Transform) -> (Session, ObjectId) {
        let mut document = Document::default();
        let id = document.add_mesh_object("shape.cube", mesh, place);
        (Session::new(document), id)
    }

    fn stroke(object: ObjectId, view: ScreenView, path: &[[f64; 2]], color: Color) -> Command {
        Command::PaintPoints {
            object,
            view,
            path: path.to_vec(),
            radius: 20.0,
            strength: 1.0,
            color: Some(color),
        }
    }

    fn mesh(session: &Session, id: ObjectId) -> &Arc<MeshData> {
        let document = session.document();
        document.mesh(document.object(id).unwrap().mesh).unwrap()
    }

    /// 100 pixels are 10 m, and the middle of the view is the origin.
    fn sheet() -> MeshData {
        plane_grid(10.0, 40).unwrap()
    }

    #[test]
    fn paint_is_thick_in_the_middle_and_fades_to_the_rim() {
        let (mut session, id) = session(sheet(), Transform::default());
        let dab = stroke(id, flat_view(false), &[[100.0, 50.0]], RED);
        session.execute(dab).unwrap();
        let mesh = mesh(&session, id);
        for (point, coat) in mesh.points().iter().zip(mesh.coats()) {
            let away = f64::from(point[0].hypot(point[1])) / 2.0;
            let wanted = (fading(away) * 255.0).ceil();
            assert!((f64::from(coat[3]) - wanted).abs() <= 1.0, "{point:?}");
            assert!(coat[3] == 0 || coat[..3] == [255, 0, 0]);
        }
        assert_eq!((fading(0.2), fading(0.5), fading(1.0)), (1.0, 1.0, 0.0));
        assert_eq!(fading(0.75), 0.5);
    }

    #[test]
    fn going_back_and_forth_paints_once() {
        let (session, id) = session(sheet(), Transform::default());
        let half = |path: &[[f64; 2]]| {
            let mut session = session.clone();
            let mut command = stroke(id, flat_view(false), path, RED);
            if let Command::PaintPoints { strength, .. } = &mut command {
                *strength = 0.5;
            }
            session.execute(command).unwrap();
            mesh(&session, id).coats().to_vec()
        };
        let (from, to) = ([80.0, 50.0], [130.0, 60.0]);
        let once = half(&[from, to]);
        assert_eq!(once, half(&[from, to, from, to, from]));
        assert!(once.contains(&[255, 0, 0, 128]));
        // Another stroke lays another coat on it.
        let mut session = session.clone();
        for _ in 0..2 {
            let command = Command::PaintPoints {
                object: id,
                view: flat_view(false),
                path: vec![from, to],
                radius: 20.0,
                strength: 0.5,
                color: Some(RED),
            };
            session.execute(command).unwrap();
        }
        assert!(mesh(&session, id).coats().contains(&[255, 0, 0, 192]));
    }

    #[test]
    fn a_stroke_that_grows_ends_like_one_at_once() {
        let ball = Shape::Sphere {
            radius: 1.0,
            segments: 48,
            rings: 24,
        };
        let place = Transform {
            scale: [2.0, 1.0, 1.5],
            ..Transform::at([0.5, 0.0, 0.0])
        };
        let (mut slow, id) = session(ball.mesh().unwrap(), place);
        let view = deep_view([6.0, -4.0, 3.0], false);
        let mut path = vec![];
        for step in 0..60 {
            let turn = f64::from(step) * 0.3;
            path.push([100.0 + 40.0 * turn.cos(), 50.0 + turn * turn.sin()]);
            // The brush also goes over places where there is nothing.
            let _ = slow.preview(stroke(id, view, &path, BLUE));
        }
        let mut quick = slow.clone();
        slow.commit();
        quick.cancel();
        quick.execute(stroke(id, view, &path, BLUE)).unwrap();
        assert!(!mesh(&slow, id).coats().is_empty());
        assert_eq!(mesh(&slow, id), mesh(&quick, id));
        // The next stroke begins with what is known of the last one.
        let next = stroke(id, view, &[[100.0, 50.0], [90.0, 40.0]], RED);
        let mut fresh = Session::new(slow.document().clone());
        slow.execute(next.clone()).unwrap();
        fresh.execute(next).unwrap();
        assert_eq!(mesh(&slow, id), mesh(&fresh, id));
        // And so does one from another side.
        let next = stroke(
            id,
            deep_view([-5.0, 1.0, 2.0], false),
            &[[100.0, 50.0]],
            RED,
        );
        slow.execute(next.clone()).unwrap();
        fresh.execute(next).unwrap();
        assert_eq!(mesh(&slow, id), mesh(&fresh, id));
    }

    #[test]
    fn what_is_hidden_stays_clean() {
        let painted = |through| {
            let (mut session, id) = session(cube(1.0).unwrap(), Transform::default());
            let dab = stroke(id, flat_view(through), &[[100.0, 50.0]], RED);
            session.execute(dab).unwrap();
            let mesh = mesh(&session, id);
            let painted = mesh.points().iter().zip(mesh.coats());
            let painted = painted.filter(|(_, coat)| coat[3] > 0);
            painted.map(|(point, _)| point[2]).collect::<Vec<_>>()
        };
        assert_eq!(painted(false), [1.0; 4]);
        assert_eq!(painted(true).len(), 8);
    }

    #[test]
    fn a_sheet_can_be_painted_from_behind() {
        let over = Transform::default()
            .with_degrees([180.0, 0.0, 0.0])
            .unwrap();
        let (mut session, id) = session(sheet(), over);
        let dab = stroke(id, flat_view(false), &[[100.0, 50.0]], RED);
        session.execute(dab).unwrap();
        assert!(mesh(&session, id).coats().contains(&[255, 0, 0, 255]));
        // From the side there is nothing of it to be seen.
        let upright = Transform::default().with_degrees([90.0, 0.0, 0.0]).unwrap();
        let (mut session, id) = super::tests::session(sheet(), upright);
        let dab = stroke(id, flat_view(false), &[[100.0, 50.0]], RED);
        assert_eq!(session.execute(dab), Err(CoreError::NothingChanges));
    }

    #[test]
    fn the_eraser_brings_the_material_back() {
        let (mut session, id) = session(sheet(), Transform::default());
        let clean = Arc::clone(mesh(&session, id));
        let path = [[60.0, 50.0], [140.0, 50.0]];
        session
            .execute(stroke(id, flat_view(false), &path, RED))
            .unwrap();
        let wipe = |path: &[[f64; 2]]| Command::PaintPoints {
            object: id,
            view: flat_view(false),
            path: path.to_vec(),
            radius: 60.0,
            strength: 1.0,
            color: None,
        };
        let command = wipe(&path);
        let json = serde_json::to_string(&command).unwrap();
        assert!(!json.contains("color"));
        assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), command);
        session.execute(command).unwrap();
        assert_eq!(mesh(&session, id), &clean);
        let again = session.execute(wipe(&path));
        assert_eq!(again, Err(CoreError::NothingChanges));
        session.undo().unwrap();
        session.undo().unwrap();
        assert_eq!(mesh(&session, id), &clean);
    }

    #[test]
    fn useless_strokes_change_nothing() {
        let (mut session, id) = session(sheet(), Transform::default());
        let before = session.document().clone();
        let good = stroke(id, flat_view(false), &[[100.0, 50.0]], RED);
        let mut refused = |change: &dyn Fn(&mut Command)| {
            let mut command = good.clone();
            change(&mut command);
            let error = session.execute(command).unwrap_err();
            assert_eq!(session.document(), &before);
            error
        };
        for wrong in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let error = refused(&|command| {
                if let Command::PaintPoints { radius, .. } = command {
                    *radius = wrong;
                }
            });
            assert!(matches!(error, CoreError::ValueOutOfRange { .. }));
        }
        for wrong in [0.0, 1.5, f32::NAN] {
            let error = refused(&|command| {
                if let Command::PaintPoints { strength, .. } = command {
                    *strength = wrong;
                }
            });
            assert!(matches!(error, CoreError::ValueOutOfRange { .. }));
        }
        for (wrong, is_range) in [
            (vec![], true),
            (vec![[1.0; 2]; MAX_TURNS + 1], true),
            (vec![[f64::NAN, 50.0]], false),
            (vec![[1e300, 1e300]], false),
            // It passes the sheet, but nobody can calculate with that.
            (vec![[-1.5e308, 50.0], [1.5e308, 50.0]], false),
            (vec![[-500.0, 50.0]], false),
        ] {
            let error = refused(&|command| {
                if let Command::PaintPoints { path, .. } = command {
                    path.clone_from(&wrong);
                }
            });
            let is_as_wanted = matches!(error, CoreError::ValueOutOfRange { .. }) == is_range;
            assert!(is_as_wanted, "{error}");
        }
        let error = refused(&|command| {
            if let Command::PaintPoints { view, .. } = command {
                view.size = [0.0, 1.0];
            }
        });
        assert_eq!(error, CoreError::NothingChanges);
        let error = refused(&|command| {
            if let Command::PaintPoints { object, .. } = command {
                *object = ObjectId(99);
            }
        });
        assert_eq!(error, CoreError::ObjectNotFound(ObjectId(99)));
    }

    #[test]
    fn linked_copies_are_painted_together() {
        let (mut session, id) = session(sheet(), Transform::default());
        let copy = Command::DuplicateObjects {
            objects: vec![id],
            offset: [20.0, 0.0, 0.0],
            linked: true,
        };
        session.execute(copy).unwrap();
        let other = *session.document().selection().first().unwrap();
        let dab = stroke(id, flat_view(false), &[[100.0, 50.0]], RED);
        session.execute(dab).unwrap();
        assert!(!mesh(&session, other).coats().is_empty());
        assert_eq!(mesh(&session, id), mesh(&session, other));
    }
}
