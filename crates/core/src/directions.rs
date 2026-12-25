//! Which way every face looks, for the short lines in the window.

use glam::{DVec3, Vec3};

use crate::document::{Document, MeshId};
use crate::error::CoreError;
use crate::mesh::MeshData;

/// Flat arrays for the graphics card in the mesh's own space, three numbers for each face.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FaceDirections {
    /// The centre of the area.
    pub middles: Vec<f32>,
    /// Where the front looks, as long as the face has square metres. So the viewer can also tell
    /// how large a face is after its object was stretched. Zero for faces without area.
    pub areas: Vec<f32>,
}

impl Document {
    /// `id` comes from [`Document::evaluated`]. Smooth faces answer like flat ones.
    pub fn face_directions(&self, id: MeshId) -> Result<FaceDirections, CoreError> {
        Ok(FaceDirections::of(self.evaluated_mesh(id)?.mesh))
    }
}

impl FaceDirections {
    fn of(mesh: &MeshData) -> Self {
        let mut directions = Self {
            middles: Vec::with_capacity(3 * mesh.face_count()),
            areas: Vec::with_capacity(3 * mesh.face_count()),
        };
        let place = |&point: &u32| Vec3::from(mesh.points()[point as usize]).as_dvec3();
        for corners in mesh.faces() {
            let (middle, area) = middle_and_area(corners.iter().map(place));
            directions.middles.extend(middle.as_vec3().to_array());
            directions.areas.extend(area.as_vec3().to_array());
        }
        directions
    }
}

/// Adds up the triangles between the first corner and every side. Those that lie outside of a
/// hollow outline count negative, so the sums are right for every shape.
fn middle_and_area(corners: impl Iterator<Item = DVec3> + Clone) -> (DVec3, DVec3) {
    let Some(origin) = corners.clone().next() else {
        return (DVec3::ZERO, DVec3::ZERO);
    };
    // Relative to a corner, so that small faces far away keep their precision.
    let sides = corners.clone().map(|corner| corner - origin);
    let triangles = || sides.clone().zip(sides.clone().skip(1));
    let area = triangles().map(|(a, b)| a.cross(b)).sum::<DVec3>() / 2.0;
    let Some(facing) = area.try_normalize() else {
        let count = corners.clone().count() as f64;
        return (origin + sides.sum::<DVec3>() / count, DVec3::ZERO);
    };
    let weighted = triangles().map(|(a, b)| (a + b) * a.cross(b).dot(facing));
    let middle = weighted.sum::<DVec3>() / (6.0 * area.length());
    (origin + middle, area)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::CoreError;
    use crate::render::RenderBuffers;
    use crate::shapes::{Shape, cube};

    fn face(points: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
        let corners = (0..points.len() as u32).collect();
        let mesh = MeshData::new(points.to_vec(), vec![0, points.len() as u32], corners).unwrap();
        let FaceDirections { middles, areas } = FaceDirections::of(&mesh);
        (middles.try_into().unwrap(), areas.try_into().unwrap())
    }

    fn assert_near(found: [f32; 3], expected: [f32; 3]) {
        let away = Vec3::from(found).distance(expected.into());
        assert!(away < 1e-5, "{found:?} instead of {expected:?}");
    }

    #[test]
    fn a_cube_looks_out_of_all_its_sides() {
        let directions = FaceDirections::of(&cube(2.0).unwrap());
        let (middles, areas) = (directions.middles.chunks(3), directions.areas.chunks(3));
        assert_eq!((middles.len(), areas.len()), (6, 6));
        for (middle, area) in middles.zip(areas) {
            let outwards = Vec3::from_slice(middle) - Vec3::Z;
            assert_near(area.try_into().unwrap(), (4.0 * outwards).into());
        }
    }

    #[test]
    fn many_corners_on_one_side_do_not_pull_the_middle_there() {
        let mut points = vec![[0.0, 0.0, 1.0], [4.0, 0.0, 1.0], [4.0, 2.0, 1.0]];
        points.extend((1..=8).map(|step| [4.0 - step as f32 * 0.01, 2.0, 1.0]));
        points.push([0.0, 2.0, 1.0]);
        let (middle, area) = face(&points);
        assert_near(middle, [2.0, 1.0, 1.0]);
        assert_near(area, [0.0, 0.0, 8.0]);
    }

    #[test]
    fn a_hollow_outline_has_its_real_area_and_middle() {
        // An L of three squares, begun at each of its corners.
        let outline = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 2.0, 0.0],
            [0.0, 2.0, 0.0],
        ];
        for start in 0..outline.len() {
            let mut points = outline;
            points.rotate_left(start);
            let (middle, area) = face(&points);
            assert_near(area, [0.0, 0.0, 3.0]);
            assert_near(middle, [2.5 / 3.0, 2.5 / 3.0, 0.0]);
        }
    }

    #[test]
    fn a_face_without_area_has_a_middle_but_looks_nowhere() {
        let (middle, area) = face(&[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]);
        assert_eq!((middle, area), ([1.0, 0.0, 0.0], [0.0; 3]));
    }

    #[test]
    fn small_faces_far_away_keep_their_direction() {
        let far = 1000.0;
        let (middle, area) = face(&[
            [far, far, far],
            [far + 0.001, far, far],
            [far + 0.001, far + 0.001, far],
        ]);
        assert!(middle.iter().all(|value| (value - far).abs() < 0.001));
        assert!(area[2] > 0.0 && area[0] == 0.0 && area[1] == 0.0);
    }

    #[test]
    fn it_agrees_with_what_is_drawn() {
        let shape = Shape::Torus {
            radius: 1.0,
            tube_radius: 0.3,
            segments: 12,
            tube_segments: 8,
        };
        let mesh = shape.mesh().unwrap();
        let areas = FaceDirections::of(&mesh).areas;
        let drawn = RenderBuffers::from_mesh(&mesh).unwrap();
        assert_eq!(areas.len(), 3 * mesh.face_count());
        for (corner, face) in (0..).step_by(4).zip(areas.chunks(3)) {
            let normal = Vec3::from_slice(&drawn.normals[3 * corner..]);
            assert!(Vec3::from_slice(face).normalize().dot(normal) > 0.999);
        }
    }

    #[test]
    fn an_unknown_mesh_is_refused_and_an_empty_one_has_none() {
        let id = MeshId(7);
        let refused = Document::default().face_directions(id);
        assert_eq!(refused, Err(CoreError::MeshNotFound(id)));
        let empty = MeshData::new(vec![], vec![0], vec![]).unwrap();
        assert_eq!(FaceDirections::of(&empty), FaceDirections::default());
    }
}
