//! Ready-made shapes. Their origin is the centre of the base, so they rest on the ground (z = 0).

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};
use std::ops::RangeInclusive;

use glam::Vec3;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::error::CoreError;
use crate::mesh::MeshData;

mod gear;
mod thread;

/// Allowed edge length in metres: a thousandth of a millimetre to a thousand kilometres.
pub const SIZE_RANGE: RangeInclusive<f32> = 1e-6..=1e6;

/// 1024 x 1024 quads are about two million triangles and 150 MB of buffers. More could exhaust
/// WASM memory, and a failed allocation ends the whole session instead of returning an error.
pub const MAX_SEGMENTS: u32 = 1024;

#[derive(Debug, Clone, PartialEq, Error)]
pub enum ShapeError {
    #[error("size {size} is outside {min}..={max} metres")]
    SizeOutOfRange { size: f32, min: f32, max: f32 },
    #[error("{segments} segments is outside {min}..={max}")]
    SegmentsOutOfRange { segments: u32, min: u32, max: u32 },
}

/// Limit for round shapes: beyond it nobody sees a difference, but everything gets slower.
pub const MAX_ROUND_SEGMENTS: u32 = 512;

/// 20 480 triangles.
pub const MAX_SUBDIVISIONS: u32 = 6;

pub const MAX_STAR_POINTS: u32 = 64;

/// A ready-made shape. Lengths are in metres, from 0.000001 to 1 000 000.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Shape {
    Cube {
        /// Length of every edge.
        size: f32,
    },
    /// A flat square that faces up.
    Plane {
        /// Length of every edge.
        size: f32,
        /// Along each edge, 1 to 1024.
        segments: u32,
    },
    Sphere {
        radius: f32,
        /// Around the vertical axis, 3 to 512.
        segments: u32,
        /// From bottom to top, 2 to 512.
        rings: u32,
    },
    /// A sphere of equal triangles, without the crowded poles of `Sphere`.
    Icosphere {
        radius: f32,
        /// 1 to 6. 1 is the plain icosahedron; each further step makes four triangles out of one.
        subdivisions: u32,
    },
    Cylinder {
        radius: f32,
        height: f32,
        /// Around the vertical axis, 3 to 512.
        segments: u32,
    },
    Cone {
        /// Of the base.
        radius: f32,
        height: f32,
        /// Around the vertical axis, 3 to 512.
        segments: u32,
    },
    /// A ring lying on the ground.
    Torus {
        /// From the centre to the middle of the tube.
        radius: f32,
        /// Half the thickness of the tube, less than `radius`.
        tube_radius: f32,
        /// Around the vertical axis, 3 to 512.
        segments: u32,
        /// Around the tube, 3 to 512.
        tube_segments: u32,
    },
    /// Lies on the ground; one of its tips looks along +y.
    Star {
        /// From the centre to a tip.
        radius: f32,
        /// From the centre to a corner between two tips, at most `radius`.
        inner_radius: f32,
        height: f32,
        /// Number of tips, 3 to 64.
        points: u32,
    },
    /// A gear lying on the ground. Two with the same `toothSize` turn each other when their
    /// centres are `toothSize` * (teeth of both together) / 2 apart. Beside each other along x
    /// they fit as they are if the one at the larger x has an even number of teeth.
    Gear {
        /// The module. From the centre to a tip it is `toothSize` * (`teeth` / 2 + 1).
        tooth_size: f32,
        /// 6 to 200.
        teeth: u32,
        height: f32,
        /// Of the hole for an axle; 0 for none.
        hole_radius: f32,
    },
    /// A screw standing on its six-sided head. It fits a `nut` with the same `pitch` whose
    /// `screwRadius` is this `radius`.
    Screw {
        /// Of the thread, from the outside. The head is 1.6 times as wide.
        radius: f32,
        /// Of the thread. The head below it is 1.25 * `radius` high.
        length: f32,
        /// How far one turn moves it, at most `radius` and half of `length`.
        pitch: f32,
    },
    /// A six-sided nut lying on the ground.
    Nut {
        /// Of the screw that goes in. The nut itself is 1.6 times as wide.
        screw_radius: f32,
        height: f32,
        /// The same as that of the screw, at most half of `height`.
        pitch: f32,
        /// Room between both threads, at most 0.15 * `pitch`. Most 3D printers need 0.0003.
        gap: f32,
    },
}

