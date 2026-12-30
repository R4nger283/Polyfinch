//! Pictures without a window and without a graphics card. They are made for judging a model, not
//! for showing it off: every object that is not painted has its own colour, edges are drawn, and a grid of known
//! size lies behind everything.

use std::collections::BTreeSet;
use std::f64::consts::{FRAC_PI_2, PI};

use glam::{DVec3, Quat, Vec3};
use polyfinch_core::{Bounds, Color, CoreError, Document, MaterialLook, ObjectId, Palette, Role};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::png;

/// Each pixel is the average of this many in both directions, for smooth edges.
const FINER: usize = 2;
/// The same as in the window (`src/viewport/camera.ts`).
const HALF_FIELD_OF_VIEW: f64 = 20.0 * PI / 180.0;
/// Empty space around the model.
const MARGIN: f64 = 1.12;
/// Neighbouring faces with more than about 30 degrees between them get a line.
const SAME_DIRECTION: f32 = 0.86;

const BACKGROUND: Vec3 = Vec3::new(240.0, 242.0, 240.0);
const GRID: Vec3 = Vec3::new(205.0, 212.0, 208.0);
const X_AXIS: Vec3 = Vec3::new(214.0, 70.0, 60.0);
const Y_AXIS: Vec3 = Vec3::new(96.0, 150.0, 40.0);
const GROUND: Vec3 = Vec3::new(120.0, 130.0, 125.0);
const INSIDE: Vec3 = Vec3::new(255.0, 0.0, 200.0);
const CLAY: Vec3 = Vec3::new(222.0, 212.0, 196.0);

const COLORS: [(&str, Vec3); 12] = [
    ("red", Vec3::new(214.0, 84.0, 74.0)),
    ("blue", Vec3::new(80.0, 128.0, 206.0)),
    ("green", Vec3::new(104.0, 170.0, 92.0)),
    ("orange", Vec3::new(236.0, 150.0, 60.0)),
    ("purple", Vec3::new(146.0, 108.0, 196.0)),
    ("yellow", Vec3::new(232.0, 204.0, 80.0)),
    ("teal", Vec3::new(64.0, 160.0, 158.0)),
    ("brown", Vec3::new(146.0, 104.0, 72.0)),
    ("light blue", Vec3::new(140.0, 196.0, 230.0)),
    ("grey", Vec3::new(150.0, 156.0, 160.0)),
    ("olive", Vec3::new(132.0, 138.0, 60.0)),
    ("navy", Vec3::new(60.0, 76.0, 130.0)),
];

/// From where the model is seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum View {
    /// From the front right, a little from above.
    Perspective,
    /// From the opposite corner.
    PerspectiveBack,
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
}

impl View {
    pub const ALL: [Self; 8] = [
        Self::Perspective,
        Self::PerspectiveBack,
        Self::Front,
        Self::Back,
        Self::Left,
        Self::Right,
        Self::Top,
        Self::Bottom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Perspective => "perspective",
            Self::PerspectiveBack => "perspectiveBack",
            Self::Front => "front",
            Self::Back => "back",
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|view| view.name() == name)
    }

    /// Yaw and pitch as in `src/viewport/types.ts`.
    fn angles(self) -> (f64, f64) {
        match self {
            Self::Perspective => (0.6, 0.5),
            Self::PerspectiveBack => (0.6 + PI, 0.5),
            Self::Front => (0.0, 0.0),
            Self::Back => (PI, 0.0),
            Self::Left => (-FRAC_PI_2, 0.0),
            Self::Right => (FRAC_PI_2, 0.0),
            Self::Top => (0.0, FRAC_PI_2),
            Self::Bottom => (0.0, -FRAC_PI_2),
        }
    }

    fn is_flat(self) -> bool {
        !matches!(self, Self::Perspective | Self::PerspectiveBack)
    }

    fn directions(self) -> &'static str {
        match self {
            Self::Perspective => "seen from the front right and above",
            Self::PerspectiveBack => "seen from the back left and above",
            Self::Front => "right is +X, up is +Z",
            Self::Back => "right is -X, up is +Z",
            Self::Left => "right is -Y, up is +Z",
            Self::Right => "right is +Y, up is +Z",
            Self::Top => "right is +X, up is +Y",
            Self::Bottom => "right is +X, up is -Y",
        }
    }
}

