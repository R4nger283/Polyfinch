//! Points, edges and faces in a drawn outline or under a round brush.

use std::sync::Arc;

use glam::{DVec2, DVec3};

use super::sight::{Own, Shade};
use super::space::{Space, area_normal};
use super::topology::Topology;
use super::{ElementKind, Elements};
use crate::document::Document;
use crate::error::CoreError;
use crate::mesh::MeshData;
use crate::screen::{Area, Screen, ScreenArea, ScreenView, is_in, part_ahead, spot};
use crate::transform::Transform;

impl Document {
    /// The elements of the edited object in an area on the screen. In an outline, as in
    /// `elements_in_box`: points, edges with both ends, and faces whose middle lies in there. A
    /// brush takes what it touches of the points and edges, faces whose middle it touches and
    /// those on which its own middle comes by.
    pub fn elements_in_area(
        &self,
        view: ScreenView,
        area: &ScreenArea,
        kind: ElementKind,
    ) -> Result<Elements, CoreError> {
        Ok(AreaSearch::of(self, view, kind)?.find(area))
    }
}

/// Everything about the edited object as it is seen that `elements_in_area` works out before it
/// looks at the area. A brush asks for many areas in a row, and most of the time goes into this.
pub(crate) struct AreaSearch {
    mesh: Arc<MeshData>,
    transform: Transform,
    view: ScreenView,
    kind: ElementKind,
    /// `None` if the lines of sight do not form a view.
    screen: Option<Screen>,
    points: Vec<Seen>,
    /// Only for edges.
    edges: Vec<[u32; 2]>,
    shade: Shade,
}

/// A point in the world and on the screen.
#[derive(Clone, Copy, Default)]
struct Seen {
    place: DVec3,
    seen: DVec3,
    spot: Option<DVec2>,
}

impl AreaSearch {
    pub fn of(document: &Document, view: ScreenView, kind: ElementKind) -> Result<Self, CoreError> {
        let object = document.object(document.editing()?.object)?;
        let mesh = Arc::clone(document.mesh(object.mesh)?);
        let space = Space::of(object.transform);
        let screen = Screen::of(&view);
        let points = screen.iter().flat_map(|screen| {
            mesh.points().iter().map(|&point| {
                let place = space.to_world(point);
                let seen = screen.seen(place);
                let spot = spot(seen);
                Seen { place, seen, spot }
            })
        });
        let points = points.collect();
        Ok(Self {
            points,
            edges: match kind {
                ElementKind::Edges => Topology::of(&mesh).edges().to_vec(),
                _ => vec![],
            },
            shade: Shade::new(&mesh, space, view.sight),
            transform: object.transform,
            mesh,
            view,
            kind,
            screen,
        })
    }

    /// Whether the geometry is still there and being edited.
    pub fn is_current(&self, document: &Document) -> bool {
        let edited = document.editing().and_then(|it| document.object(it.object));
        let mesh = edited.and_then(|object| document.mesh(object.mesh));
        mesh.is_ok_and(|mesh| Arc::ptr_eq(mesh, &self.mesh))
    }

    /// Whether a new one for this document and view would find the same.
    pub fn fits(&self, document: &Document, view: &ScreenView, kind: ElementKind) -> bool {
        let edited = document.editing().and_then(|it| document.object(it.object));
        let is_there = edited.is_ok_and(|object| object.transform == self.transform);
        is_there && (*view, kind) == (self.view, self.kind) && self.is_current(document)
    }

    /// See `Document::elements_in_area`.
    pub fn find(&self, area: &ScreenArea) -> Elements {
        let (Some(screen), Some(area)) = (&self.screen, Area::of(area)) else {
            return Elements::none(self.kind);
        };
        match self.kind {
            ElementKind::Points => Elements::Points(self.points_in(&area)),
            ElementKind::Edges => Elements::Edges(self.edges_in(&area)),
            ElementKind::Faces => Elements::Faces(self.faces_in(&area, screen)),
        }
    }

    fn point(&self, index: u32) -> Seen {
        self.points.get(index as usize).copied().unwrap_or_default()
    }

    fn points_in(&self, area: &Area) -> Vec<u32> {
        let inside = (0..).zip(&self.points).filter(|(index, point)| {
            point.spot.is_some_and(|spot| area.contains(spot))
                && self
                    .shade
                    .shows(&self.mesh, Own::Points([*index; 2]), point.place)
        });
        inside.map(|(index, _)| index).collect()
    }

