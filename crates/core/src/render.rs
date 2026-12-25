use glam::{DVec3, Vec3};

use crate::edit::{Sets, Topology};
use crate::mesh::{Look, MeshData, MeshError};
use crate::triangulate::triangulate;

/// Flat arrays for the graphics card, three numbers per position and normal.
///
/// Every face corner gets its own vertex, so neighbouring faces can have different normals and
/// edges look sharp.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RenderBuffers {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub indices: Vec<u32>,
    /// Face index of every triangle; turns a picked triangle back into a face.
    pub triangle_faces: Vec<u32>,
}

impl RenderBuffers {
    /// Every face is seen as one polygon, which may be concave. It looks flat unless it is
    /// marked as smooth.
    pub fn from_mesh(mesh: &MeshData) -> Result<Self, MeshError> {
        let corner_count = mesh.corner_count();
        let triangle_count = mesh.triangle_count();
        // Exact sizes: growing would briefly need twice the memory, and WASM never gives it back.
        let mut buffers = Self {
            positions: Vec::with_capacity(corner_count * 3),
            normals: Vec::with_capacity(corner_count * 3),
            indices: Vec::with_capacity(triangle_count * 3),
            triangle_faces: Vec::with_capacity(triangle_count),
        };

        let mut first_vertex = 0;
        let mut positions = Vec::new();
        for (face, corners) in (0u32..).zip(mesh.faces()) {
            positions.clear();
            for &point in corners {
                let position = mesh.points().get(point as usize);
                positions.push(*position.ok_or(MeshError::PointOutOfRange {
                    face: face as usize,
                    point,
                })?);
            }

            let normal = face_normal(&positions);
            for position in &positions {
                buffers.positions.extend_from_slice(position);
                buffers.normals.extend_from_slice(&normal);
            }

            let next_vertex = first_vertex + corners.len() as u32;
            triangulate(&positions, normal.map(f64::from), |triangle| {
                let vertices = triangle.map(|corner| first_vertex + corner);
                buffers.indices.extend_from_slice(&vertices);
                buffers.triangle_faces.push(face);
            });
            first_vertex = next_vertex;
        }
        if let Some(curved) = curved_normals(mesh) {
            buffers.normals = curved.into_flattened();
        }
        Ok(buffers)
    }
}

/// Smooth faces that meet at a sharper angle than this keep an edge between them, unless the edge
/// has a look of its own: the rim of a cylinder stays sharp when its side becomes round. 50
/// degrees; eight sides still look round.
const SHARPEST_CURVE: f64 = 0.642_787_6;

/// Whether an edge between two smooth faces with these normals looks sharp by itself.
pub(crate) fn looks_sharp(a: [f32; 3], b: [f32; 3]) -> bool {
    Vec3::from(a).as_dvec3().dot(Vec3::from(b).as_dvec3()) < SHARPEST_CURVE
}

/// [`face_normal`] of every face.
pub(crate) fn face_normals(mesh: &MeshData) -> Vec<[f32; 3]> {
    let mut positions = Vec::new();
    let normals = mesh.faces().map(|face| {
        positions.clear();
        positions.extend(face.iter().map(|&point| mesh.points()[point as usize]));
        face_normal(&positions)
    });
    normals.collect()
}