impl Shape {
    pub fn name_key(&self) -> &'static str {
        match self {
            Self::Cube { .. } => "shape.cube",
            Self::Plane { .. } => "shape.plane",
            Self::Sphere { .. } => "shape.sphere",
            Self::Icosphere { .. } => "shape.icosphere",
            Self::Cylinder { .. } => "shape.cylinder",
            Self::Cone { .. } => "shape.cone",
            Self::Torus { .. } => "shape.torus",
            Self::Star { .. } => "shape.star",
            Self::Gear { .. } => "shape.gear",
            Self::Screw { .. } => "shape.screw",
            Self::Nut { .. } => "shape.nut",
        }
    }

    pub fn mesh(&self) -> Result<MeshData, CoreError> {
        match *self {
            Self::Cube { size } => cube(size),
            Self::Plane { size, segments } => plane_grid(size, segments),
            Self::Sphere {
                radius,
                segments,
                rings,
            } => sphere(radius, segments, rings),
            Self::Icosphere {
                radius,
                subdivisions,
            } => icosphere(radius, subdivisions),
            Self::Cylinder {
                radius,
                height,
                segments,
            } => {
                check_size(height)?;
                revolve(radius, segments, &[[radius, 0.0], [radius, height]])
            }
            Self::Cone {
                radius,
                height,
                segments,
            } => {
                check_size(height)?;
                revolve(radius, segments, &[[radius, 0.0], [0.0, height]])
            }
            Self::Torus {
                radius,
                tube_radius,
                segments,
                tube_segments,
            } => torus(radius, tube_radius, segments, tube_segments),
            Self::Star {
                radius,
                inner_radius,
                height,
                points,
            } => star(radius, inner_radius, height, points),
            Self::Gear {
                tooth_size,
                teeth,
                height,
                hole_radius,
            } => gear::gear(tooth_size, teeth, height, hole_radius),
            Self::Screw {
                radius,
                length,
                pitch,
            } => thread::screw(radius, length, pitch),
            Self::Nut {
                screw_radius,
                height,
                pitch,
                gap,
            } => thread::nut(screw_radius, height, pitch, gap),
        }
    }
}

pub(crate) fn check_segments(
    segments: u32,
    allowed: RangeInclusive<u32>,
) -> Result<(), ShapeError> {
    if allowed.contains(&segments) {
        return Ok(());
    }
    Err(ShapeError::SegmentsOutOfRange {
        segments,
        min: *allowed.start(),
        max: *allowed.end(),
    })
}

pub(crate) fn check_size(size: f32) -> Result<(), ShapeError> {
    check_length(size, SIZE_RANGE)
}

/// For a length that another one limits.
fn check_length(size: f32, allowed: RangeInclusive<f32>) -> Result<(), ShapeError> {
    // Also refuses NaN: no range contains it.
    if allowed.contains(&size) {
        return Ok(());
    }
    Err(ShapeError::SizeOutOfRange {
        size,
        min: *allowed.start(),
        max: *allowed.end(),
    })
}

/// A cube with edges of `size` metres, centred in x and y, from z = 0 to z = `size`.
pub fn cube(size: f32) -> Result<MeshData, CoreError> {
    check_size(size)?;
    let half = size / 2.0;
    let points = vec![
        [-half, -half, 0.0],
        [half, -half, 0.0],
        [half, half, 0.0],
        [-half, half, 0.0],
        [-half, -half, size],
        [half, -half, size],
        [half, half, size],
        [-half, half, size],
    ];
    let faces: [[u32; 4]; 6] = [
        [0, 3, 2, 1], // bottom
        [4, 5, 6, 7], // top
        [0, 1, 5, 4], // front (-Y)
        [1, 2, 6, 5], // right (+X)
        [2, 3, 7, 6], // back (+Y)
        [3, 0, 4, 7], // left (-X)
    ];
    Ok(MeshData::new(points, quad_starts(6), faces.concat())?)
}