    fn edges_in(&self, area: &Area) -> Vec<[u32; 2]> {
        let is_found = |&&ends: &&[u32; 2]| {
            let [a, b] = ends.map(|end| self.point(end));
            let place = match (a.spot, b.spot) {
                (Some(from), Some(to)) if area.is_beside(from.min(to), from.max(to)) => None,
                _ if area.is_brush() => {
                    touched(area, a.seen, b.seen).map(|at| a.place.lerp(b.place, at))
                }
                (Some(from), Some(to)) if area.contains(from) && area.contains(to) => {
                    Some(a.place.midpoint(b.place))
                }
                _ => None,
            };
            place.is_some_and(|place| self.shade.shows(&self.mesh, Own::Points(ends), place))
        };
        self.edges.iter().filter(is_found).copied().collect()
    }

    fn faces_in(&self, area: &Area, screen: &Screen) -> Vec<u32> {
        let stops = area.stops();
        let (mut corners, mut outline) = (vec![], vec![]);
        let mut is_found = |face: u32, around: &[u32]| {
            corners.clear();
            corners.extend(around.iter().map(|&point| self.point(point)));
            outline.clear();
            outline.extend(corners.iter().filter_map(|corner| corner.spot));
            let is_whole = outline.len() == corners.len();
            // The middle appears somewhere between the corners.
            if is_whole && area.is_beside_all(&outline) {
                return false;
            }
            let shows = |place| self.shade.shows(&self.mesh, Own::Face(face), place);
            let sum: DVec3 = corners.iter().map(|corner| corner.place).sum();
            let middle = sum / corners.len() as f64;
            let is_in_area = spot(screen.seen(middle)).is_some_and(|spot| area.contains(spot));
            if is_in_area && shows(middle) {
                return true;
            }
            if !is_whole || stops.is_empty() || !area.meets(&outline) {
                return false;
            }
            let places: Vec<_> = corners.iter().map(|corner| corner.place).collect();
            let normal = area_normal(&places);
            // One place that can be seen is enough.
            stops.iter().any(|&stop| {
                let (origin, way) = screen.line(stop);
                let along = normal.dot(middle - origin) / normal.dot(way);
                is_in(&outline, stop) && along.is_finite() && shows(origin + way * along)
            })
        };
        let faces = (0..).zip(self.mesh.faces());
        let found = faces.filter(|&(face, around)| is_found(face, around));
        found.map(|(face, _)| face).collect()
    }
}

