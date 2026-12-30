//! Which material the faces have: what tools make of it, and who gets it.

use std::collections::BTreeMap;

use super::sharp::{carry_out, marked_block, middle, uses};
use super::*;

/// Every face with a slot of its own side of the cube, counted from 1.
fn painted_block() -> Session {
    let block = marked_block();
    let mesh = mesh(&block);
    let slots = mesh
        .faces()
        .map(|face| side_at(middle(mesh, face)).unwrap());
    let slots = slots.collect();
    let painted = mesh.clone().with_slots(slots).unwrap();
    edit(painted, Transform::default())
}

/// On which side of a cube of 1 m that stands on the ground a place lies.
pub(super) fn side_at([x, y, z]: [f32; 3]) -> Option<u16> {
    let places = [x - 0.5, x + 0.5, y - 0.5, y + 0.5, z - 1.0, z];
    let side = places.iter().position(|place| place.abs() < 1e-4)?;
    let is_inside = x.abs() < 0.501 && y.abs() < 0.501 && (z - 0.5).abs() < 0.501;
    is_inside.then_some(side as u16 + 1)
}

/// The side in which a whole face lies.
pub(super) fn side_of(mesh: &MeshData, face: &[u32]) -> Option<u16> {
    let side = side_at(middle(mesh, face))?;
    let mut corners = face.iter().map(|&point| mesh.points()[point as usize]);
    let is_there = |[x, y, z]: [f32; 3]| {
        let places = [x - 0.5, x + 0.5, y - 0.5, y + 0.5, z - 1.0, z];
        places[usize::from(side) - 1].abs() < 1e-4
    };
    corners.all(is_there).then_some(side)
}

#[test]
fn no_tool_forgets_the_material_of_a_face() {
    let block = painted_block();
    let mut wrong = vec![];
    for (before, tool, _) in uses() {
        let mut session = block.clone();
        if let Some(before) = before {
            carry_out(&mut session, before);
        }
        carry_out(&mut session, tool);
        let name = session.history().undo.unwrap().name();
        // Three of them paint, and with the other one a side takes the place of the opposite one.
        if matches!(
            name,
            "mesh.setMaterial" | "mesh.setTexture" | "mesh.setSavedMaterial" | "mesh.symmetrize"
        ) {
            continue;
        }
        let document = session.document();
        for (_, mesh) in document.meshes() {
            for (number, face) in mesh.faces().enumerate() {
                let slot = mesh.slot(number);
                match side_of(mesh, face) {
                    Some(side) if side != slot => {
                        let place = middle(mesh, face);
                        wrong.push(format!("{name}: {slot} instead of {side} at {place:?}"));
                    }
                    None if slot == 0 => wrong.push(format!("{name}: a face without any")),
                    _ => {}
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Faces by the places of their corners. `None` if two are in the same place.
fn all_faces(mesh: &MeshData) -> Option<BTreeMap<Vec<[u32; 3]>, u16>> {
    let mut faces = BTreeMap::new();
    for (number, face) in mesh.faces().enumerate() {
        let corners = face.iter().map(|&point| mesh.points()[point as usize]);
        let mut corners: Vec<_> = corners
            .map(|at| at.map(|it| (it + 0.0).to_bits()))
            .collect();
        corners.sort_unstable();
        if faces.insert(corners, mesh.slot(number)).is_some() {
            return None;
        }
    }
    Some(faces)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: ProptestConfig::default().cases.max(400), failure_persistence: None, ..Default::default() })]

    /// Whatever a tool does: a face that is still there has the material that it had, and no other
    /// one has a material that was not there.
    #[test]
    fn faces_that_stay_keep_their_material(
        shape in 0..6_usize,
        slots in prop::collection::vec(1..5_u16, 1..40),
        steps in prop::collection::vec((any_elements(), any_tool()), 1..5),
    ) {
        let start = all_meshes().swap_remove(shape);
        let slots = slots.iter().copied().cycle().take(start.face_count());
        let start = start.with_slots(slots.collect()).unwrap();
        let mut session = edit(start, Transform::default());
        for ((kind, picks), tool) in steps {
            if let Some(elements) = choose(mesh(&session), kind, &picks) {
                select(&mut session, elements);
            }
            let before = mesh(&session).clone();
            let name = tool.name();
            if session.execute(tool).is_err() {
                continue;
            }
            check(session.document());
            let after = mesh(&session);
            if after.face_count() > 1000 {
                break;
            }
            let known: HashSet<_> = (0..before.face_count()).map(|face| before.slot(face)).collect();
            let has_known = (0..after.face_count()).all(|face| {
                let slot = after.slot(face);
                slot == 0 || known.contains(&slot)
            });
            prop_assert!(has_known, "{name}");
            // One side takes the place of the other.
            if name == "mesh.symmetrize" {
                continue;
            }
            let (Some(old), Some(new)) = (all_faces(&before), all_faces(after)) else {
                break;
            };
            for (place, slot) in &new {
                if let Some(was) = old.get(place) {
                    prop_assert_eq!(was, slot, "{}", name);
                }
            }
        }
    }
}