pub struct Picture {
    pub view: View,
    pub png: Vec<u8>,
    /// What is seen from where, and how large one square of the grid is.
    pub caption: String,
}

/// What the pictures of one scene have in common.
pub struct Studio {
    triangles: Vec<Triangle>,
    bounds: Bounds,
    /// The name of the colour of each object.
    pub colors: Vec<(ObjectId, &'static str)>,
}

struct Triangle {
    corners: [DVec3; 3],
    /// Of the whole face, so that bent faces show no lines.
    normal: Vec3,
    color: Vec3,
    /// From 1.
    object: u32,
}

impl Studio {
    /// `None` when there is nothing to see. Hidden objects are left out unless they are asked for.
    pub fn new(
        document: &Document,
        wanted: Option<&BTreeSet<ObjectId>>,
        is_colorful: bool,
    ) -> Result<Option<Self>, CoreError> {
        let mut triangles = Vec::new();
        let mut colors = Vec::new();
        let mut all: Option<Bounds> = None;
        for (id, role) in document.roles() {
            let object = document.object(id)?;
            // Nothing here can decode a reference picture, and a blank card would hide things.
            // And what is at work in others would fill the holes that it makes.
            let is_shown = object.visible && role != Role::Tool;
            let is_wanted =
                object.image.is_none() && wanted.map_or(is_shown, |wanted| wanted.contains(&id));
            let Some(bounds) = document.exact_bounds(id)?.filter(|_| is_wanted) else {
                continue;
            };
            all = Some(all.map_or(bounds, |all| all.joined(bounds)));
            let (name, color) = COLORS[colors.len() % COLORS.len()];
            colors.push((id, name));
            let plain = if is_colorful { color } else { CLAY };
            let palette = document.palette_of(id)?;

            let shape = document.evaluated(id)?;
            let slots = 0..shape.mesh.slot_count() as u16;
            let paints = slots.map(|slot| Paint::of(document, palette, slot, plain));
            let paints: Vec<_> = paints.collect::<Result<_, _>>()?;
            let buffers = document.render_buffers(shape.id)?;
            let transform = object.transform;
            let rotation = Quat::from_array(transform.rotation);
            let read = |values: &[f32], vertex: u32| -> Option<[f32; 3]> {
                let start = vertex as usize * 3;
                values.get(start..start + 3)?.try_into().ok()
            };
            let triangles_of = buffers.indices.as_chunks::<3>().0.iter();
            for (&[a, b, c], &face) in triangles_of.zip(&buffers.triangle_faces) {
                let place = |vertex| {
                    let point = transform.apply(read(&buffers.positions, vertex)?);
                    Some(DVec3::from(point.map(f64::from)))
                };
                let normal = read(&buffers.normals, a).unwrap_or([0.0, 0.0, 1.0]);
                // The number of a vertex is that of its corner.
                let point = |vertex: u32| shape.mesh.corners().get(vertex as usize).copied();
                let points = [a, b, c].map(|vertex| point(vertex).unwrap_or(0));
                let paint = paints.get(usize::from(shape.mesh.slot(face as usize)));
                let color = paint.map(|paint| {
                    let below = shape.mesh.color_between(points, paint.below);
                    paint.seen(below)
                });
                let (Some(a), Some(b), Some(c)) = (place(a), place(b), place(c)) else {
                    continue;
                };
                let normal = rotation * (Vec3::from(normal) / Vec3::from(transform.scale));
                triangles.push(Triangle {
                    corners: [a, b, c],
                    normal: normal.normalize_or(Vec3::Z),
                    color: color.unwrap_or(plain),
                    object: colors.len() as u32,
                });
            }
        }
        Ok(all.map(|bounds| Self {
            triangles,
            bounds,
            colors,
        }))
    }