/// One normal for every corner of the mesh; `None` if all faces are flat and [`face_normal`] says
/// everything. Around a point, smooth faces that hang together, without a sharp edge between them,
/// share the average of their normals. Wide angles count more, so that cutting a face in two
/// changes nothing.
pub(crate) fn curved_normals(mesh: &MeshData) -> Option<Vec<[f32; 3]>> {
    if !mesh.has_smooth_faces() {
        return None;
    }
    let topology = Topology::of(mesh);
    let place = |corner: u32| {
        let point = mesh.points()[topology.point(corner) as usize];
        Vec3::from(point).as_dvec3()
    };
    let flat = face_normals(mesh);
    let normal = |corner: u32| Vec3::from(flat[topology.face(corner) as usize]).as_dvec3();
    let is_smooth = |corner: u32| mesh.is_smooth(topology.face(corner) as usize);

    let mut joined = Sets::new(mesh.corner_count());
    each_curve(&topology, &flat, |[a, b]| {
        joined.join(a, topology.next(b));
        joined.join(topology.next(a), b);
    });
    let corners = 0..mesh.corner_count() as u32;
    let mut sums = vec![DVec3::ZERO; mesh.corner_count()];
    for corner in corners.clone().filter(|&corner| is_smooth(corner)) {
        let next = place(topology.next(corner)) - place(corner);
        let previous = place(topology.previous(corner)) - place(corner);
        if next.length_squared() * previous.length_squared() > 0.0 {
            let angle = next.angle_between(previous);
            sums[joined.find(corner) as usize] += normal(corner) * angle;
        }
    }
    let normals = corners.map(|corner| {
        let flat = flat[topology.face(corner) as usize];
        let sum = sums[joined.find(corner) as usize].try_normalize();
        sum.map_or(flat, |sum| sum.as_vec3().into())
    });
    Some(normals.collect())
}

/// Calls `found` with both sides of every edge across which a curved surface goes on, by the look
/// of the edge or by its angle. `normals` are those of the faces. The same as an iterator took
/// three times as long.
fn each_curve(topology: &Topology, normals: &[[f32; 3]], mut found: impl FnMut([u32; 2])) {
    let mesh = topology.mesh;
    let is_smooth = |corner: u32| mesh.is_smooth(topology.face(corner) as usize);
    let normal = |corner: u32| normals[topology.face(corner) as usize];
    // Both lists are sorted, and every edge with a look is there.
    let mut looks = mesh.edge_looks();
    for edge in 0..topology.edge_count() as u32 {
        let look = match looks {
            [(marked, look), rest @ ..] if *marked == topology.ends(edge) => {
                looks = rest;
                Some(*look)
            }
            _ => None,
        };
        let Some([a, b]) = topology.joined_sides(edge) else {
            continue;
        };
        if !is_smooth(a) || !is_smooth(b) {
            continue;
        }
        let is_curve = match look {
            Some(look) => look == Look::Soft,
            None => !looks_sharp(normal(a), normal(b)),
        };
        if is_curve {
            found([a, b]);
        }
    }
}

/// For every face the number of the curved surface that it belongs to, counted from 1, and 0 for
/// flat faces. Other programs call that smoothing groups.
pub(crate) fn surfaces(mesh: &MeshData) -> Vec<u32> {
    let mut surfaces = vec![0; mesh.face_count()];
    if !mesh.has_smooth_faces() {
        return surfaces;
    }
    let topology = Topology::of(mesh);
    let mut joined = Sets::new(mesh.face_count());
    each_curve(&topology, &face_normals(mesh), |sides| {
        let [a, b] = sides.map(|side| topology.face(side));
        joined.join(a, b);
    });
    let mut count = 0;
    for face in (0..mesh.face_count()).filter(|&face| mesh.is_smooth(face)) {
        // The first face of a surface names it, so that one comes first.
        let first = joined.find(face as u32) as usize;
        if first == face {
            count += 1;
            surfaces[face] = count;
        }
        surfaces[face] = surfaces[first];
    }
    surfaces
}

