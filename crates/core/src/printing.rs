//! Whether the model can be printed in 3D as it is, where it cannot, and what would help. Looks at
//! what an export of everything visible would write.
//!
//! What a slicer does by itself is no flaw: objects that stand in each other become one body, and
//! the lowest point comes down to the plate.

mod crossing;
mod places;
mod repairs;
mod scene;
mod skin;
#[cfg(test)]
mod tests;
mod walls;

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::command::Command;
use crate::document::{Document, MeshId, ObjectId};
use crate::error::CoreError;
use crate::shapes::SIZE_RANGE;
use places::Place;
use scene::Scene;
use skin::Skin;

/// What is printed with.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "catalog", derive(schemars::JsonSchema))]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PrintOptions {
    /// Width, depth and height of what the printer has room for, in metres.
    pub plate: [f32; 3],
    /// Thinner walls than this are reported, in metres.
    pub thinnest: f32,
}

impl Default for PrintOptions {
    fn default() -> Self {
        Self {
            plate: [0.22, 0.22, 0.25],
            thinnest: 0.001,
        }
    }
}

impl PrintOptions {
    /// Refuses sizes that no model can have.
    pub(crate) fn checked(self) -> Result<Self, CoreError> {
        let (min, max) = (*SIZE_RANGE.start(), *SIZE_RANGE.end());
        let mut lengths = self.plate.into_iter().chain([self.thinnest]);
        match lengths.all(|length| (min..=max).contains(&length)) {
            true => Ok(self),
            false => Err(CoreError::ValueOutOfRange { min, max }),
        }
    }
}

/// What stands in the way of a good print, in the order in which it is best put right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum PrintFlaw {
    /// All together it does not fit on the plate.
    TooLarge,
    /// The surface has openings, so that nobody can say what is inside.
    Open,
    /// Faces show their back to the outside.
    Turned,
    /// An object passes through itself.
    Crossing,
    /// A wall is thinner than asked for.
    Thin,
    /// Something hangs in the air, or leans over by more than 45 degrees, and needs a support.
    Hanging,
}

impl PrintFlaw {
    /// With the others a print may still turn out well.
    fn is_serious(self) -> bool {
        matches!(self, Self::TooLarge | Self::Open | Self::Turned)
    }
}

