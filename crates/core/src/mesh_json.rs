//! How geometry looks inside a command: `{ "points": [[x, y, z], …], "faces": [[0, 1, 2], …] }`.
//! People and other programs can read and write it, and every `f32` survives.

use serde::de::{DeserializeSeed, Deserializer, Error, SeqAccess, Visitor};
use serde::ser::{SerializeStruct, Serializer};
use serde::{Deserialize, Serialize};

use crate::mesh::{Look, MeshData, MeshError};
use crate::text::Text;
use crate::unwrap::Laid;

/// Points and the faces between them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "catalog",
    derive(schemars::JsonSchema),
    schemars(rename = "MeshData")
)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "MeshData"))]
pub(crate) struct MeshArrays {
    /// In metres, in the object's own space: Z is up, the front faces -Y.
    points: Vec<[f32; 3]>,
    /// The points of each face by their place in `points`, counted from 0. Three or more, all
    /// different, counter-clockwise when seen from outside.
    #[cfg_attr(feature = "catalog", schemars(with = "Vec<Vec<u32>>"))]
    #[cfg_attr(test, ts(type = "Array<Array<number>>"))]
    faces: Faces,
    /// Edges that belong to no face, as pairs of points.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<[u32; 2]>>"))]
    edges: Vec<[u32; 2]>,
    /// The faces, counted from 0, that are shown as parts of a curved surface.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<u32>>"))]
    smooth: Vec<u32>,
    /// Edges of faces, as pairs of points, at which a curved surface ends as if there was a
    /// crease.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<[u32; 2]>>"))]
    sharp: Vec<[u32; 2]>,
    /// Edges of faces, as pairs of points, across which a curved surface goes on however much it
    /// bends there. Of all others, those that bend by more than 50 degrees look sharp.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<[u32; 2]>>"))]
    soft: Vec<[u32; 2]>,
    /// Edges of faces, as pairs of points, at which the surface is cut open when it is laid out flat
    /// for a picture. If there are any, it is cut nowhere else.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<[u32; 2]>>"))]
    seams: Vec<[u32; 2]>,
    /// For every face which place in the list of materials of its object it has, counted from 0.
    /// Left out if all have the first.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<u16>>"))]
    slots: Vec<u16>,
    /// Where every corner of every face lies on the pictures of the materials, in the order of
    /// `faces`: to the right and upwards. The material says how large its picture is there. Left
    /// out if no picture was laid on it.
    #[serde(default)]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<[f32; 2]>>"))]
    uvs: Vec<[f32; 2]>,
    /// How these places have come about, if one cannot see it: not since somebody has moved some.
    #[serde(default)]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    #[cfg_attr(test, ts(optional))]
    laid: Option<Laid>,
    /// What is painted on every point, over the colour of the material: red, green, blue and how
    /// much it covers, each from 0 to 255. Between the points the colours go over into each other.
    /// Left out if nothing is painted.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<[u8; 4]>>"))]
    paint: Vec<[u8; 4]>,
    /// What it was written from, so that the words can still be changed.
    #[serde(default)]
    #[cfg_attr(feature = "catalog", schemars(skip))]
    #[cfg_attr(test, ts(optional))]
    text: Option<Text>,
}

impl Serialize for MeshData {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        struct FaceList<'a>(&'a MeshData);
        impl Serialize for FaceList<'_> {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_seq(self.0.faces())
            }
        }

        let mut arrays = serializer.serialize_struct("MeshData", 12)?;
        arrays.serialize_field("points", self.points())?;
        arrays.serialize_field("faces", &FaceList(self))?;
        if !self.loose_edges().is_empty() {
            arrays.serialize_field("edges", self.loose_edges())?;
        }
        if self.has_smooth_faces() {
            let smooth = (0..self.face_count()).filter(|&face| self.is_smooth(face));
            arrays.serialize_field("smooth", &smooth.collect::<Vec<_>>())?;
        }
        for (name, look) in [("sharp", Look::Sharp), ("soft", Look::Soft)] {
            let edges: Vec<_> = self.edges_that_look(look).collect();
            if !edges.is_empty() {
                arrays.serialize_field(name, &edges)?;
            }
        }
        let seams: Vec<_> = self.seams().collect();
        if !seams.is_empty() {
            arrays.serialize_field("seams", &seams)?;
        }
        if self.slot_count() > 1 {
            let slots = (0..self.face_count()).map(|face| self.slot(face));
            arrays.serialize_field("slots", &slots.collect::<Vec<_>>())?;
        }
        if !self.uvs().is_empty() {
            arrays.serialize_field("uvs", self.uvs())?;
        }
        if let Some(laid) = self.laid_unseen() {
            arrays.serialize_field("laid", &laid)?;
        }
        if !self.coats().is_empty() {
            arrays.serialize_field("paint", self.coats())?;
        }
        if let Some(text) = self.text() {
            arrays.serialize_field("text", &**text)?;
        }
        arrays.end()
    }
}