    pub fn picture(&self, view: View, width: u32, height: u32) -> Picture {
        let camera = Camera::around(&self.bounds, view, width, height);
        let mut canvas = Canvas::new(width as usize * FINER, height as usize * FINER);
        for triangle in &self.triangles {
            canvas.draw(triangle, &camera);
        }
        let square = camera.square();
        let pixels = canvas.finish(&camera, square);

        let mut caption = format!("{}: {}.", view.name(), view.directions());
        let length = |metres: f64| crate::summary::tidy(metres as f32);
        if let Lens::Flat { pixel } = camera.lens {
            let across = |pixels: u32| length(pixel * f64::from(pixels) * FINER as f64);
            caption += &format!(
                " The picture is {} m wide and {} m high, one square is {} m.",
                across(width),
                across(height),
                length(square)
            );
        } else {
            caption += &format!(" One square on the ground is {} m.", length(square));
        }
        if canvas.shows_inside() {
            caption += " Bright pink is the inside of a face: it is turned the wrong way round, \
                        or the object is open.";
        }
        Picture {
            view,
            png: png::encode(width, height, &pixels),
            caption,
        }
    }
}

enum Lens {
    Perspective {
        /// From the eye to the centre.
        distance: f64,
        /// Pixels for something that is as wide as it is far away.
        focal: f64,
    },
    Flat {
        /// Metres.
        pixel: f64,
    },
}

struct Camera {
    center: DVec3,
    right: DVec3,
    up: DVec3,
    /// Towards the viewer.
    back: DVec3,
    /// In fine pixels.
    middle: [f64; 2],
    lens: Lens,
}

/// Where a point is in the picture. `near` grows towards the viewer and changes evenly along a
/// straight line in the picture.
#[derive(Clone, Copy)]
struct Spot {
    x: f64,
    y: f64,
    near: f64,
}

impl Camera {
    /// So that everything fits.
    fn around(bounds: &Bounds, view: View, width: u32, height: u32) -> Self {
        let (yaw, pitch) = view.angles();
        let ((sin_yaw, cos_yaw), (sin_pitch, cos_pitch)) = (yaw.sin_cos(), pitch.sin_cos());
        let right = DVec3::new(cos_yaw, sin_yaw, 0.0);
        let up = DVec3::new(-sin_yaw * sin_pitch, cos_yaw * sin_pitch, cos_pitch);
        let back = DVec3::new(sin_yaw * cos_pitch, -cos_yaw * cos_pitch, sin_pitch);

        let [min, max] = [bounds.min, bounds.max].map(|corner| DVec3::from(corner.map(f64::from)));
        let center = (min + max) / 2.0;
        let half = (max - min) / 2.0;
        let corners = (0..8).map(|corner| {
            let side = |bit: u8| if corner & bit == 0 { -1.0 } else { 1.0 };
            half * DVec3::new(side(1), side(2), side(4))
        });
        let radius = half.length().max(1e-6);
        let [width, height] = [width, height].map(|side| f64::from(side) * FINER as f64);
        let lens = if view.is_flat() {
            let needed = corners.map(|corner| {
                let across = right.dot(corner).abs() / width;
                across.max(up.dot(corner).abs() / height)
            });
            let needed = needed.fold(radius / width * 0.05, f64::max);
            Lens::Flat {
                pixel: needed * 2.0 * MARGIN,
            }
        } else {
            let tangent = HALF_FIELD_OF_VIEW.tan();
            let needed = corners.map(|corner| {
                let across = right.dot(corner).abs() / (tangent * width / height);
                across.max(up.dot(corner).abs() / tangent) + back.dot(corner)
            });
            let needed = needed.fold(radius * 1.1, f64::max);
            Lens::Perspective {
                distance: needed * MARGIN,
                focal: height / 2.0 / tangent,
            }
        };
        Self {
            center,
            right,
            up,
            back,
            middle: [width / 2.0, height / 2.0],
            lens,
        }
    }

    fn project(&self, point: DVec3) -> Spot {
        let point = point - self.center;
        let [x, y, back] = [self.right, self.up, self.back].map(|axis| axis.dot(point));
        let (scale, near) = match self.lens {
            Lens::Perspective { distance, focal } => {
                let depth = (distance - back).max(1e-9);
                (focal / depth, 1.0 / depth)
            }
            Lens::Flat { pixel } => (1.0 / pixel, back),
        };
        Spot {
            x: self.middle[0] + x * scale,
            y: self.middle[1] - y * scale,
            near,
        }
    }