/// How far along an edge in the world the brush comes nearest to it.
fn touched(area: &Area, a: DVec3, b: DVec3) -> Option<f64> {
    let [start, end] = part_ahead(a, b)?;
    let (a, b) = (a.lerp(b, start), a.lerp(b, end));
    // Not quite at its ends: they can be seen of an edge that runs on behind the object.
    let at = area.touched(spot(a)?, spot(b)?)?.clamp(0.02, 0.98);
    // What is farther away looks shorter.
    let at = at * a.x / (at * a.x + (1.0 - at) * b.x);
    Some(start + (end - start) * at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{SelectHow, subdivide};
    use crate::picking::Ray;
    use crate::screen::tests::{brush, deep_view, flat_view, outline};
    use crate::shapes::{Shape, cube, plane_grid};
    use crate::transform::Transform;

    const KINDS: [ElementKind; 3] = [ElementKind::Points, ElementKind::Edges, ElementKind::Faces];

    fn editing(mesh: MeshData, transform: Transform) -> Document {
        let mut document = Document::default();
        let object = document.add_mesh_object("shape.cube", mesh, transform);
        document.start_editing(object, ElementKind::Points).unwrap();
        document
    }

    #[test]
    fn a_rectangle_finds_the_same_elements_as_a_box() {
        let torus = Shape::Torus {
            radius: 1.0,
            tube_radius: 0.4,
            segments: 24,
            tube_segments: 12,
        };
        let transform = Transform {
            scale: [2.0, 1.0, 1.5],
            ..Transform::at([0.2, 0.1, -0.3])
        };
        let transform = transform.with_degrees([20.0, 30.0, 40.0]).unwrap();
        let document = editing(torus.mesh().unwrap(), transform);
        let mut seen = 0;
        for through in [false, true] {
            for view in [flat_view(through), deep_view([3.0, -4.0, 3.0], through)] {
                let screen = Screen::of(&view).unwrap();
                for step in 0..12 {
                    let step = f64::from(step);
                    let (x, y) = (60.0 + step * 4.0, 25.0 + step * 2.0);
                    let corners = [[x, y], [x + 30.0, y], [x + 30.0, y + 20.0], [x, y + 20.0]];
                    let rays = corners.map(|corner| {
                        let (origin, direction) = screen.line(corner.into());
                        Ray {
                            origin: origin.into(),
                            direction: direction.into(),
                        }
                    });
                    for kind in KINDS {
                        let boxed = document.elements_in_box(rays, kind, view.sight);
                        let area = outline(&corners);
                        let drawn = document.elements_in_area(view, &area, kind).unwrap();
                        assert_eq!(boxed.unwrap(), drawn, "{kind:?} {corners:?}");
                        seen += drawn.len();
                    }
                }
            }
        }
        assert!(seen > 1000, "{seen}");
    }

    #[test]
    fn hidden_elements_are_left_out_unless_one_looks_through() {
        let document = editing(cube(1.0).unwrap(), Transform::default());
        let all = outline(&[[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [0.0, 100.0]]);
        let wide = brush(&[[0.0, 50.0], [200.0, 50.0]], 60.0);
        for area in [all, wide] {
            let count = |through| {
                let view = deep_view([3.0, -4.0, 3.0], through);
                KINDS.map(|kind| {
                    let found = document.elements_in_area(view, &area, kind);
                    found.unwrap().len()
                })
            };
            assert_eq!(count(false), [7, 9, 3]);
            assert_eq!(count(true), [8, 12, 6]);
        }
    }

    #[test]
    fn what_lies_exactly_below_is_hidden_from_straight_above() {
        let all = outline(&[[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [0.0, 100.0]]);
        // Where it stands decides how the corners are rounded.
        for place in [[0.0; 3], [0.1, 0.2, 0.3], [-3.7, 1.3, 2.9]] {
            let document = editing(cube(1.0).unwrap(), Transform::at(place));
            let count = |through| {
                KINDS.map(|kind| {
                    let found = document.elements_in_area(flat_view(through), &all, kind);
                    found.unwrap().len()
                })
            };
            assert_eq!(count(false), [4, 4, 1], "{place:?}");
            assert_eq!(count(true), [8, 12, 6], "{place:?}");
        }
    }

    #[test]
    fn what_lies_beside_something_exactly_above_is_seen() {
        // A step: the lower tread ends exactly below the rim of the upper one.
        let points = vec![
            [-1.0, -0.5, 0.0],
            [0.0, -0.5, 0.0],
            [0.0, 0.5, 0.0],
            [-1.0, 0.5, 0.0],
            [0.0, -0.5, 1.0],
            [0.0, 0.5, 1.0],
            [1.0, -0.5, 1.0],
            [1.0, 0.5, 1.0],
        ];
        let corners = vec![0, 1, 2, 3, 2, 1, 4, 5, 4, 6, 7, 5];
        let step = MeshData::new(points, vec![0, 4, 8, 12], corners).unwrap();
        let document = editing(step, Transform::at([0.1, 0.2, 0.3]));
        let all = outline(&[[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [0.0, 100.0]]);
        let found = KINDS.map(|kind| {
            let found = document.elements_in_area(flat_view(false), &all, kind);
            found.unwrap().len()
        });
        // Only the upright face and its two sides are hidden.
        assert_eq!(found, [8, 8, 2]);
    }

    #[test]
    fn a_brush_takes_the_edge_and_the_face_below_it() {
        // One square of 4 m, 40 pixels on the screen, from 80 to 120 and from 30 to 70.
        let document = editing(plane_grid(4.0, 1).unwrap(), Transform::default());
        let count = |path: &[[f64; 2]], radius| {
            let area = brush(path, radius);
            KINDS.map(|kind| {
                let found = document.elements_in_area(flat_view(false), &area, kind);
                found.unwrap().len()
            })
        };
        // Beside the middle of the face, near nothing else.
        assert_eq!(count(&[[90.0, 45.0]], 2.0), [0, 0, 1]);
        // Near the middle of the upper edge, from outside.
        assert_eq!(count(&[[100.0, 27.0]], 4.0), [0, 1, 0]);
        // On a corner.
        assert_eq!(count(&[[79.0, 29.0]], 2.0), [1, 2, 0]);
        // Right across, much farther than the brush is wide.
        assert_eq!(count(&[[0.0, 45.0], [200.0, 45.0]], 1.0), [0, 2, 1]);
        assert_eq!(count(&[[150.0, 45.0]], 5.0), [0, 0, 0]);
    }

    #[test]
    fn an_edge_is_found_where_the_brush_is_and_not_in_its_middle() {
        // A wall hides the middle of a long edge behind it, seen from the front.
        let points = vec![
            [-4.0, 1.0, 0.0],
            [4.0, 1.0, 0.0],
            [0.0, 1.0, 3.0],
            [-1.0, 0.0, -1.0],
            [1.0, 0.0, -1.0],
            [1.0, 0.0, 1.0],
            [-1.0, 0.0, 1.0],
        ];
        let mesh = MeshData::new(points, vec![0, 3, 7], vec![0, 1, 2, 3, 4, 5, 6]).unwrap();
        let document = editing(mesh, Transform::default());
        let view = deep_view([0.0, -10.0, 0.0], false);
        let screen = Screen::of(&view).unwrap();
        let find = |x: f64| {
            let at = spot(screen.seen(DVec3::new(x, 1.0, 0.0))).unwrap();
            let area = brush(&[at.into()], 1.0);
            let found = document.elements_in_area(view, &area, ElementKind::Edges);
            found.unwrap()
        };
        assert_eq!(find(3.0), Elements::Edges(vec![[0, 1]]));
        assert_eq!(find(0.0), Elements::Edges(vec![]));
    }

    #[test]
    fn one_search_answers_for_a_whole_stroke_until_something_changes() {
        let mut document = editing(cube(1.0).unwrap(), Transform::default());
        let view = deep_view([3.0, -4.0, 3.0], false);
        let dabs = [[90.0, 45.0], [100.0, 50.0], [110.0, 60.0]].map(|at| brush(&[at], 8.0));
        for kind in KINDS {
            let search = AreaSearch::of(&document, view, kind).unwrap();
            for dab in &dabs {
                let alone = document.elements_in_area(view, dab, kind).unwrap();
                assert_eq!(search.find(dab), alone, "{kind:?}");
            }
        }

        let search = AreaSearch::of(&document, view, ElementKind::Faces).unwrap();
        assert!(search.fits(&document, &view, ElementKind::Faces));
        assert!(!search.fits(&document, &view, ElementKind::Edges));
        let through = deep_view([3.0, -4.0, 3.0], true);
        assert!(!search.fits(&document, &through, ElementKind::Faces));
        // Selecting changes nothing that is seen; another shape does.
        let all = Elements::Faces(vec![0, 1]);
        document.select_elements(all, SelectHow::Replace).unwrap();
        assert!(search.fits(&document, &view, ElementKind::Faces));
        document.edit_mesh(|work| subdivide(work, 1)).unwrap();
        assert!(!search.fits(&document, &view, ElementKind::Faces));
        document.set_edit(None);
        assert!(!search.fits(&document, &view, ElementKind::Faces));
    }

    #[test]
    fn a_hundred_thousand_triangles_take_no_time_to_speak_of() {
        let document = editing(plane_grid(8.0, 224).unwrap(), Transform::default());
        let star = (0..2000).map(|index| {
            let turn = f64::from(index) / 2000.0 * std::f64::consts::TAU;
            let radius = if index % 2 == 0 { 38.0 } else { 20.0 };
            [100.0 + radius * turn.cos(), 50.0 + radius * turn.sin()]
        });
        let star = outline(&star.collect::<Vec<_>>());
        let start = std::time::Instant::now();
        for kind in KINDS {
            let found = document.elements_in_area(flat_view(false), &star, kind);
            assert!(found.unwrap().len() > 10_000);
        }
        let dab = brush(&[[90.0, 50.0], [95.0, 52.0]], 5.0);
        for kind in KINDS {
            let found = document.elements_in_area(flat_view(false), &dab, kind);
            assert!(found.unwrap().len() > 100);
        }
        // Far above the real time, also without optimisation on a busy computer.
        println!("{:?}", start.elapsed());
        assert!(start.elapsed().as_secs() < 120, "{:?}", start.elapsed());
    }

    #[test]
    fn without_editing_there_are_no_elements() {
        let mut document = editing(cube(1.0).unwrap(), Transform::default());
        let area = brush(&[], 1.0);
        let find = |document: &Document| {
            document.elements_in_area(flat_view(true), &area, ElementKind::Faces)
        };
        assert_eq!(find(&document), Ok(Elements::Faces(vec![])));
        document.set_edit(None);
        assert_eq!(find(&document), Err(CoreError::NotEditing));
    }
}