/// A flat square of `size` metres on the ground, facing up, made of `segments` x `segments` quads.
pub fn plane_grid(size: f32, segments: u32) -> Result<MeshData, CoreError> {
    check_size(size)?;
    check_segments(segments, 1..=MAX_SEGMENTS)?;

    let row = segments + 1;
    let coordinate = |step: u32| size * (step as f32 / segments as f32 - 0.5);
    let points = (0..row)
        .flat_map(|y| (0..row).map(move |x| [coordinate(x), coordinate(y), 0.0]))
        .collect();
    let corners = (0..segments)
        .flat_map(|y| (0..segments).map(move |x| y * row + x))
        .flat_map(|corner| [corner, corner + 1, corner + 1 + row, corner + row])
        .collect();
    Ok(MeshData::new(
        points,
        quad_starts(segments * segments),
        corners,
    )?)
}

fn sphere(radius: f32, segments: u32, rings: u32) -> Result<MeshData, CoreError> {
    check_segments(rings, 2..=MAX_ROUND_SEGMENTS)?;
    let ring = |index: u32| {
        // Exactly 0 at the poles, where the sine would leave a tiny hole.
        if index == 0 || index == rings {
            return [0.0, if index == 0 { 0.0 } else { 2.0 * radius }];
        }
        let angle = PI * index as f32 / rings as f32;
        [radius * angle.sin(), radius * (1.0 - angle.cos())]
    };
    let profile: Vec<_> = (0..=rings).map(ring).collect();
    revolve(radius, segments, &profile)
}

fn icosphere(radius: f32, subdivisions: u32) -> Result<MeshData, CoreError> {
    check_size(radius)?;
    check_segments(subdivisions, 1..=MAX_SUBDIVISIONS)?;
    // Two tips and two rings of five in between, so that a tip touches the ground.
    let ring = |height: f32, turn: f32| {
        (0..5).map(move |step| {
            let angle = TAU * (step as f32 + turn) / 5.0;
            Vec3::new(2.0 * angle.cos(), 2.0 * angle.sin(), height).normalize()
        })
    };
    let mut points = vec![Vec3::NEG_Z];
    points.extend(ring(-1.0, 0.0));
    points.extend(ring(1.0, 0.5));
    points.push(Vec3::Z);
    let mut triangles: Vec<[u32; 3]> = (0..5)
        .flat_map(|step| {
            let next = (step + 1) % 5;
            let (low, low_next, high, high_next) = (1 + step, 1 + next, 6 + step, 6 + next);
            [
                [0, low_next, low],
                [low, low_next, high],
                [low_next, high_next, high],
                [high, high_next, 11],
            ]
        })
        .collect();

    for _ in 1..subdivisions {
        let mut middles = BTreeMap::new();
        let mut middle = |a: u32, b: u32| {
            *middles.entry((a.min(b), a.max(b))).or_insert_with(|| {
                let between = points[a as usize] + points[b as usize];
                points.push(between.normalize());
                points.len() as u32 - 1
            })
        };
        triangles = triangles
            .into_iter()
            .flat_map(|[a, b, c]| {
                let (ab, bc, ca) = (middle(a, b), middle(b, c), middle(c, a));
                [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]
            })
            .collect();
    }

    let mut faces = FaceList::default();
    for triangle in triangles {
        faces.add(triangle);
    }
    let place = |point: Vec3| [point.x * radius, point.y * radius, (point.z + 1.0) * radius];
    let points = points.into_iter().map(place).collect();
    Ok(MeshData::new(points, faces.starts, faces.corners)?)
}