    /// Two coordinates on the grid behind a pixel, and how near it is there.
    fn grid(&self, x: f64, y: f64) -> Option<([f64; 2], f64)> {
        let (x, y) = (x - self.middle[0], self.middle[1] - y);
        match self.lens {
            Lens::Perspective { distance, focal } => {
                let eye = self.center + self.back * distance;
                let line = self.right * (x / focal) + self.up * (y / focal) - self.back;
                let depth = -eye.z / line.z;
                let ground = eye + line * depth;
                // Far away the lines would only flicker.
                let is_seen = depth > 0.0 && depth < distance * 6.0;
                is_seen.then_some(([ground.x, ground.y], 1.0 / depth))
            }
            Lens::Flat { pixel } => {
                let point = self.center + self.right * (x * pixel) + self.up * (y * pixel);
                // Behind everything, so that it also covers nothing when seen from below.
                let near = f64::NEG_INFINITY;
                if self.back.z.abs() > 0.5 {
                    return Some(([point.x, point.y], near));
                }
                // From the side the ground is only a line, so the grid stands upright.
                let across = if self.right.x.abs() > 0.5 {
                    point.x
                } else {
                    point.y
                };
                Some(([across, point.z], near))
            }
        }
    }

    /// The side of a square of the grid in metres: 1, 2 or 5 times a power of ten.
    fn square(&self) -> f64 {
        let across = match self.lens {
            Lens::Perspective { distance, focal } => self.middle[0] * 2.0 / focal * distance,
            Lens::Flat { pixel } => self.middle[0] * 2.0 * pixel,
        };
        let wanted = across / 14.0;
        let power = 10_f64.powf(wanted.log10().floor());
        let steps = [1.0, 2.0, 5.0, 10.0].into_iter();
        let fits = steps.map(|step| step * power).find(|side| *side >= wanted);
        fits.unwrap_or(power)
    }

    fn is_from_the_side(&self) -> bool {
        matches!(self.lens, Lens::Flat { .. }) && self.back.z.abs() < 0.5
    }

    /// From a point towards the viewer.
    fn to_eye(&self, point: DVec3) -> DVec3 {
        match self.lens {
            Lens::Perspective { distance, .. } => self.center + self.back * distance - point,
            Lens::Flat { .. } => self.back,
        }
    }
}

#[derive(Clone, Copy)]
struct Pixel {
    near: f64,
    normal: Vec3,
    color: Vec3,
    /// 0 is the background.
    object: u32,
    /// The side of a face that should not be seen.
    is_inside: bool,
}

struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<Pixel>,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Self {
        let empty = Pixel {
            near: f64::NEG_INFINITY,
            normal: Vec3::ZERO,
            color: BACKGROUND,
            object: 0,
            is_inside: false,
        };
        Self {
            width,
            height,
            pixels: vec![empty; width * height],
        }
    }

    fn draw(&mut self, triangle: &Triangle, camera: &Camera) {
        let [a, b, c] = triangle.corners.map(|corner| camera.project(corner));
        let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        if area == 0.0 || !area.is_finite() {
            return;
        }
        let is_inside = {
            let to_eye = camera.to_eye(triangle.corners[0]).as_vec3();
            triangle.normal.dot(to_eye.normalize_or_zero()) < -1e-4
        };
        let normal = if is_inside {
            -triangle.normal
        } else {
            triangle.normal
        };
        let light = (camera.back * 0.6 + camera.up * 0.55 - camera.right * 0.4).as_vec3();
        let brightness = 0.58 + 0.42 * normal.dot(light.normalize()).max(0.0);
        let color = if is_inside { INSIDE } else { triangle.color } * brightness;

        // Pixels whose centre can lie inside.
        let range = |values: [f64; 3], end: usize| {
            let low = values.into_iter().fold(f64::INFINITY, f64::min);
            let high = values.into_iter().fold(f64::NEG_INFINITY, f64::max);
            let first = (low - 0.5).ceil().clamp(0.0, end as f64) as usize;
            let last = ((high - 0.5).floor() + 1.0).clamp(0.0, end as f64) as usize;
            first..last
        };
        let columns = range([a.x, b.x, c.x], self.width);
        for y in range([a.y, b.y, c.y], self.height) {
            let start = y * self.width;
            let row = self
                .pixels
                .get_mut(start + columns.start..start + columns.end);
            for (x, pixel) in columns.clone().zip(row.into_iter().flatten()) {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                // How much each corner counts here.
                let share =
                    |p: Spot, q: Spot| ((q.x - p.x) * (py - p.y) - (q.y - p.y) * (px - p.x)) / area;
                let (of_a, of_b, of_c) = (share(b, c), share(c, a), share(a, b));
                if of_a < 0.0 || of_b < 0.0 || of_c < 0.0 {
                    continue;
                }
                let near = of_a * a.near + of_b * b.near + of_c * c.near;
                if near > pixel.near {
                    *pixel = Pixel {
                        near,
                        normal,
                        color,
                        object: triangle.object,
                        is_inside,
                    };
                }
            }
        }
    }

