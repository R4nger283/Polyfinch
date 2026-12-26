use std::collections::HashMap;
use std::iter::repeat_n;
use std::ops::Range;

use glam::{DVec3, Vec3};

use crate::edit::{Corners, Sets, Topology};
use crate::mesh::{Look, MeshData};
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
    pub fn from_mesh(mesh: &MeshData) -> Self {
        let corner_count = mesh.corner_count();
        let triangle_count = mesh.triangle_count();
        // Exact sizes: growing would briefly need twice the memory, and WASM never gives it back.
        let mut buffers = Self {
            positions: Vec::with_capacity(corner_count * 3),
            normals: Vec::with_capacity(corner_count * 3),
            indices: Vec::with_capacity(triangle_count * 3),
            triangle_faces: Vec::with_capacity(triangle_count),
        };
        let faces = 0..mesh.face_count() as u32;
        let mut curves = Curves::of(mesh);
        let to = [&mut buffers.positions, &mut buffers.normals];
        append_faces(mesh, faces, curves.as_mut(), to, &mut buffers.indices);
        for (face, corners) in (0u32..).zip(mesh.faces()) {
            let triangles = repeat_n(face, corners.len() - 2);
            buffers.triangle_faces.extend(triangles);
        }
        buffers
    }
}

/// Appends what `faces` look like to `positions`, `normals` and `indices` of [`RenderBuffers`].
/// The number of a vertex is that of its corner in the mesh, and a face with n corners is always
/// n - 2 triangles: so everybody knows where it belongs.
pub(crate) fn append_faces(
    mesh: &MeshData,
    faces: Range<u32>,
    mut curves: Option<&mut Curves>,
    [positions, normals]: [&mut Vec<f32>; 2],
    indices: &mut Vec<u32>,
) {
    let mut places = Vec::new();
    for face in faces {
        let (first, around) = corners_of(mesh, face);
        places.clear();
        places.extend(around.iter().map(|&point| mesh.points()[point as usize]));
        positions.extend_from_slice(places.as_flattened());
        let normal = face_normal(&places);
        match &mut curves {
            Some(curves) if mesh.is_smooth(face as usize) => {
                curves.flat[face as usize] = normal;
                for (corner, &point) in (first..).zip(around) {
                    normals.extend_from_slice(&curves.at(mesh, corner, point));
                }
            }
            _ => {
                for _ in around {
                    normals.extend_from_slice(&normal);
                }
            }
        }
        triangulate(&places, normal.map(f64::from), |triangle| {
            indices.extend_from_slice(&triangle.map(|corner| first + corner));
        });
    }
}