impl<'de> Deserialize<'de> for MeshData {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let arrays = MeshArrays::deserialize(deserializer)?;
        let mut smooth = vec![false; arrays.faces.starts.len().saturating_sub(1)];
        for face in arrays.smooth {
            let mark = smooth.get_mut(face as usize);
            *mark.ok_or_else(|| D::Error::custom(MeshError::SmoothMismatch))? = true;
        }
        let text = arrays.text.map(Text::checked).transpose();
        let text = text.map_err(D::Error::custom)?;
        // Nothing gets around the checks that every `MeshData` has passed.
        Self::new(arrays.points, arrays.faces.starts, arrays.faces.corners)
            .and_then(|mesh| mesh.with_loose_edges(arrays.edges))
            .and_then(|mesh| mesh.with_smooth(smooth))
            .and_then(|mesh| match arrays.slots.is_empty() {
                true => Ok(mesh),
                false => mesh.with_slots(arrays.slots),
            })
            .and_then(|mesh| mesh.with_uvs_laid(arrays.uvs, arrays.laid))
            .and_then(|mesh| mesh.with_coats(arrays.paint))
            .and_then(|mesh| mesh.with_looks(arrays.sharp, arrays.soft))
            .and_then(|mesh| mesh.with_seams(arrays.seams))
            .map(|mesh| mesh.with_text(text.map(Into::into)))
            .map_err(D::Error::custom)
    }
}

/// Read straight into the compact form: a list of its own for each face would take several times
/// the memory.
struct Faces {
    starts: Vec<u32>,
    corners: Vec<u32>,
}

impl<'de> Deserialize<'de> for Faces {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FaceVisitor;
        impl<'de> Visitor<'de> for FaceVisitor {
            type Value = Faces;

            fn expecting(&self, text: &mut std::fmt::Formatter) -> std::fmt::Result {
                text.write_str("a list of faces")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut faces: A) -> Result<Faces, A::Error> {
                let mut read = Faces {
                    starts: vec![0],
                    corners: Vec::new(),
                };
                while faces
                    .next_element_seed(CornerSeed(&mut read.corners))?
                    .is_some()
                {
                    let end = u32::try_from(read.corners.len());
                    read.starts.push(end.map_err(A::Error::custom)?);
                }
                Ok(read)
            }
        }
        deserializer.deserialize_seq(FaceVisitor)
    }
}

/// Appends the corners of one face.
struct CornerSeed<'a>(&'a mut Vec<u32>);