    /// Single pixels can be from the rim of a round object.
    fn shows_inside(&self) -> bool {
        let inside = self.pixels.iter().filter(|pixel| pixel.is_inside);
        inside.count() > 12
    }

    /// Adds the grid and the edges and gives the bytes of the picture.
    fn finish(&self, camera: &Camera, square: f64) -> Vec<u8> {
        let mut fine = vec![Vec3::ZERO; self.pixels.len()];
        for (index, (pixel, color)) in self.pixels.iter().zip(&mut fine).enumerate() {
            let (x, y) = (index % self.width, index / self.width);
            *color = pixel.color;
            if let Some(line) = grid_line(camera, square, x as f64 + 0.5, y as f64 + 0.5)
                && line.near >= pixel.near
            {
                *color = line.color;
            }
            let right = (x + 1 < self.width).then_some(index + 1);
            let below = Some(index + self.width);
            let neighbours = [right, below].into_iter().flatten();
            let mut neighbours = neighbours.filter_map(|at| self.pixels.get(at));
            let is_edge = |other: &Pixel| {
                other.object != pixel.object
                    || (pixel.object > 0 && other.normal.dot(pixel.normal) < SAME_DIRECTION)
            };
            if neighbours.any(is_edge) {
                *color = Vec3::splat(45.0);
            }
        }

        let (width, height) = (self.width / FINER, self.height / FINER);
        let mut bytes = Vec::with_capacity(width * height * 3);
        for y in 0..height {
            for x in 0..width {
                let mut sum = Vec3::ZERO;
                for part in 0..FINER * FINER {
                    let (dx, dy) = (part % FINER, part / FINER);
                    let at = (y * FINER + dy) * self.width + x * FINER + dx;
                    sum += fine.get(at).copied().unwrap_or_default();
                }
                let color = sum / (FINER * FINER) as f32;
                bytes.extend(
                    color
                        .to_array()
                        .map(|value| value.round().clamp(0.0, 255.0) as u8),
                );
            }
        }
        bytes
    }
}

struct GridLine {
    near: f64,
    color: Vec3,
}

/// The line of the grid that goes through this pixel, if any.
fn grid_line(camera: &Camera, square: f64, x: f64, y: f64) -> Option<GridLine> {
    let (here, near) = camera.grid(x, y)?;
    let (aside, _) = camera.grid(x + 1.0, y)?;
    let (below, _) = camera.grid(x, y + 1.0)?;
    let mut found = None;
    for axis in 0..2 {
        // How much the coordinate changes from pixel to pixel.
        let step = (aside[axis] - here[axis]).abs() + (below[axis] - here[axis]).abs();
        let to_line = |side: f64| (here[axis] - (here[axis] / side).round() * side).abs();
        if here[axis].abs() < step {
            // Along this line the coordinate is 0, so it is the other axis.
            let color = match (axis, camera.is_from_the_side()) {
                (0, false) => Y_AXIS,
                (1, false) => X_AXIS,
                (1, true) => GROUND,
                _ => GRID,
            };
            return Some(GridLine { near, color });
        }
        if step < square / 4.0 && to_line(square) < step * 0.6 {
            found = Some(GridLine { near, color: GRID });
        }
    }
    found
}

/// What the faces of a slot look like.
struct Paint {
    /// The colour of the material, which paint may cover.
    below: Color,
    /// That of the picture on it, seen from far away. It darkens the paint too.
    tone: Color,
}