/// The number of the first corner of a face, and the points at all of them.
pub(crate) fn corners_of(mesh: &MeshData, face: u32) -> (u32, &[u32]) {
    let starts = mesh.face_starts();
    let [start, end] = [starts[face as usize], starts[face as usize + 1]];
    (start, &mesh.corners()[start as usize..end as usize])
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
/// everything.
pub(crate) fn curved_normals(mesh: &MeshData) -> Option<Vec<[f32; 3]>> {
    let mut curves = Curves::of(mesh)?;
    let mut normals = Vec::with_capacity(mesh.corner_count());
    for face in 0..mesh.face_count() as u32 {
        let (first, around) = corners_of(mesh, face);
        for (corner, &point) in (first..).zip(around) {
            normals.push(match mesh.is_smooth(face as usize) {
                true => curves.at(mesh, corner, point),
                false => flat_normal(&mut curves.flat, mesh, face),
            });
        }
    }
    Some(normals)
}

/// The normals of curved surfaces. Around a point, smooth faces that hang together, without a
/// sharp edge between them, share the average of their normals. Wide angles count more, so that
/// cutting a face in two changes nothing.
///
/// It looks at one point after the other and remembers little, because a table of all edges needs
/// several times the memory of the mesh. That one is not kept in here: everybody who asks has it.
#[derive(Debug)]
pub(crate) struct Curves {
    corners: Corners,
    /// The [`face_normal`] of each face, as far as somebody has asked for it.
    flat: Vec<[f32; 3]>,
    /// The normal that all smooth faces at a point have in common. Most points have one, and each
    /// face there asks for it.
    shared: Vec<[f32; 3]>,
    /// By corner, for the points at which there are several and very many faces.
    several: HashMap<u32, [f32; 3]>,
    fan: Fan,
}

/// Stands for a normal that is not known yet.
const UNKNOWN: [f32; 3] = [f32::NAN; 3];
/// For more faces around a point than this, comparing each with each would take too long.
const FEW: usize = 16;

/// The faces around one point; kept so that not every point needs memory anew.
#[derive(Debug, Default)]
struct Fan {
    blades: Vec<Blade>,
    /// For each blade the first one of the same surface.
    joined: Vec<u32>,
    sums: Vec<DVec3>,
    normals: Vec<[f32; 3]>,
}

/// A face at the point.
#[derive(Debug)]
struct Blade {
    face: u32,
    is_smooth: bool,
    /// The points before and after this one on the way around the face.
    previous: u32,
    next: u32,
}

impl Curves {
    /// `None` if all faces are flat.
    pub fn of(mesh: &MeshData) -> Option<Self> {
        mesh.has_smooth_faces().then(|| Self {
            corners: Corners::of(mesh),
            flat: vec![UNKNOWN; mesh.face_count()],
            shared: vec![UNKNOWN; mesh.point_count()],
            several: HashMap::new(),
            fan: Fan::default(),
        })
    }

    pub fn corners(&self) -> &Corners {
        &self.corners
    }

    /// Whether everything around a point looks like one curved surface: then one normal says it
    /// all. So it does where there is one face, or none.
    pub fn is_one_surface(&mut self, mesh: &MeshData, point: u32) -> bool {
        if self.corners.at(point).len() < 2 {
            return true;
        }
        let Some(shared) = self.look_around(mesh, point) else {
            return false;
        };
        self.shared[point as usize] = shared;
        self.fan.blades.iter().all(|blade| blade.is_smooth)
    }

    /// The normal at a corner, which is at `point`.
    pub fn normal(&mut self, mesh: &MeshData, corner: u32, point: u32) -> [f32; 3] {
        let face = self.corners.face(mesh, corner);
        if mesh.is_smooth(face as usize) {
            self.at(mesh, corner, point)
        } else {
            self.flat_normal(mesh, face)
        }
    }

    /// The same as [`face_normal`].
    pub fn flat_normal(&mut self, mesh: &MeshData, face: u32) -> [f32; 3] {
        flat_normal(&mut self.flat, mesh, face)
    }

    /// The normal at a corner of a smooth face, which is at `point`.
    fn at(&mut self, mesh: &MeshData, corner: u32, point: u32) -> [f32; 3] {
        let shared = self.shared[point as usize];
        if !shared[0].is_nan() {
            return shared;
        }
        if let Some(normal) = self.several.get(&corner) {
            return *normal;
        }
        if let Some(shared) = self.look_around(mesh, point) {
            self.shared[point as usize] = shared;
            return shared;
        }
        let corners = self.corners.at(point);
        if corners.len() > FEW {
            let normals = self.fan.normals.iter().copied();
            self.several.extend(corners.iter().copied().zip(normals));
        }
        let here = corners.partition_point(|&other| other < corner);
        self.fan.normals[here]
    }

    /// Fills `fan.normals` for all corners at the point. If the smooth ones have the same, this
    /// is it.
    fn look_around(&mut self, mesh: &MeshData, point: u32) -> Option<[f32; 3]> {
        let Self {
            corners, flat, fan, ..
        } = self;
        fan.gather(mesh, corners, point);
        fan.join(mesh, flat, point);
        let Fan {
            blades,
            joined,
            sums,
            normals,
        } = fan;

        let place = |point: u32| Vec3::from(mesh.points()[point as usize]).as_dvec3();
        let here = place(point);
        sums.clear();
        sums.resize(blades.len(), DVec3::ZERO);
        let smooth = || blades.iter().enumerate().filter(|(_, it)| it.is_smooth);
        for (item, blade) in smooth() {
            let next = place(blade.next) - here;
            let previous = place(blade.previous) - here;
            if next.length_squared() * previous.length_squared() > 0.0 {
                let normal = Vec3::from(flat_normal(flat, mesh, blade.face)).as_dvec3();
                sums[joined[item] as usize] += normal * next.angle_between(previous);
            }
        }

        normals.clear();
        normals.resize(blades.len(), UNKNOWN);
        let mut surfaces = smooth().map(|(item, _)| joined[item]);
        let first = surfaces.next()?;
        if surfaces.all(|surface| surface == first)
            && let Some(sum) = sums[first as usize].try_normalize()
        {
            return Some(sum.as_vec3().into());
        }
        for (item, blade) in smooth() {
            normals[item] = match sums[joined[item] as usize].try_normalize() {
                Some(sum) => sum.as_vec3().into(),
                None => flat_normal(flat, mesh, blade.face),
            };
        }
        None
    }
}

impl Fan {
    fn gather(&mut self, mesh: &MeshData, corners: &Corners, point: u32) {
        let blade = |&corner: &u32| {
            let face = corners.face(mesh, corner);
            let (first, around) = corners_of(mesh, face);
            let [here, last] = [(corner - first) as usize, around.len() - 1];
            Blade {
                face,
                is_smooth: mesh.is_smooth(face as usize),
                previous: around[if here == 0 { last } else { here - 1 }],
                next: around[if here == last { 0 } else { here + 1 }],
            }
        };
        self.blades.clear();
        self.blades.extend(corners.at(point).iter().map(blade));
    }

    /// Joins the faces that belong to the same curved surface: those with an edge between them
    /// that nobody else has, seen from the same side, across which it goes on.
    fn join(&mut self, mesh: &MeshData, flat: &mut [[f32; 3]], point: u32) {
        let Self { blades, joined, .. } = self;
        joined.clear();
        joined.extend(0..blades.len() as u32);
        let mut join = |a: usize, b: usize| {
            let [one, other] = [&blades[a], &blades[b]];
            if !one.is_smooth || !other.is_smooth {
                return;
            }
            let look = mesh.edge_look(point, one.next);
            let normals = [one, other].map(|blade| flat_normal(flat, mesh, blade.face));
            if goes_on(look, normals) {
                let [a, b] = [a, b].map(|item| first_of(joined, item as u32));
                joined[a.max(b) as usize] = a.min(b);
            }
        };
        if blades.len() <= FEW {
            for (item, blade) in blades.iter().enumerate() {
                // One face leaves along the edge, and the other one comes back.
                let leave = blades.iter().filter(|other| other.next == blade.next);
                let mut back = (0..blades.len()).filter(|&it| blades[it].previous == blade.next);
                if let (1, Some(other), None) = (leave.count(), back.next(), back.next()) {
                    join(item, other);
                }
            }
        } else {
            let ways = blades.iter().enumerate();
            let ways = ways.flat_map(|(item, blade)| {
                [(blade.next, false, item), (blade.previous, true, item)]
            });
            let mut ways: Vec<_> = ways.collect();
            ways.sort_unstable();
            for edge in ways.chunk_by(|(a, ..), (b, ..)| a == b) {
                if let &[(_, false, one), (_, true, other)] = edge {
                    join(one, other);
                }
            }
        }
        // Each one knows a lower one, which has already found the first.
        for item in 0..joined.len() {
            joined[item] = joined[joined[item] as usize];
        }
    }
}

/// The lowest of all that are joined with `item`; shortens the way there.
fn first_of(joined: &mut [u32], mut item: u32) -> u32 {
    while joined[item as usize] != item {
        let next = joined[item as usize];
        joined[item as usize] = joined[next as usize];
        item = next;
    }
    item
}

/// Of a face, remembered in `known`.
fn flat_normal(known: &mut [[f32; 3]], mesh: &MeshData, face: u32) -> [f32; 3] {
    let normal = &mut known[face as usize];
    if normal[0].is_nan() {
        let (_, around) = corners_of(mesh, face);
        let place = |&point: &u32| mesh.points()[point as usize];
        *normal = match *around {
            // Nearly all faces; they need no list.
            [a, b, c, d] => face_normal(&[a, b, c, d].map(|point| place(&point))),
            [a, b, c] => face_normal(&[a, b, c].map(|point| place(&point))),
            _ => face_normal(&around.iter().map(place).collect::<Vec<_>>()),
        };
    }
    *normal
}

/// Whether a curved surface goes on across an edge that looks like this, between two smooth faces
/// with these normals.
fn goes_on(look: Option<Look>, [a, b]: [[f32; 3]; 2]) -> bool {
    match look {
        Some(look) => look == Look::Soft,
        None => !looks_sharp(a, b),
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
    let normals = face_normals(mesh);
    let mut joined = Sets::new(mesh.face_count());
    for edge in 0..topology.edge_count() as u32 {
        let Some(sides) = topology.joined_sides(edge) else {
            continue;
        };
        let [a, b] = sides.map(|corner| topology.face(corner));
        let [one, other] = topology.ends(edge);
        if [a, b].iter().all(|&face| mesh.is_smooth(face as usize))
            && goes_on(
                mesh.edge_look(one, other),
                [a, b].map(|face| normals[face as usize]),
            )
        {
            joined.join(a, b);
        }
    }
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
pub(crate) mod tests {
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

    /// The normals of all corners by way of a table of all edges. That is easier to see through,
    /// but needs far more memory.
    pub(crate) fn normals_by_topology(mesh: &MeshData) -> Vec<[f32; 3]> {
        let topology = Topology::of(mesh);
        let flat = face_normals(mesh);
        // Two corners are together if they are at the same point of the same surface.
        let mut joined = Sets::new(mesh.corner_count());
        for edge in 0..topology.edge_count() as u32 {
            let Some([a, b]) = topology.joined_sides(edge) else {
                continue;
            };
            let faces = [a, b].map(|corner| topology.face(corner) as usize);
            let [one, other] = topology.ends(edge);
            let look = mesh.edge_look(one, other);
            if faces.iter().all(|&face| mesh.is_smooth(face))
                && goes_on(look, faces.map(|face| flat[face]))
            {
                joined.join(a, topology.next(b));
                joined.join(b, topology.next(a));
            }
        }
        let corners = 0..mesh.corner_count() as u32;
        let place = |corner| {
            let point = mesh.points()[topology.point(corner) as usize];
            Vec3::from(point).as_dvec3()
        };
        let mut sums = vec![DVec3::ZERO; mesh.corner_count()];
        for corner in corners.clone() {
            let next = place(topology.next(corner)) - place(corner);
            let previous = place(topology.previous(corner)) - place(corner);
            if next.length_squared() * previous.length_squared() > 0.0 {
                let normal = Vec3::from(flat[topology.face(corner) as usize]).as_dvec3();
                sums[joined.find(corner) as usize] += normal * next.angle_between(previous);
            }
        }
        let normals = corners.map(|corner| {
            let face = topology.face(corner) as usize;
            let sum = sums[joined.find(corner) as usize].try_normalize();
            match sum.filter(|_| mesh.is_smooth(face)) {
                Some(sum) => sum.as_vec3().into(),
                None => flat[face],
            }
        });
        normals.collect()
    }

    /// Around the tips there are more faces than are compared one by one.
    #[test]
    fn points_with_many_faces_are_like_those_with_few() {
        for segments in [5, 16, 17, 90] {
            let shape = crate::shapes::Shape::Cone {
                radius: 1.0,
                height: 0.4,
                segments,
            };
            let mesh = shape.mesh().unwrap();
            let count = mesh.face_count();
            for smooth in [
                vec![true; count],
                (0..count).map(|face| face % 7 != 0).collect(),
            ] {
                let mesh = mesh.clone().with_smooth(smooth).unwrap();
                let tip = mesh.point_count() as u32 - 1;
                let sharp = (0..segments).step_by(5).map(|it| ([it, tip], Look::Sharp));
                let sharp = mesh.clone().with_edge_looks(sharp.collect());
                for mesh in [mesh, sharp.unwrap()] {
                    let normals = RenderBuffers::from_mesh(&mesh).normals;
                    let wanted = normals_by_topology(&mesh);
                    assert_eq!(normals, wanted.as_flattened());
                    let curved = curved_normals(&mesh).unwrap();
                    assert_eq!(curved, wanted);
                }
            }
        }
    }

    #[test]
    fn cube_buffers_have_the_expected_sizes() {
        let buffers = RenderBuffers::from_mesh(&cube(1.0).unwrap());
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
        let buffers = RenderBuffers::from_mesh(&smooth);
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
        let flat = RenderBuffers::from_mesh(&cube);
        let smooth = cube.with_smooth(vec![true; 6]).unwrap();
        assert_eq!(RenderBuffers::from_mesh(&smooth), flat);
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
            RenderBuffers::from_mesh(&mesh).normals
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
            let normals = RenderBuffers::from_mesh(mesh).normals;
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
        let buffers = RenderBuffers::from_mesh(&cube(1.0).unwrap());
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
        let buffers = RenderBuffers::from_mesh(&mesh);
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
        let buffers = RenderBuffers::from_mesh(&mesh);
        assert_eq!(vertex(&buffers.normals, 0), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_face_without_area_still_gets_a_unit_normal() {
        let points = vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
        let mesh = MeshData::new(points, vec![0, 3], vec![0, 1, 2]).unwrap();
        let buffers = RenderBuffers::from_mesh(&mesh);
        assert_eq!(vertex(&buffers.normals, 0), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn an_empty_mesh_gives_empty_buffers() {
        let mesh = MeshData::new(vec![], vec![0], vec![]).unwrap();
        assert_eq!(RenderBuffers::from_mesh(&mesh), RenderBuffers::default());
    }
}