/// Turns an outline of [distance from the axis, height] points, listed from bottom to top, around
/// the vertical axis. An end on the axis becomes a tip, any other end is closed by a flat face.
fn revolve(radius: f32, segments: u32, profile: &[[f32; 2]]) -> Result<MeshData, CoreError> {
    check_size(radius)?;
    check_segments(segments, 3..=MAX_ROUND_SEGMENTS)?;
    let mut points = Vec::new();
    // Where each row begins and whether it is a single point.
    let mut rows: Vec<(u32, bool)> = Vec::new();
    for &[distance, height] in profile {
        let is_tip = distance == 0.0;
        rows.push((points.len() as u32, is_tip));
        for step in 0..if is_tip { 1 } else { segments } {
            let angle = TAU * step as f32 / segments as f32;
            points.push([distance * angle.cos(), distance * angle.sin(), height]);
        }
    }

    let mut faces = FaceList::default();
    let point =
        |(start, is_tip): (u32, bool), step: u32| start + if is_tip { 0 } else { step % segments };
    for rows in rows.windows(2) {
        let &[lower, upper] = rows else { continue };
        for step in 0..segments {
            let mut corners = vec![point(lower, step)];
            if !lower.1 {
                corners.push(point(lower, step + 1));
            }
            if !upper.1 {
                corners.push(point(upper, step + 1));
            }
            corners.push(point(upper, step));
            faces.add(corners);
        }
    }
    if let Some(&bottom) = rows.first().filter(|row| !row.1) {
        faces.add((0..segments).rev().map(|step| point(bottom, step)));
    }
    if let Some(&top) = rows.last().filter(|row| !row.1) {
        faces.add((0..segments).map(|step| point(top, step)));
    }
    Ok(MeshData::new(points, faces.starts, faces.corners)?)
}

fn torus(
    radius: f32,
    tube_radius: f32,
    segments: u32,
    tube_segments: u32,
) -> Result<MeshData, CoreError> {
    check_size(radius)?;
    // A thicker tube would pass through itself in the middle.
    check_length(tube_radius, *SIZE_RANGE.start()..=radius)?;
    check_segments(segments, 3..=MAX_ROUND_SEGMENTS)?;
    check_segments(tube_segments, 3..=MAX_ROUND_SEGMENTS)?;
    let place = |step: u32, tube_step: u32| {
        let angle = TAU * step as f32 / segments as f32;
        let tube_angle = TAU * tube_step as f32 / tube_segments as f32;
        let distance = radius + tube_radius * tube_angle.cos();
        let height = tube_radius * (1.0 + tube_angle.sin());
        [distance * angle.cos(), distance * angle.sin(), height]
    };
    let points = (0..segments)
        .flat_map(|step| (0..tube_segments).map(move |tube_step| place(step, tube_step)))
        .collect();
    let point =
        |step: u32, tube_step: u32| (step % segments) * tube_segments + tube_step % tube_segments;
    let mut faces = FaceList::default();
    for step in 0..segments {
        for tube_step in 0..tube_segments {
            faces.add([
                point(step, tube_step),
                point(step + 1, tube_step),
                point(step + 1, tube_step + 1),
                point(step, tube_step + 1),
            ]);
        }
    }
    Ok(MeshData::new(points, faces.starts, faces.corners)?)
}

fn star(radius: f32, inner_radius: f32, height: f32, tips: u32) -> Result<MeshData, CoreError> {
    check_size(radius)?;
    check_length(inner_radius, *SIZE_RANGE.start()..=radius)?;
    check_size(height)?;
    check_segments(tips, 3..=MAX_STAR_POINTS)?;
    let corners = 2 * tips;
    let place = |height: f32| {
        (0..corners).map(move |corner| {
            let angle = TAU * (corner as f32 / corners as f32 + 0.25);
            let distance = if corner % 2 == 0 {
                radius
            } else {
                inner_radius
            };
            [distance * angle.cos(), distance * angle.sin(), height]
        })
    };
    let points = place(0.0).chain(place(height)).collect();
    let mut faces = FaceList::default();
    faces.add_both(0..corners, corners);
    for from in 0..corners {
        let to = (from + 1) % corners;
        faces.add([from, to, to + corners, from + corners]);
    }
    Ok(MeshData::new(points, faces.starts, faces.corners)?)
}