impl Paint {
    /// `plain` is for what has no material.
    fn of(
        document: &Document,
        palette: &Palette,
        slot: u16,
        plain: Vec3,
    ) -> Result<Self, CoreError> {
        const WHITE: Color = Color([255; 3]);
        let Some(material) = palette.material(slot) else {
            return Ok(Self {
                below: Color(plain.to_array().map(|part| part as u8)),
                tone: WHITE,
            });
        };
        let look = document.material(material)?.look;
        Ok(Self {
            below: look.color,
            tone: document.tone_of(&MaterialLook {
                color: WHITE,
                ..look
            }),
        })
    }

    fn seen(&self, color: Color) -> Vec3 {
        let part = |way: usize| u16::from(color.0[way]) * u16::from(self.tone.0[way]) / 255;
        Vec3::from([0, 1, 2].map(|way| f32::from(part(way))))
    }
}

#[cfg(test)]
mod tests {
    use polyfinch_core::{Command, Session, command_examples};

    use super::*;

    fn document(steps: &[serde_json::Value]) -> Document {
        let mut session = Session::new(Document::default());
        for step in steps {
            let command: Command = serde_json::from_value(step.clone()).unwrap();
            session.execute(command).unwrap();
        }
        session.document().clone()
    }

    fn cube(position: [f32; 3]) -> serde_json::Value {
        serde_json::json!({ "name": "object.add",
            "params": { "shape": { "kind": "cube", "size": 1 }, "position": position } })
    }

    /// The colour in the middle of a part of the picture, by its place from 0 to 1.
    fn color_at(document: &Document, view: View, [x, y]: [f64; 2]) -> Vec3 {
        let studio = Studio::new(document, None, true).unwrap().unwrap();
        let camera = Camera::around(&studio.bounds, view, 80, 60);
        let mut canvas = Canvas::new(80 * FINER, 60 * FINER);
        for triangle in &studio.triangles {
            canvas.draw(triangle, &camera);
        }
        let pixels = canvas.finish(&camera, camera.square());
        let at = ((y * 60.0) as usize * 80 + (x * 80.0) as usize) * 3;
        Vec3::new(
            pixels[at].into(),
            pixels[at + 1].into(),
            pixels[at + 2].into(),
        )
    }

    /// Whether it is this colour, brighter or darker.
    fn is_shade_of(color: Vec3, name: &str) -> bool {
        let (_, wanted) = COLORS
            .into_iter()
            .find(|(known, _)| *known == name)
            .unwrap();
        color.normalize().dot(wanted.normalize()) > 0.999
    }

    #[test]
    fn every_side_shows_what_is_there() {
        // Red stands left, front and low; blue right, back and high.
        let scene = document(&[cube([-1.0, -2.0, 0.0]), cube([1.0, 2.0, 1.5])]);
        for (view, red, blue) in [
            (View::Front, [0.3, 0.7], [0.7, 0.3]),
            (View::Back, [0.7, 0.7], [0.3, 0.3]),
            (View::Right, [0.2, 0.7], [0.8, 0.3]),
            (View::Left, [0.8, 0.7], [0.2, 0.3]),
            (View::Top, [0.38, 0.85], [0.62, 0.15]),
            (View::Bottom, [0.38, 0.15], [0.62, 0.85]),
        ] {
            let color = color_at(&scene, view, red);
            assert!(is_shade_of(color, "red"), "{view:?}: {color}");
            let color = color_at(&scene, view, blue);
            assert!(is_shade_of(color, "blue"), "{view:?}: {color}");
        }
    }

    #[test]
    fn what_is_nearer_covers_what_is_behind() {
        // The nearer one is drawn first and then last.
        for order in [[-3.0, 3.0], [3.0, -3.0]] {
            let scene = document(&order.map(|y| cube([0.0, y, 0.0])));
            let nearer = if order[0] < order[1] { "red" } else { "blue" };
            for view in [View::Front, View::Perspective] {
                let place = if view == View::Front {
                    [0.5, 0.5]
                } else {
                    [0.3, 0.65]
                };
                let color = color_at(&scene, view, place);
                assert!(is_shade_of(color, nearer), "{view:?}: {color}");
            }
        }
    }

    #[test]
    fn the_picture_is_a_png_with_a_caption_that_gives_the_scale() {
        let (document, _) = command_examples().unwrap();
        let studio = Studio::new(&document, None, true).unwrap().unwrap();
        assert_eq!(studio.colors.len(), 5);
        let picture = studio.picture(View::Front, 320, 240);
        assert!(picture.png.starts_with(b"\x89PNG\r\n\x1a\n"));
        // 13 m plus the margin.
        assert!(
            picture.caption.contains("14.56 m high"),
            "{}",
            picture.caption
        );
        assert!(
            picture.caption.contains("one square is 2 m"),
            "{}",
            picture.caption
        );
        assert!(!picture.caption.contains("pink"));
    }