/// Unit normal by Newell's method, which also gives a sensible average for bent faces.
/// Faces without area get +Z: a zero normal would draw them black.
pub(crate) fn face_normal(positions: &[[f32; 3]]) -> [f32; 3] {
    let Some(origin) = positions.first() else {
        return [0.0, 0.0, 1.0];
    };
    // Relative to the first corner and in f64, so that small faces far from the origin keep
    // their precision.
    let relative = |position: &[f32; 3]| -> [f64; 3] {
        std::array::from_fn(|axis| f64::from(position[axis]) - f64::from(origin[axis]))
    };
    let mut sum = [0.0_f64; 3];
    for (a, b) in positions.iter().zip(positions.iter().cycle().skip(1)) {
        let ([ax, ay, az], [bx, by, bz]) = (relative(a), relative(b));
        sum[0] += (ay - by) * (az + bz);
        sum[1] += (az - bz) * (ax + bx);
        sum[2] += (ax - bx) * (ay + by);
    }
    let length = sum.iter().map(|value| value * value).sum::<f64>().sqrt();
    if length > 0.0 {
        sum.map(|value| (value / length) as f32)
    } else {
        [0.0, 0.0, 1.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::cube;

    fn vertex(values: &[f32], index: u32) -> [f32; 3] {
        let start = index as usize * 3;
        values[start..start + 3].try_into().unwrap()
    }

    fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    fn subtract(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|axis| a[axis] - b[axis])
    }

    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        a.iter().zip(b).map(|(x, y)| x * y).sum()
    }

    /// Area-weighted normal of a triangle, from its winding.
    fn triangle_normal(buffers: &RenderBuffers, triangle: &[u32]) -> [f32; 3] {
        let [a, b, c] = [0, 1, 2].map(|i| vertex(&buffers.positions, triangle[i]));
        cross(subtract(b, a), subtract(c, a)).map(|value| value / 2.0)
    }

    #[test]
    fn cube_buffers_have_the_expected_sizes() {
        let buffers = RenderBuffers::from_mesh(&cube(1.0).unwrap()).unwrap();
        assert_eq!(buffers.positions.len(), 24 * 3);
        assert_eq!(buffers.normals.len(), 24 * 3);
        assert_eq!(buffers.indices.len(), 12 * 3);
        assert_eq!(buffers.triangle_faces, [0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5]);
    }

    #[test]
    fn smooth_faces_share_normals_but_sharp_edges_stay() {
        let shape = crate::shapes::Shape::Cylinder {
            radius: 1.0,
            height: 1.0,
            segments: 16,
        };
        let mesh = shape.mesh().unwrap();
        let smooth = mesh.clone().with_smooth(vec![true; mesh.face_count()]);
        let smooth = smooth.unwrap();
        let buffers = RenderBuffers::from_mesh(&smooth).unwrap();
        for (corner, &point) in (0..).zip(smooth.corners()) {
            let [x, y, _] = smooth.points()[point as usize];
            let [nx, ny, nz] = vertex(&buffers.normals, corner);
            if nz.abs() > 0.5 {
                assert!(nz.abs() > 0.9999, "the base is flat");
            } else {
                assert!((nx - x).abs() < 1e-5 && (ny - y).abs() < 1e-5, "round");
            }
        }
        // The angles of a cube are too sharp, and one smooth face alone is flat.
        let cube = cube(1.0).unwrap();
        let flat = RenderBuffers::from_mesh(&cube).unwrap();
        let smooth = cube.with_smooth(vec![true; 6]).unwrap();
        assert_eq!(RenderBuffers::from_mesh(&smooth).unwrap(), flat);
    }

    #[test]
    fn the_look_of_an_edge_counts_more_than_its_angle() {
        // Two walls that meet at a right angle, and a third one that goes on straight.
        let points = (0..4).flat_map(|i| [[i as f32, 0.0, 0.0], [i as f32, 0.0, 1.0]]);
        let mut points: Vec<_> = points.collect();
        points[..2].copy_from_slice(&[[1.0, 1.0, 0.0], [1.0, 1.0, 1.0]]);
        let faces = vec![0, 2, 3, 1, 2, 4, 5, 3, 4, 6, 7, 5];
        let mesh = MeshData::new(points, vec![0, 4, 8, 12], faces).unwrap();
        let normals = |looks: Vec<([u32; 2], Look)>, smooth: [bool; 3]| {
            let mesh = mesh.clone().with_smooth(smooth.to_vec()).unwrap();
            let mesh = mesh.with_edge_looks(looks).unwrap();
            RenderBuffers::from_mesh(&mesh).unwrap().normals
        };
        // The corner of the first wall and the one of the second wall at the same point.
        let at_corner = |normals: &[f32]| [vertex(normals, 1), vertex(normals, 4)];
        let (first, second) = ([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]);
        let by_angle = normals(vec![], [true; 3]);
        assert_eq!(at_corner(&by_angle), [first, second]);
        assert_eq!(normals(vec![([2, 3], Look::Sharp)], [true; 3]), by_angle);
        let half = -std::f32::consts::FRAC_1_SQRT_2;
        let soft = normals(vec![([2, 3], Look::Soft)], [true; 3]);
        for normal in at_corner(&soft) {
            assert!((normal[0] - half).abs() < 1e-6 && (normal[1] - half).abs() < 1e-6);
        }
        // It says nothing about faces that are flat.
        let flat = normals(vec![([2, 3], Look::Soft)], [false, true, true]);
        assert_eq!(flat, by_angle);

        // A slight bend is round until somebody says otherwise.
        let mut points = mesh.points().to_vec();
        for point in &mut points[6..] {
            point[1] = 0.25;
        }
        let bent = mesh.with_points(points).unwrap();
        let bent = bent.with_smooth(vec![true; 3]).unwrap();
        let at_bend = |mesh: &MeshData| {
            let normals = RenderBuffers::from_mesh(mesh).unwrap().normals;
            [vertex(&normals, 5), vertex(&normals, 8)]
        };
        let [a, b] = at_bend(&bent);
        assert_eq!(a, b);
        let sharp = bent.with_edge_looks(vec![([4, 5], Look::Sharp)]).unwrap();
        let [a, b] = at_bend(&sharp);
        assert_eq!(a, second);
        assert!(b[0] > 0.1);
    }

    #[test]
    fn cube_normals_and_windings_point_outwards() {
        let buffers = RenderBuffers::from_mesh(&cube(1.0).unwrap()).unwrap();
        let centre = [0.0, 0.0, 0.5];
        for triangle in buffers.indices.chunks(3) {
            let outwards = subtract(vertex(&buffers.positions, triangle[0]), centre);
            let winding = triangle_normal(&buffers, triangle);
            assert!(dot(winding, outwards) > 0.0);
            for &index in triangle {
                let normal = vertex(&buffers.normals, index);
                assert_eq!(normal, winding.map(|value| value * 2.0));
            }
        }
    }

    #[test]
    fn a_convex_n_gon_is_covered_exactly() {
        // Regular hexagon with radius 1, standing upright and facing -Y.
        let points = (0..6)
            .map(|i| {
                let angle = std::f32::consts::TAU * i as f32 / 6.0;
                [angle.cos(), 5.0, angle.sin()]
            })
            .collect();
        let mesh = MeshData::new(points, vec![0, 6], (0..6).collect()).unwrap();
        let buffers = RenderBuffers::from_mesh(&mesh).unwrap();
        assert_eq!(buffers.triangle_faces, [0; 4]);

        let areas = buffers
            .indices
            .chunks(3)
            .map(|triangle| dot(triangle_normal(&buffers, triangle), [0.0, -1.0, 0.0]));
        let mut total = 0.0;
        for area in areas {
            assert!(area > 0.0);
            total += area;
        }
        assert!((total - 1.5 * 3.0_f32.sqrt()).abs() < 1e-5);
        assert!(dot(vertex(&buffers.normals, 0), [0.0, -1.0, 0.0]) > 0.999_999);
    }

    #[test]
    fn small_faces_far_away_keep_their_normal() {
        let points = vec![
            [1000.0, 1000.0, 1000.0],
            [1000.001, 1000.0, 1000.0],
            [1000.001, 1000.001, 1000.0],
        ];
        let mesh = MeshData::new(points, vec![0, 3], vec![0, 1, 2]).unwrap();
        let buffers = RenderBuffers::from_mesh(&mesh).unwrap();
        assert_eq!(vertex(&buffers.normals, 0), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_face_without_area_still_gets_a_unit_normal() {
        let points = vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
        let mesh = MeshData::new(points, vec![0, 3], vec![0, 1, 2]).unwrap();
        let buffers = RenderBuffers::from_mesh(&mesh).unwrap();
        assert_eq!(vertex(&buffers.normals, 0), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn an_empty_mesh_gives_empty_buffers() {
        let mesh = MeshData::new(vec![], vec![0], vec![]).unwrap();
        assert_eq!(
            RenderBuffers::from_mesh(&mesh).unwrap(),
            RenderBuffers::default()
        );
    }
}