struct FaceList {
    starts: Vec<u32>,
    corners: Vec<u32>,
}

impl Default for FaceList {
    fn default() -> Self {
        Self {
            starts: vec![0],
            corners: Vec::new(),
        }
    }
}

impl FaceList {
    fn add(&mut self, corners: impl IntoIterator<Item = u32>) {
        self.corners.extend(corners);
        self.starts.push(self.corners.len() as u32);
    }

    /// A face that looks down and the same one looking up; its points come `above` places later.
    fn add_both(&mut self, corners: impl Iterator<Item = u32> + Clone, above: u32) {
        let mut below: Vec<_> = corners.clone().collect();
        below.reverse();
        self.add(below);
        self.add(corners.map(|corner| corner + above));
    }
}

fn quad_starts(faces: u32) -> Vec<u32> {
    (0..=faces).map(|face| face * 4).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Bounds;
    use crate::render::RenderBuffers;

    #[test]
    fn cube_has_the_expected_counts_and_rests_on_the_ground() {
        let cube = cube(2.0).unwrap();
        assert_eq!(cube.point_count(), 8);
        assert_eq!(cube.face_count(), 6);
        assert_eq!(cube.triangle_count(), 12);
        let expected = Bounds {
            min: [-1.0, -1.0, 0.0],
            max: [1.0, 1.0, 2.0],
        };
        assert_eq!(cube.bounds(), Some(expected));
    }

    /// In a closed surface every edge is walked once in each direction.
    fn assert_closed(mesh: &MeshData) {
        let mut edges: Vec<(u32, u32)> = mesh
            .faces()
            .flat_map(|face| {
                let next = face.iter().cycle().skip(1);
                face.iter().zip(next).map(|(&a, &b)| (a, b))
            })
            .collect();
        edges.sort_unstable();
        let count = edges.len();
        let mut reversed: Vec<_> = edges.iter().map(|&(a, b)| (b, a)).collect();
        reversed.sort_unstable();
        assert_eq!(edges, reversed);
        edges.dedup();
        assert_eq!(edges.len(), count);
    }

    /// Positive only when the faces look outwards.
    fn volume(mesh: &MeshData) -> f32 {
        let buffers = RenderBuffers::from_mesh(mesh).unwrap();
        let point = |index: u32| {
            let start = index as usize * 3;
            glam::Vec3::from_slice(&buffers.positions[start..start + 3])
        };
        let signed = |t: &[u32]| point(t[0]).dot(point(t[1]).cross(point(t[2]))) / 6.0;
        buffers.indices.chunks(3).map(signed).sum()
    }

    #[test]
    fn solid_shapes_are_closed_look_outwards_and_rest_on_the_ground() {
        let (radius, height, segments) = (0.5, 2.0, 64);
        let round = PI * radius * radius;
        let solids = [
            (Shape::Cube { size: 2.0 }, 8.0, 2.0),
            (
                Shape::Sphere {
                    radius,
                    segments,
                    rings: 32,
                },
                round * radius * 4.0 / 3.0,
                1.0,
            ),
            (
                Shape::Icosphere {
                    radius,
                    subdivisions: 5,
                },
                round * radius * 4.0 / 3.0,
                1.0,
            ),
            (
                Shape::Cylinder {
                    radius,
                    height,
                    segments,
                },
                round * height,
                2.0,
            ),
            (
                Shape::Cone {
                    radius,
                    height,
                    segments,
                },
                round * height / 3.0,
                2.0,
            ),
            (
                Shape::Torus {
                    radius,
                    tube_radius: 0.2,
                    segments,
                    tube_segments: 32,
                },
                TAU * radius * PI * 0.04,
                0.4,
            ),
            (
                Shape::Star {
                    radius,
                    inner_radius: 0.2,
                    height,
                    points: 5,
                },
                // Ten triangles from the centre to two corners.
                5.0 * radius * 0.2 * (PI / 5.0).sin() * height,
                2.0,
            ),
            (
                Shape::Gear {
                    tooth_size: 0.05,
                    teeth: 20,
                    height,
                    hole_radius: 0.0,
                },
                // About half of the ring of teeth is empty, and it reaches further in than out.
                0.974 * round * height,
                2.0,
            ),
        ];
        for (shape, expected_volume, expected_height) in solids {
            let mesh = shape.mesh().unwrap();
            assert_closed(&mesh);
            let bounds = mesh.bounds().unwrap();
            assert_eq!(bounds.min[2], 0.0, "{shape:?}");
            assert!((bounds.max[2] - expected_height).abs() < 1e-6, "{shape:?}");
            // Flat faces cut a little off round shapes, so the volume is slightly smaller.
            let share = volume(&mesh) / expected_volume;
            assert!((0.98..=1.0001).contains(&share), "{shape:?}: {share}");
        }
    }

    #[test]
    fn machine_parts_are_closed_whatever_their_measures_are() {
        let gear = |tooth_size, teeth, hole_radius| Shape::Gear {
            tooth_size,
            teeth,
            height: 1.0,
            hole_radius,
        };
        let screw = |radius, length, pitch| Shape::Screw {
            radius,
            length,
            pitch,
        };
        let nut = |screw_radius, height, pitch, gap| Shape::Nut {
            screw_radius,
            height,
            pitch,
            gap,
        };
        let star = |inner_radius, points| Shape::Star {
            radius: 1.0,
            inner_radius,
            height: 1.0,
            points,
        };
        for shape in [
            star(1e-6, 3),
            star(1.0, MAX_STAR_POINTS),
            // The largest hole that is allowed, and the smallest.
            gear(1.0, 6, 1.57),
            gear(1.0, 6, 1e-6),
            gear(0.06, 16, 0.1),
            gear(1e-6, 7, 0.0),
            gear(5000.0, 200, 400_000.0),
            screw(0.2, 0.75, 0.1),
            // One turn, the steepest one and as many as there can be.
            screw(1.0, 2.0, 1.0),
            screw(1e-6, 1e-5, 1e-6),
            screw(1.0, 100.0, 0.5),
            screw(1e6, 1e6, 3e5),
            nut(0.2, 0.3, 0.1, 0.006),
            nut(0.2, 0.3, 0.1, 0.0),
            nut(0.2, 0.2, 0.1, 0.015),
            nut(1.0, 100.0, 0.5, 0.0),
        ] {
            let mesh = shape.mesh().unwrap();
            assert_closed(&mesh);
            assert!(volume(&mesh) > 0.0, "{shape:?}");
            assert_eq!(mesh.bounds().unwrap().min[2], 0.0, "{shape:?}");
            assert_eq!(mesh.point_count(), all_different(&mesh), "{shape:?}");
        }
    }

    fn all_different(mesh: &MeshData) -> usize {
        let points = mesh.points().iter();
        let points: std::collections::BTreeSet<_> =
            points.map(|point| point.map(f32::to_bits)).collect();
        points.len()
    }

    #[test]
    fn round_shapes_work_with_the_fewest_and_the_most_segments() {
        for (segments, rings) in [(3, 2), (MAX_ROUND_SEGMENTS, MAX_ROUND_SEGMENTS)] {
            let shapes = [
                Shape::Sphere {
                    radius: 1.0,
                    segments,
                    rings,
                },
                Shape::Torus {
                    radius: 1.0,
                    tube_radius: 1.0,
                    segments,
                    tube_segments: segments,
                },
            ];
            for shape in shapes {
                assert_closed(&shape.mesh().unwrap());
            }
        }
    }

    #[test]
    fn an_icosphere_has_four_times_the_triangles_with_every_step() {
        for (subdivisions, faces) in [(1, 20), (2, 80), (MAX_SUBDIVISIONS, 20_480)] {
            let shape = Shape::Icosphere {
                radius: 1.0,
                subdivisions,
            };
            let mesh = shape.mesh().unwrap();
            assert_closed(&mesh);
            assert_eq!(mesh.face_count(), faces);
            assert_eq!(mesh.point_count(), faces / 2 + 2);
        }
    }

    #[test]
    fn round_shapes_refuse_bad_measures() {
        let sphere = |radius, segments, rings| Shape::Sphere {
            radius,
            segments,
            rings,
        };
        let cylinder = |height| Shape::Cylinder {
            radius: 1.0,
            height,
            segments: 8,
        };
        let torus = |tube_radius| Shape::Torus {
            radius: 1.0,
            tube_radius,
            segments: 8,
            tube_segments: 8,
        };
        let star = |inner_radius, points| Shape::Star {
            radius: 1.0,
            inner_radius,
            height: 1.0,
            points,
        };
        let gear = |teeth, hole_radius| Shape::Gear {
            tooth_size: 1.0,
            teeth,
            height: 1.0,
            hole_radius,
        };
        for shape in [
            sphere(0.0, 8, 8),
            sphere(1.0, 2, 8),
            sphere(1.0, 8, 1),
            sphere(1.0, 513, 8),
            Shape::Icosphere {
                radius: 1.0,
                subdivisions: 7,
            },
            cylinder(f32::NAN),
            cylinder(-1.0),
            torus(1.5),
            torus(f32::NAN),
            star(1.1, 5),
            star(0.0, 5),
            star(0.5, 2),
            star(0.5, 65),
            gear(5, 0.0),
            gear(201, 0.0),
            gear(16, -0.1),
            gear(16, 6.2),
            gear(16, f32::NAN),
        ] {
            assert!(
                matches!(shape.mesh(), Err(CoreError::Shape(_))),
                "{shape:?}"
            );
        }
    }

    #[test]
    fn grid_has_the_expected_counts_and_faces_up() {
        let grid = plane_grid(3.0, 3).unwrap();
        assert_eq!(grid.point_count(), 16);
        assert_eq!(grid.face_count(), 9);
        assert_eq!(grid.triangle_count(), 18);
        let expected = Bounds {
            min: [-1.5, -1.5, 0.0],
            max: [1.5, 1.5, 0.0],
        };
        assert_eq!(grid.bounds(), Some(expected));
        let normals = RenderBuffers::from_mesh(&grid).unwrap().normals;
        assert!(normals.chunks(3).all(|normal| normal == [0.0, 0.0, 1.0]));
    }

    #[test]
    fn grid_works_at_its_limits() {
        assert_eq!(plane_grid(1.0, 1).unwrap().face_count(), 1);
        let largest = plane_grid(1.0, MAX_SEGMENTS).unwrap();
        assert_eq!(largest.triangle_count(), 2 * 1024 * 1024);
        // Neighbouring points must stay apart even in the smallest and densest grid.
        let smallest = plane_grid(*SIZE_RANGE.start(), MAX_SEGMENTS).unwrap();
        assert!(smallest.points().windows(2).all(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn bad_input_is_refused() {
        for segments in [0, MAX_SEGMENTS + 1, u32::MAX] {
            let expected = ShapeError::SegmentsOutOfRange {
                segments,
                min: 1,
                max: MAX_SEGMENTS,
            };
            assert_eq!(plane_grid(1.0, segments), Err(expected.into()));
        }
        for size in [0.0, -1.0, 1e-7, 1e7, f32::INFINITY, f32::NAN] {
            for result in [cube(size), plane_grid(size, 4)] {
                assert!(
                    matches!(
                        result,
                        Err(CoreError::Shape(ShapeError::SizeOutOfRange { .. }))
                    ),
                    "{size}"
                );
            }
        }
    }
}