    #[test]
    fn paint_covers_what_is_below() {
        let mut steps = vec![cube([0.0; 3])];
        let id = document(&steps).roles().into_keys().next().unwrap();
        // Straight at the front, and so wide that it reaches every corner of it.
        let corner =
            |x: i32, z: i32| serde_json::json!({ "origin": [x, -9, z], "direction": [0, 1, 0] });
        let corners = [corner(-2, 2), corner(2, 2), corner(2, -2), corner(-2, -2)];
        steps.push(serde_json::json!({ "name": "object.paint", "params": {
            "object": id,
            "view": { "corners": corners, "size": [40, 40], "sight":
                { "eye": null, "direction": [0, 1, 0], "through": true } },
            "path": [[20, 20]], "radius": 400, "strength": 1, "color": "#0000ff",
        } }));
        let color = color_at(&document(&steps), View::Front, [0.5, 0.5]);
        assert!(color.z > 100.0 && color.x < 60.0, "{color}");
    }

    #[test]
    fn painted_faces_have_their_own_colour() {
        let step = |name: &str, params| serde_json::json!({ "name": name, "params": params });
        let blue = serde_json::json!({ "look": { "color": "#0000ff" } });
        let is_blue = |color: Vec3| color.z > 100.0 && color.x < 1.0 && color.y < 1.0;
        let cubes = [cube([-1.0, 0.0, 0.0]), cube([1.0, 0.0, 0.0])];
        let ids: Vec<_> = document(&cubes).roles().into_keys().collect();
        let [left, right] = ids[..] else {
            panic!("expected two cubes")
        };
        let on_right = |paint| serde_json::json!({ "objects": [right], "paint": paint });

        let mut steps = cubes.to_vec();
        steps.push(step("object.setMaterial", on_right(blue.clone())));
        let painted = document(&steps);
        let red = color_at(&painted, View::Front, [0.3, 0.5]);
        assert!(is_shade_of(red, "red"), "{red}");
        assert!(is_blue(color_at(&painted, View::Front, [0.7, 0.5])));

        steps.push(step("object.setMaterial", on_right("plain".into())));
        steps.push(step(
            "object.delete",
            serde_json::json!({ "objects": [left] }),
        ));
        steps.push(step(
            "edit.start",
            serde_json::json!({ "object": right, "kind": "faces" }),
        ));
        steps.push(step(
            "edit.select",
            serde_json::json!({ "elements": { "faces": [0] } }),
        ));
        steps.push(step(
            "mesh.setMaterial",
            serde_json::json!({ "paint": blue }),
        ));
        let one_face = document(&steps);
        let sides = View::ALL.into_iter().filter(|view| view.is_flat());
        let seen = sides.map(|view| color_at(&one_face, view, [0.5, 0.5]));
        let (painted, plain): (Vec<_>, Vec<_>) = seen.partition(|color| is_blue(*color));
        assert_eq!(painted.len(), 1);
        assert!(plain.iter().all(|color| is_shade_of(*color, "red")));
    }

    #[test]
    fn faces_the_wrong_way_round_are_noticed() {
        let scene = document(&[serde_json::json!({ "name": "object.import", "params": {
            "meshes": [{ "points": [[0, 0, 0], [1, 0, 0], [0, 1, 0]], "faces": [[0, 2, 1]] }],
            "objects": [{ "name": "", "mesh": 0, "transform":
                { "position": [0, 0, 0], "rotation": [0, 0, 0, 1], "scale": [1, 1, 1] } }],
        } })]);
        let studio = Studio::new(&scene, None, true).unwrap().unwrap();
        let caption = |view| studio.picture(view, 64, 64).caption;
        assert!(caption(View::Top).contains("pink"));
        assert!(!caption(View::Bottom).contains("pink"));
    }

    #[test]
    fn nothing_gives_no_picture() {
        let empty = Document::default();
        assert!(Studio::new(&empty, None, true).unwrap().is_none());
    }
}