/// One place to look at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PrintPlace {
    pub object: ObjectId,
    /// The first one of its lines in the marks, and how many.
    pub lines: [u32; 2],
    /// The same of its triangles.
    pub triangles: [u32; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PrintFinding {
    pub flaw: PrintFlaw,
    /// It has to be put right. Otherwise a print may still turn out well.
    pub is_serious: bool,
    /// Where it was found.
    pub objects: Vec<ObjectId>,
    /// In how many places.
    pub count: u32,
    /// How thick the thinnest wall is, in metres, or how much hangs in the air, in square metres.
    /// `null` for the others.
    pub amount: Option<f64>,
    /// What helps, the best first. Each was tried on a copy; some objects may be left out because
    /// it does not help them.
    pub repairs: Vec<Command>,
    /// The first ones to look at, at most a hundred.
    pub places: Vec<PrintPlace>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PrintReport {
    /// Width, depth and height of all together, in metres.
    pub size: [f64; 3],
    /// How thick the thinnest wall is, in metres; `null` if there is none that could be measured.
    pub thinnest: Option<f64>,
    /// Objects that are open somewhere: what is thin or hangs in the air is not known of them.
    pub unmeasured: Vec<ObjectId>,
    /// At most one for each flaw. None at all: it can be printed.
    pub findings: Vec<PrintFinding>,
}

/// A report, and the lines and triangles in the world that show where.
#[derive(Debug, Clone, PartialEq)]
pub struct PrintCheck {
    pub report: PrintReport,
    pub lines: Vec<[[f32; 3]; 2]>,
    pub triangles: Vec<[[f32; 3]; 3]>,
}

const MOST_PLACES: usize = 100;

impl Document {
    /// `tell` hears now and then how much is done, from 0 to 1.
    pub fn check_print(
        &self,
        options: &PrintOptions,
        tell: &dyn Fn(f32),
    ) -> Result<PrintCheck, CoreError> {
        let options = options.checked()?;
        // How the time is divided between the steps.
        let from_to = |from: f32, to: f32| move |part: f32| tell(from + (to - from) * part);
        let scene = self.printed(&from_to(0.0, 0.3))?;
        let cuts = crossing::cuts(&scene, &from_to(0.35, 0.55));
        let walls = walls::walls(&scene, f64::from(options.thinnest), &from_to(0.55, 0.9));

        let mut check = Builder::new(&scene);
        let fit = factor_to_fit(scene.size, options.plate);
        let factor = if fit < 1.0 {
            repairs::factor_for(fit)
        } else {
            1.0
        };
        if fit < 1.0 {
            let ids = scene.parts.iter().map(|part| part.object).collect();
            let smaller = repairs::smaller(self, &scene, factor);
            check.add_whole(PrintFlaw::TooLarge, ids, smaller.into_iter().collect());
        }
        check.add(PrintFlaw::Open, places::openings(&scene), None);
        check.add(PrintFlaw::Turned, places::wrong_ones(&scene), None);
        let crossings = places::crossings(&scene, &cuts, &walls.inner);
        check.add(PrintFlaw::Crossing, crossings, None);
        let (thin, thicknesses): (Vec<_>, Vec<_>) =
            places::thin_ones(&scene, &walls.thin).into_iter().unzip();
        let least = thicknesses.first().copied();
        check.add(PrintFlaw::Thin, thin, least);
        let hanging = places::hanging_ones(&scene, &walls.hanging);
        let area = hanging.iter().map(|place| place.weight).sum();
        check.add(PrintFlaw::Hanging, hanging, Some(area));

        for finding in &mut check.findings {
            tell(0.9);
            let (objects, found) = (&finding.objects, &mut finding.repairs);
            match finding.flaw {
                PrintFlaw::Open => *found = repairs::closed(self, &scene, objects, factor),
                PrintFlaw::Turned => found.extend(repairs::turned(self, &scene, objects)),
                PrintFlaw::Crossing => found.extend(repairs::joined(self, objects)),
                PrintFlaw::TooLarge | PrintFlaw::Thin | PrintFlaw::Hanging => {}
            }
        }
        tell(1.0);
        let least = least.or(walls.least.is_finite().then_some(walls.least));
        let parts = scene.parts.iter();
        let open = parts.filter(|part| part.skin.is_closed.contains(&false));
        Ok(PrintCheck {
            report: PrintReport {
                size: scene.size.into(),
                thinnest: least,
                unmeasured: open.map(|part| part.object).collect(),
                findings: check.findings,
            },
            lines: check.lines,
            triangles: check.triangles,
        })
    }

    /// What an export writes.
    fn printed(&self, tell: &dyn Fn(f32)) -> Result<Scene, CoreError> {
        let ids = self.exported(None)?;
        let mut meshes: BTreeMap<MeshId, Option<Rc<Skin>>> = BTreeMap::new();
        let count = ids.len();
        let mut parts = Vec::with_capacity(count);
        for (number, id) in ids.into_iter().enumerate() {
            tell(number as f32 / count as f32);
            let shape = self.evaluated(id)?;
            let skin = meshes
                .entry(shape.id)
                .or_insert_with(|| Skin::of(shape.mesh).map(Rc::new));
            let transform = self.object(id)?.transform;
            parts.extend(skin.clone().map(|skin| (id, skin, transform)));
        }
        Scene::of(parts).ok_or(CoreError::NothingToExport)
    }
}

/// Whether something as large as `size` has room in the printer, turned on its plate if need be.
/// Both along X, Y and Z, in metres.
pub fn fits_plate(size: [f32; 3], plate: [f32; 3]) -> bool {
    factor_to_fit(size.map(f64::from).into(), plate) >= 1.0
}

/// By how much everything has to be resized to fill the plate, which may also be turned.
fn factor_to_fit(size: DVec3, plate: [f32; 3]) -> f64 {
    let [width, depth, height] = plate.map(f64::from);
    // What is as large as the plate to the last digit fits.
    let share = |room: f64, size: f64| room * (1.0 + 1e-5) / size.max(f64::MIN_POSITIVE);
    let straight = share(width, size.x).min(share(depth, size.y));
    let turned = share(width, size.y).min(share(depth, size.x));
    straight.max(turned).min(share(height, size.z))
}

/// Collects the marks of all findings one after the other.
struct Builder<'a> {
    scene: &'a Scene,
    findings: Vec<PrintFinding>,
    lines: Vec<[[f32; 3]; 2]>,
    triangles: Vec<[[f32; 3]; 3]>,
}

impl<'a> Builder<'a> {
    fn new(scene: &'a Scene) -> Self {
        Self {
            scene,
            findings: vec![],
            lines: vec![],
            triangles: vec![],
        }
    }

    /// About all of the model.
    fn add_whole(&mut self, flaw: PrintFlaw, objects: Vec<ObjectId>, repairs: Vec<Command>) {
        self.findings.push(PrintFinding {
            flaw,
            is_serious: flaw.is_serious(),
            objects,
            count: 1,
            amount: None,
            repairs,
            places: vec![],
        });
    }

    /// Nothing if there are no places.
    fn add(&mut self, flaw: PrintFlaw, places: Vec<Place>, amount: Option<f64>) {
        if places.is_empty() {
            return;
        }
        let parts: BTreeSet<_> = places.iter().map(|place| place.part).collect();
        let object = |part: usize| self.scene.parts[part].object;
        let finding = PrintFinding {
            flaw,
            is_serious: flaw.is_serious(),
            objects: parts.into_iter().map(object).collect(),
            count: places.len() as u32,
            amount,
            repairs: vec![],
            places: vec![],
        };
        let middle = self.scene.middle;
        let world = |place: DVec3| (middle + place).as_vec3().to_array();
        let mut marks = vec![];
        for place in places.into_iter().take(MOST_PLACES) {
            let (line, triangle) = (self.lines.len(), self.triangles.len());
            self.lines
                .extend(place.lines.iter().map(|line| line.map(world)));
            let triangles = place.triangles.iter();
            self.triangles
                .extend(triangles.map(|triangle| triangle.map(world)));
            marks.push(PrintPlace {
                object: object(place.part),
                lines: [line as u32, place.lines.len() as u32],
                triangles: [triangle as u32, place.triangles.len() as u32],
            });
        }
        self.findings.push(PrintFinding {
            places: marks,
            ..finding
        });
    }
}
