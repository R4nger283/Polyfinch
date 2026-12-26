//! Whether the model can be printed in 3D, in words and measures for somebody who cannot see it.

use polyfinch_core::{Command, ObjectId, PrintCheck, PrintFinding, PrintFlaw, PrintPlace};
use serde::Serialize;
use serde_json::Value;

use crate::problem::Problem;
use crate::summary::{Reader, tidy};

/// Of each finding; the others are only counted.
const MOST_PLACES: usize = 10;

type Vector = [f64; 3];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckView {
    /// Also if something was found with which a print may still turn out well.
    can_be_printed: bool,
    /// Of all together.
    size: Vector,
    /// How thick the thinnest wall is.
    #[serde(skip_serializing_if = "Option::is_none")]
    thinnest: Option<f64>,
    findings: Vec<FindingView>,
    /// Open objects: nobody can say how thick their walls are and what of them hangs in the air.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    not_measured: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FindingView {
    flaw: PrintFlaw,
    about: &'static str,
    must_be_repaired: bool,
    objects: Vec<String>,
    count: u32,
    /// The first ones.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    places: Vec<PlaceView>,
    /// Steps for `run`, the best first. Each was tried on a copy of the scene.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    repairs: Vec<Value>,
}

/// The box around it.
#[derive(Serialize)]
struct PlaceView {
    object: String,
    middle: Vector,
    size: Vector,
}

/// What it means, and what helps if there is no command that does it alone.
fn about(flaw: PrintFlaw) -> &'static str {
    match flaw {
        PrintFlaw::TooLarge => "Larger than what the printer has room for.",
        PrintFlaw::Open => {
            "The surface has openings, so the printer cannot tell the inside from the outside."
        }
        PrintFlaw::Turned => "Faces are inside out: the printer may take the part for a hole.",
        PrintFlaw::Crossing => {
            "An object passes through itself. Most printer programs cope with it, but one solid \
             body is safer."
        }
        PrintFlaw::Thin => {
            "Walls so thin may break or not be printed at all. Make them thicker, or everything \
             larger with object.resizeWhole."
        }
        PrintFlaw::Hanging => {
            "Nothing is below it. The printer program can add supports, or turn the model so that \
             another side is down."
        }
    }
}

impl CheckView {
    /// `step` says how `run` wants a command.
    pub fn of(
        check: &PrintCheck,
        reader: &Reader,
        step: impl Fn(&Command) -> Result<Value, Problem>,
    ) -> Result<Self, Problem> {
        let report = &check.report;
        let names = |ids: &[ObjectId]| ids.iter().map(|id| reader.name(*id)).collect();
        let is_known = report.unmeasured.is_empty();
        let mut findings = Vec::with_capacity(report.findings.len());
        for finding in &report.findings {
            let PrintFinding { flaw, places, .. } = finding;
            let places = places.iter().take(MOST_PLACES);
            findings.push(FindingView {
                flaw: *flaw,
                about: about(*flaw),
                must_be_repaired: finding.is_serious,
                objects: names(&finding.objects),
                count: finding.count,
                places: places.map(|place| place_of(check, place, reader)).collect(),
                repairs: finding
                    .repairs
                    .iter()
                    .map(&step)
                    .collect::<Result<_, _>>()?,
            });
        }
        Ok(Self {
            can_be_printed: is_known && !report.findings.iter().any(|it| it.is_serious),
            size: report.size.map(|side| tidy(side as f32)),
            thinnest: report.thinnest.map(|wall| tidy(wall as f32)),
            findings,
            not_measured: names(&report.unmeasured),
        })
    }
}

fn place_of(check: &PrintCheck, place: &PrintPlace, reader: &Reader) -> PlaceView {
    let part = |[first, count]: [u32; 2]| first as usize..(first + count) as usize;
    let lines = check.lines[part(place.lines)].iter().flatten();
    let corners = check.triangles[part(place.triangles)].iter().flatten();
    let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for point in lines.chain(corners) {
        for axis in 0..3 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    let of_axes =
        |value: fn(f32, f32) -> f32| [0, 1, 2].map(|axis| tidy(value(min[axis], max[axis])));
    PlaceView {
        object: reader.name(place.object),
        middle: of_axes(|min, max| (min + max) / 2.0),
        size: of_axes(|min, max| max - min),
    }
}
