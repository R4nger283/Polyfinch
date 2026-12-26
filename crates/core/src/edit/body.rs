//! A mesh as bare triangles whose points are one wherever they lie in the same place. That is how
//! a 3D printer sees it, and whoever calculates with solid bodies.

use std::collections::HashMap;

use glam::DVec3;

use super::facing::wrong_faces_of;
use super::space::{area_normal, exact};
use super::topology::Topology;
use crate::mesh::MeshData;
use crate::triangulate::triangulate;

pub(crate) struct Body<'a> {
    pub mesh: &'a MeshData,
    /// Points in the same place are one.
    pub points: Vec<DVec3>,
    /// The point here for each one of the mesh.
    pub point_of: Vec<u32>,
    /// Without those that lose a side when their points are joined.
    pub triangles: Vec<[u32; 3]>,
    /// For every triangle the face that it is a part of.
    pub faces: Vec<u32>,
}

impl<'a> Body<'a> {
    pub fn of(mesh: &'a MeshData, place: impl Fn([f32; 3]) -> DVec3) -> Self {
        let mut points = vec![];
        let mut known = HashMap::with_capacity(mesh.point_count());
        let point_of: Vec<u32> = mesh
            .points()
            .iter()
            .map(|&point| {
                // Zero has two signs.
                let key = point.map(|value| (value + 0.0).to_bits());
                *known.entry(key).or_insert_with(|| {
                    points.push(place(point));
                    points.len() as u32 - 1
                })
            })
            .collect();
        let mut triangles = Vec::with_capacity(mesh.triangle_count());
        let mut faces = Vec::with_capacity(mesh.triangle_count());
        for (face, corners) in (0..).zip(mesh.faces()) {
            let places = corners.iter().map(|&point| mesh.points()[point as usize]);
            let places: Vec<_> = places.collect();
            let exact: Vec<_> = places.iter().map(|&place| exact(place)).collect();
            triangulate(&places, area_normal(&exact).to_array(), |part| {
                let part = part.map(|corner| point_of[corners[corner as usize] as usize]);
                let [a, b, c] = part;
                if a != b && b != c && a != c {
                    triangles.push(part);
                    faces.push(face);
                }
            });
        }
        Self {
            mesh,
            points,
            point_of,
            triangles,
            faces,
        }
    }

    /// The triangles as a mesh of their own, with the same numbers.
    pub fn as_mesh(&self) -> Option<MeshData> {
        let points = self.points.iter().map(|point| point.as_vec3().to_array());
        let corners = self.triangles.as_flattened().to_vec();
        let starts = (0..=self.triangles.len() as u32).map(|it| 3 * it).collect();
        MeshData::new(points.collect(), starts, corners).ok()
    }

    /// Which triangles show their back to the outside. `None` if none does.
    pub fn wrong_triangles(&self) -> Option<Vec<bool>> {
        let wrong = wrong_faces_of(&Topology::of(&self.as_mesh()?));
        wrong.contains(&true).then_some(wrong)
    }

    /// The triangles with those turned around.
    pub fn turned(&self, wrong: &[bool]) -> Vec<[u32; 3]> {
        let turn = |(&[a, b, c], &is_wrong): (&[u32; 3], &bool)| match is_wrong {
            true => [a, c, b],
            false => [a, b, c],
        };
        self.triangles.iter().zip(wrong).map(turn).collect()
    }
}