impl<'de> DeserializeSeed<'de> for CornerSeed<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for CornerSeed<'_> {
    type Value = ();

    fn expecting(&self, text: &mut std::fmt::Formatter) -> std::fmt::Result {
        text.write_str("a list of points")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut corners: A) -> Result<(), A::Error> {
        while let Some(corner) = corners.next_element()? {
            self.0.push(corner);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::Shape;

    #[test]
    fn a_triangle_is_easy_to_read_and_write() {
        let json = r#"{"points":[[0.0,0.0,0.0],[1.5,0.0,0.0],[0.0,0.1,0.0]],"faces":[[0,1,2]]}"#;
        let mesh: MeshData = serde_json::from_str(json).unwrap();
        assert_eq!((mesh.point_count(), mesh.face_count()), (3, 1));
        assert_eq!(serde_json::to_string(&mesh).unwrap(), json);
    }

    #[test]
    fn every_coordinate_survives_bit_by_bit() {
        // A journal must give the same model again. Steps through all exponents of f32.
        let values = (0..400_000_u32).map(|step| f32::from_bits(step.wrapping_mul(10_737)));
        let mut points: Vec<[f32; 3]> = values
            .filter(|value| value.is_finite())
            .map(|value| [value, -value, value])
            .collect();
        points.push([f32::MIN_POSITIVE, f32::MAX, f32::from_bits(1)]);
        let mesh = MeshData::new(points, vec![0], vec![]).unwrap();
        let json = serde_json::to_string(&mesh).unwrap();
        let back: MeshData = serde_json::from_str(&json).unwrap();
        let bits = |mesh: &MeshData| -> Vec<u32> {
            mesh.points()
                .iter()
                .flatten()
                .map(|v| v.to_bits())
                .collect()
        };
        assert!(bits(&back) == bits(&mesh));
    }

    #[test]
    fn loose_edges_and_smooth_faces_come_along() {
        let json = concat!(
            r#"{"points":[[0.0,0.0,0.0],[1.0,0.0,0.0],[0.0,1.0,0.0],[0.0,0.0,1.0]],"#,
            r#""faces":[[0,1,2],[0,2,3]],"edges":[[1,3]],"smooth":[1]}"#
        );
        let mesh: MeshData = serde_json::from_str(json).unwrap();
        assert_eq!((mesh.is_smooth(0), mesh.is_smooth(1)), (false, true));
        assert_eq!(serde_json::to_string(&mesh).unwrap(), json);
        let wrong = json.replace(r#""smooth":[1]"#, r#""smooth":[2]"#);
        assert!(serde_json::from_str::<MeshData>(&wrong).is_err());
    }

    #[test]
    fn edges_with_a_look_come_along() {
        let json = concat!(
            r#"{"points":[[0.0,0.0,0.0],[1.0,0.0,0.0],[0.0,1.0,0.0],[0.0,0.0,1.0]],"#,
            r#""faces":[[0,1,2],[0,2,3]],"smooth":[0,1],"sharp":[[0,2]],"soft":[[0,1],[2,3]]}"#
        );
        let mesh: MeshData = serde_json::from_str(json).unwrap();
        assert_eq!(mesh.edge_look(2, 0), Some(Look::Sharp));
        assert_eq!(serde_json::to_string(&mesh).unwrap(), json);
        for wrong in ["[[0,4]]", "[[1,1]]", "[[0,1,2]]", "[0]"] {
            let json = json.replace("[[0,2]]", wrong);
            assert!(serde_json::from_str::<MeshData>(&json).is_err(), "{wrong}");
        }
    }

    #[test]
    fn seams_come_along() {
        let json = concat!(
            r#"{"points":[[0.0,0.0,0.0],[1.0,0.0,0.0],[0.0,1.0,0.0],[0.0,0.0,1.0]],"#,
            r#""faces":[[0,1,2],[0,2,3]],"sharp":[[0,2]],"seams":[[0,1],[0,2]]}"#
        );
        let mesh: MeshData = serde_json::from_str(json).unwrap();
        assert_eq!(mesh.seams().collect::<Vec<_>>(), [[0, 1], [0, 2]]);
        assert_eq!(serde_json::to_string(&mesh).unwrap(), json);
        let wrong = json.replace("[[0,1],[0,2]]", "[[0,4]]");
        assert!(serde_json::from_str::<MeshData>(&wrong).is_err());
    }

    #[test]
    fn paint_comes_along() {
        let json = concat!(
            r#"{"points":[[0.0,0.0,0.0],[1.0,0.0,0.0],[0.0,1.0,0.0]],"faces":[[0,1,2]],"#,
            r#""paint":[[255,0,0,255],[0,0,0,0],[1,2,3,4]]}"#
        );
        let mesh: MeshData = serde_json::from_str(json).unwrap();
        assert_eq!(mesh.coats()[2], [1, 2, 3, 4]);
        assert_eq!(serde_json::to_string(&mesh).unwrap(), json);
        for wrong in ["[[255,0,0,255]]", "[[0,0,0],[0,0,0],[0,0,0]]", "[0,0,256]"] {
            let json = json.replace("[[255,0,0,255],[0,0,0,0],[1,2,3,4]]", wrong);
            assert!(serde_json::from_str::<MeshData>(&json).is_err(), "{wrong}");
        }
    }

    #[test]
    fn places_in_a_picture_come_along() {
        let json = concat!(
            r#"{"points":[[0.0,0.0,0.0],[1.0,0.0,0.0],[0.0,1.0,0.0]],"faces":[[0,1,2]],"#,
            r#""uvs":[[0.0,0.0],[0.1,-2.0],[1.5,1.0]]}"#
        );
        let mesh: MeshData = serde_json::from_str(json).unwrap();
        assert_eq!(mesh.uvs()[1], [0.1, -2.0]);
        assert_eq!(serde_json::to_string(&mesh).unwrap(), json);
        let laid = r#""laid":{"layout":"square","byHand":false}}"#;
        let json_with_more = format!("{},{laid}", json.strip_suffix('}').unwrap());
        let more: MeshData = serde_json::from_str(&json_with_more).unwrap();
        assert_ne!(more, mesh);
        assert_eq!(serde_json::to_string(&more).unwrap(), json_with_more);
        for wrong in ["[[0.0,0.0]]", "[[0,0],[0,0],[0,1e99]]", "[0,0,0]"] {
            let json = json.replace("[[0.0,0.0],[0.1,-2.0],[1.5,1.0]]", wrong);
            assert!(serde_json::from_str::<MeshData>(&json).is_err(), "{wrong}");
        }
    }

    #[test]
    fn faces_keep_their_corners_and_bad_ones_are_refused() {
        let cone = Shape::Cone {
            radius: 1.0,
            height: 2.0,
            segments: 7,
        };
        let mesh = cone.mesh().unwrap();
        let json = serde_json::to_string(&mesh).unwrap();
        assert_eq!(serde_json::from_str::<MeshData>(&json).unwrap(), mesh);

        for faces in [
            "[[0,1]]",
            "[[0,1,1]]",
            "[[0,1,3]]",
            "[[0,1,-2]]",
            "[0,1,2]",
            "3",
        ] {
            let json = format!(r#"{{"points":[[0,0,0],[1,0,0],[0,1,0]],"faces":{faces}}}"#);
            assert!(serde_json::from_str::<MeshData>(&json).is_err(), "{faces}");
        }
        for points in ["[[0,0]]", "[[0,0,1e99]]", r#"[["a",0,0]]"#, "null"] {
            let json = format!(r#"{{"points":{points},"faces":[]}}"#);
            assert!(serde_json::from_str::<MeshData>(&json).is_err(), "{points}");
        }
    }
}
