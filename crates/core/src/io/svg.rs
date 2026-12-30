//! SVG: flat drawings, which become solid bodies. Only read.
//!
//! What counts is what the drawing shows: of an area that is partly covered by another one, only
//! the rest is left, and everything of one colour is one object. So a white shape on a black one
//! leaves a hole as soon as it is deleted. Lines with a width are areas too. Each colour stands a
//! little higher than the one before: that keeps them apart in one plain material as well, as in a
//! print. Where something can be seen through another colour, the two of them make a third one, as
//! on paper.
//!
//! `usvg` reads the file: it knows styles, units, basic shapes and references within the file. It
//! never gets to see another file: links and pictures are refused, scripts are nothing to it.

use std::collections::BTreeMap;
use std::mem;
use std::slice::from_ref;

use clipper2_rust::{ClipType, FillRule, Path64, Paths64, Point64, boolean_op_64};
use glam::DVec2;
use usvg::tiny_skia_path::{Path, PathSegment, PathStroker, Point, Transform as Placing};
use usvg::{ClipPath, Group, ImageHrefResolver, Node, Options, Paint, Tree, roxmltree};

use super::Format;
use super::draft::{Draft, MAX_TRIANGLES};
use super::finish::from_shown;
use super::problem::{ImportError, Loss};
use super::space::{Unit, UpAxis};
use crate::edit::{Outlines, Spot, Stencil, check_range};
use crate::material::{Color, MaterialLook};
use crate::pen::Pen;
use crate::transform::Transform;

pub(super) const FORMAT: Format = Format {
    id: "svg",
    extensions: &["svg"],
    // The file says its unit itself, see [`metres`].
    unit: Unit::Metre,
    up: UpAxis::Z,
    options: &[],
    read: Some(read),
    write: None,
    beside: None,
    pictures: false,
};

const PIXELS_PER_INCH: f64 = 96.0;
const INCH: f64 = 0.0254;
/// A length in one of these says how large something is in the world. Pixels do not: an icon of 24
/// of them is not meant to be a quarter of an inch.
const REAL_UNITS: [&str; 5] = ["mm", "cm", "in", "pt", "pc"];
/// So many metres long becomes the longer side of a drawing that does not say it: as long as a
/// ready-made shape.
const UNSAID: f64 = 1.0;

/// How thick the lowest colour becomes, as a part of the longer side of all of them.
const THICKNESS: f64 = 0.1;
/// By how much of this each colour is thicker than the one that comes before it in the file.
const RISE: f64 = 0.25;
/// By how much the last one is thicker than the first one at most.
const HIGHEST: f64 = 1.0;

/// A curve may be so far away from its straight pieces, as a part of the longer side of its path:
/// about 70 pieces around a circle.
const ROUGHNESS: f64 = 0.0005;
/// What is allowed even for a tiny path, as a part of the longer side of the drawing.
const FINEST: f64 = ROUGHNESS / 50.0;

/// Places are whole numbers while areas are cut, so many along the longer side of the drawing.
/// 32-bit numbers can tell all of them apart afterwards.
const STEPS: f64 = (1 << 22) as f64;

/// Elements within elements. Reading them goes down with them.
const MAX_DEPTH: u32 = 200;
/// Elements in the file, before references are followed; `usvg` stops at a million after that.
const MAX_ELEMENTS: u32 = 1_000_000;
/// Of all outlines together, after curves became straight pieces.
const MAX_POINTS: usize = 200_000;
/// How often outlines may cross each other or themselves: each time becomes a new point.
const MAX_CROSSINGS: usize = 1_000_000;
/// How many pairs of lines may be compared to find that out: a second or two.
const MAX_COMPARED: usize = 2_000_000_000;

/// So many colours may come from others that shine through. After that the upper one counts alone.
const MAX_BLENDS: usize = 500;

const TOO_DETAILED: ImportError = ImportError::TooDetailed { max: MAX_TRIANGLES };

fn read(bytes: &[u8], draft: &mut Draft) -> Result<(), ImportError> {
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::WrongFormat)?;
    let text = text.trim_start_matches('\u{feff}');
    if !text.trim_start().starts_with('<') {
        return Err(ImportError::WrongFormat);
    }
    let options = roxmltree::ParsingOptions {
        // Some programs write short names for addresses there. Files outside are not opened.
        allow_dtd: true,
        nodes_limit: MAX_ELEMENTS,
        entity_resolver: None,
    };
    let xml = roxmltree::Document::parse_with_options(text, options).map_err(|e| unread(&e))?;
    if xml.root_element().tag_name().name() != "svg" {
        return Err(ImportError::WrongFormat);
    }
    let options = Options {
        image_href_resolver: ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        dpi: PIXELS_PER_INCH as f32,
        max_depth: MAX_DEPTH,
        ..Options::default()
    };
    let tree = Tree::from_xmltree(&xml, &options).map_err(|error| match error {
        usvg::Error::ParsingFailed(error) => unread(&error),
        usvg::Error::ElementsLimitReached => TOO_DETAILED,
        // A drawing without a size.
        _ => ImportError::EmptyDrawing,
    })?;
    let metres = metres(&xml, &tree);
    let count = |name| {
        let elements = xml.descendants().filter(|it| it.is_element());
        elements.filter(|it| it.tag_name().name() == name).count()
    };
    draft.lose(Loss::Texts, count("text"));
    draft.lose(Loss::Pictures, count("image"));
    drop(xml);

    let size = tree.size();
    let mut drawing = Drawing {
        finest: f64::from(size.width().max(size.height())) * FINEST,
        ..Drawing::default()
    };
    drawing.look_at(tree.root(), &mut vec![])?;
    draft.lose(Loss::DrawingEffects, drawing.effects);
    drawing.build(metres, draft)
}

/// How long a pixel is.
fn metres(xml: &roxmltree::Document, tree: &Tree) -> f64 {
    let root = xml.root_element();
    let is_real = ["width", "height"].into_iter().any(|side| {
        let length = root.attribute(side).unwrap_or_default().trim_end();
        let length = length.to_ascii_lowercase();
        REAL_UNITS.iter().any(|unit| length.ends_with(unit))
    });
    let size = tree.size();
    match is_real {
        true => INCH / PIXELS_PER_INCH,
        false => UNSAID / f64::from(size.width().max(size.height())),
    }
}

/// The numbers of lines are only right for what does not come from a reference.
fn unread(error: &roxmltree::Error) -> ImportError {
    use roxmltree::Error;
    match error {
        Error::NodesLimitReached => TOO_DETAILED,
        Error::NoRootNode => ImportError::WrongFormat,
        Error::UnclosedRootNode | Error::UnexpectedEndOfStream => {
            ImportError::Incomplete { bytes: 0 }
        }
        _ => ImportError::BadLine {
            line: error.pos().row as usize,
        },
    }
}

/// An area of one ink, in pixels, with its y going up.
struct Shape {
    ink: usize,
    area: Filled,
    /// Only what lies in all of these can be seen: numbers in [`Drawing::clips`].
    clips: Vec<usize>,
}

/// From the lowest to the topmost.
type Pile = Vec<Item>;

enum Item {
    Shape(Shape),
    /// Things that become paler together, after they have hidden each other: so much is left.
    Pale(f64, Pile),
}

/// Outlines as they are in the file: they may cross each other and themselves.
struct Filled {
    outlines: Outlines,
    rule: FillRule,
}

#[derive(Default)]
struct Drawing {
    /// How rough a curve may be in any case, in pixels.
    finest: f64,
    inks: Inks,
    pile: Pile,
    clips: Vec<Vec<Filled>>,
    points: usize,
    /// Masks and filters, which are left out.
    effects: usize,
}

impl Drawing {
    fn look_at(&mut self, group: &Group, clips: &mut Vec<usize>) -> Result<(), ImportError> {
        if group.opacity().get() == 0.0 {
            return Ok(());
        }
        self.effects += group.filters().len() + usize::from(group.mask().is_some());
        let outside = clips.len();
        let mut clip = group.clip_path();
        while let Some(path) = clip {
            let area = self.clip(path, group.abs_transform())?;
            clips.push(self.clips.len());
            self.clips.push(area);
            clip = path.clip_path();
        }
        let below = mem::take(&mut self.pile);
        for node in group.children() {
            match node {
                Node::Group(group) => self.look_at(group, clips)?,
                Node::Path(path) if path.is_visible() => self.take(path, clips)?,
                _ => {}
            }
        }
        clips.truncate(outside);
        let own = mem::replace(&mut self.pile, below);
        let left = f64::from(group.opacity().get());
        if left >= 1.0 {
            self.pile.extend(own);
        } else if !own.is_empty() {
            self.pile.push(Item::Pale(left, own));
        }
        Ok(())
    }

    fn take(&mut self, path: &usvg::Path, clips: &[usize]) -> Result<(), ImportError> {
        let placing = path.abs_transform();
        let fill = path.fill().filter(|fill| fill.opacity().get() > 0.0);
        let fill = fill.map(|fill| {
            let ink = self.inks.of(fill.paint(), fill.opacity().get());
            (ink, path.data().clone(), rule(fill.rule()))
        });
        let stroke = path.stroke().filter(|it| it.opacity().get() > 0.0);
        let stroke = stroke.and_then(|stroke| {
            let line = widened(path.data(), stroke, placing)?;
            let ink = self.inks.of(stroke.paint(), stroke.opacity().get());
            Some((ink, line, FillRule::NonZero))
        });
        let mut parts = [fill, stroke];
        if path.paint_order() == usvg::PaintOrder::StrokeAndFill {
            parts.reverse();
        }
        for (ink, path, rule) in parts.into_iter().flatten() {
            if self.inks.all[ink].cover <= 0.0 {
                continue;
            }
            let outlines = self.drawn(&path, placing)?;
            self.pile.push(Item::Shape(Shape {
                ink,
                area: Filled { outlines, rule },
                clips: clips.to_vec(),
            }));
        }
        Ok(())
    }

    /// Only the shapes in it, not what they themselves are cut to.
    fn clip(&mut self, clip: &ClipPath, placing: Placing) -> Result<Vec<Filled>, ImportError> {
        let mut areas = vec![];
        let mut open = vec![(clip.root(), placing.pre_concat(clip.transform()))];
        while let Some((group, placing)) = open.pop() {
            for node in group.children() {
                match node {
                    Node::Group(group) => {
                        open.push((group, placing.pre_concat(group.transform())));
                    }
                    Node::Path(path) => areas.push(Filled {
                        outlines: self.drawn(path.data(), placing)?,
                        rule: path.fill().map_or(FillRule::NonZero, |it| rule(it.rule())),
                    }),
                    _ => {}
                }
            }
        }
        Ok(areas)
    }

    /// Curves become as many straight pieces as the size of the path asks for.
    fn drawn(&mut self, path: &Path, placing: Placing) -> Result<Outlines, ImportError> {
        let place = |mut at: Point| {
            placing.map_point(&mut at);
            DVec2::new(at.x.into(), -f64::from(at.y))
        };
        let size = Span::of(path.points().iter().map(|&at| place(at))).side();
        if !size.is_finite() {
            return Err(ImportError::size_out_of_range());
        }
        let mut pen = Pen::new((size * ROUGHNESS).max(self.finest));
        for segment in path.segments() {
            match segment {
                PathSegment::MoveTo(to) => pen.move_to(place(to)),
                PathSegment::LineTo(to) => pen.line_to(place(to)),
                PathSegment::QuadTo(by, to) => pen.quad_to(place(by), place(to)),
                PathSegment::CubicTo(a, b, to) => pen.curve_to(place(a), place(b), place(to)),
                PathSegment::Close => {}
            }
        }
        let outlines = pen.outlines();
        self.points += outlines.iter().map(Vec::len).sum::<usize>();
        if self.points > MAX_POINTS {
            return Err(TOO_DETAILED);
        }
        Ok(outlines)
    }

    /// `metres`: the length of a pixel.
    fn build(mut self, metres: f64, draft: &mut Draft) -> Result<(), ImportError> {
        let mut shapes = vec![];
        shapes_in(&self.pile, &mut shapes);
        let outlines = shapes.iter().flat_map(|it| &it.area.outlines);
        let span = Span::of(outlines.flatten().copied());
        let Some(grid) = Grid::over(&span) else {
            return Err(ImportError::EmptyDrawing);
        };
        let clips = self.clips.iter().map(|clip| grid.paths(clip));
        let clips: Vec<Vec<_>> = clips.collect();
        let areas = shapes.iter().map(|it| grid.paths(from_ref(&it.area)));
        let areas: Vec<Vec<_>> = areas.collect();
        refuse_tangles(clips.iter().chain(&areas).flatten().map(|(paths, _)| paths))?;

        let clips: Vec<Paths64> = clips.into_iter().map(united).collect();
        let layers = shapes.iter().zip(areas).map(|(shape, paths)| {
            let whole = shape.clips.iter().fold(united(paths), |area, &clip| {
                cut(ClipType::Intersection, &area, &clips[clip])
            });
            Layers {
                seen: [(shape.ink, whole.clone())].into(),
                covered: whole,
            }
        });
        let layers: Vec<Layers> = layers.collect();
        let whole = piled(&self.pile, &mut layers.into_iter(), &mut self.inks);

        draft.is_placed = false;
        let seen = whole.map(|it| it.seen).unwrap_or_default();
        let count = seen.len();
        draft.is_one = count > 1;
        let colours: Vec<_> = self.inks.all.iter().map(Ink::on_paper).collect();
        // One ink that is black says nothing: that is how a drawing looks if nobody chose a colour.
        let is_said = count > 1 || colours != [Some(Color([0; 3]))];
        let thickness = span.side() * THICKNESS * metres;
        let rise = RISE.min(HIGHEST / count as f64);
        // In the order in which the file uses the colours.
        let mut seen: Vec<_> = seen.into_iter().collect();
        seen.sort_by_key(|&(ink, _)| self.inks.all[ink].place);
        for (number, (ink, area)) in seen.into_iter().enumerate() {
            draft.tell(0, number, count);
            let height = thickness * (1.0 + rise * number as f64);
            let outlines = area
                .iter()
                .map(|path| path.iter().map(|at| [at.x, at.y]).collect());
            let stencil = Stencil::new(&outlines.collect::<Vec<_>>()).map_err(|_| TOO_DETAILED)?;
            let Some(stencil) = stencil else {
                continue;
            };
            let point = |[x, y]: Spot| DVec2::new(x as f64, y as f64);
            let [low, high] = stencil.span().map(point);
            let middle = low.midpoint(high).round();
            let scale = grid.step * metres;
            let mesh = stencil.body(|spot| (point(spot) - middle) * scale, height);
            let mesh = mesh.map_err(|_| TOO_DETAILED)?;
            check_range(&mesh).map_err(|_| ImportError::size_out_of_range())?;
            draft.take_triangles(mesh.triangle_count())?;
            let at = (middle * scale).extend(0.0).as_vec3().into();
            let place = Transform::at(at).checked();
            let place = place.map_err(|_| ImportError::size_out_of_range())?;
            let Some(mesh) = draft.add_mesh(mesh) else {
                continue;
            };
            let is_mixed = self.inks.all.get(ink).is_none_or(|ink| !ink.is_plain);
            draft.lose(Loss::Colours, is_mixed.into());
            let colour = colours.get(ink).copied().flatten().filter(|_| is_said);
            let material = colour.and_then(|color| {
                let look = MaterialLook {
                    color,
                    ..MaterialLook::default()
                };
                draft.add_material("", look)
            });
            draft.add_object("", mesh, place, &[material])?;
        }
        match draft.objects.is_empty() {
            true => Err(ImportError::EmptyDrawing),
            false => Ok(()),
        }
    }
}

/// A line as the area that it covers.
fn widened(path: &Path, stroke: &usvg::Stroke, placing: Placing) -> Option<Path> {
    let mut stroke = stroke.to_tiny_skia();
    let exact = PathStroker::compute_resolution_scale(&placing);
    let bounds = path.bounds();
    let side = bounds.width().max(bounds.height()).max(stroke.width);
    // As if the path was so many pixels large.
    let exact = exact.max((1.0 / ROUGHNESS) as f32 / side);
    let dashed = stroke.dash.take();
    let dashed = dashed.and_then(|dash| path.dash(&dash, exact));
    dashed.as_ref().unwrap_or(path).stroke(&stroke, exact)
}

/// Every shape, from the lowest to the topmost.
fn shapes_in<'a>(pile: &'a Pile, found: &mut Vec<&'a Shape>) {
    for item in pile {
        match item {
            Item::Shape(shape) => found.push(shape),
            Item::Pale(_, pile) => shapes_in(pile, found),
        }
    }
}

/// What is seen of a pile. `layers`: one for each of its shapes, in the same order.
fn piled(pile: &Pile, layers: &mut dyn Iterator<Item = Layers>, inks: &mut Inks) -> Option<Layers> {
    let mut all = vec![];
    for item in pile {
        all.extend(match item {
            Item::Shape(_) => layers.next(),
            Item::Pale(left, pile) => {
                let own = piled(pile, layers, inks);
                own.map(|own| own.paler(*left, inks))
            }
        });
    }
    // In pairs, and the results in pairs again: so no area is cut more often than necessary.
    while all.len() > 1 {
        let mut rest = all.into_iter();
        let mut merged = vec![];
        while let Some(below) = rest.next() {
            merged.push(match rest.next() {
                Some(above) => below.under(above, inks),
                None => below,
            });
        }
        all = merged;
    }
    all.pop()
}

#[derive(Default)]
struct Inks {
    all: Vec<Ink>,
    blends: usize,
}

#[derive(Clone)]
struct Ink {
    /// What it was in the file, with how much it covers; none for what comes from several.
    paint: Option<(Paint, f32)>,
    /// The number of the ink in the file that it is, or that lies on top.
    place: usize,
    /// The one colour that comes closest, with its parts from 0 to 1; none for a pattern.
    colour: Option<[f64; 3]>,
    /// How much of what is below it hides, from 0 to 1.
    cover: f64,
    /// Whether it is one colour everywhere.
    is_plain: bool,
}

impl Ink {
    /// Of a gradient the middle of its colours.
    fn new(paint: &Paint, opacity: f32, place: usize) -> Self {
        let parts =
            |it: usvg::Color| [it.red, it.green, it.blue].map(|part| f64::from(part) / 255.0);
        let stops = match paint {
            Paint::Color(colour) => [(parts(*colour), 1.0)].to_vec(),
            Paint::LinearGradient(gradient) => stops(gradient.stops(), parts),
            Paint::RadialGradient(gradient) => stops(gradient.stops(), parts),
            Paint::Pattern(_) => vec![],
        };
        let weight: f64 = stops.iter().map(|(_, cover)| cover).sum();
        let sum = stops.iter().fold([0.0; 3], |sum, (parts, cover)| {
            std::array::from_fn(|at| sum[at] + parts[at] * cover)
        });
        let colour = (weight > 0.0).then(|| sum.map(|part| part / weight));
        Self {
            paint: Some((paint.clone(), opacity)),
            place,
            colour,
            // A pattern hides everything: nobody knows its colour.
            cover: match stops.len() {
                0 => 1.0,
                count => weight / count as f64 * f64::from(opacity),
            },
            is_plain: matches!(paint, Paint::Color(_)),
        }
    }

    /// What it looks like on white paper.
    fn on_paper(&self) -> Option<Color> {
        let white = 1.0 - self.cover;
        let shown = |part: f64| part * self.cover + white;
        self.colour.map(|parts| from_shown(parts.map(shown)))
    }
}

fn stops(stops: &[usvg::Stop], parts: impl Fn(usvg::Color) -> [f64; 3]) -> Vec<([f64; 3], f64)> {
    let stop = |it: &usvg::Stop| (parts(it.color()), f64::from(it.opacity().get()));
    stops.iter().map(stop).collect()
}

impl Inks {
    fn of(&mut self, paint: &Paint, opacity: f32) -> usize {
        let is_it = |ink: &Ink| {
            let known = ink.paint.as_ref();
            known.is_some_and(|(it, cover)| it == paint && *cover == opacity)
        };
        let known = self.all.iter().position(is_it);
        known.unwrap_or_else(|| {
            self.all.push(Ink::new(paint, opacity, self.all.len()));
            self.all.len() - 1
        })
    }

    /// Whether nothing can be seen through it, or it no longer matters.
    fn hides(&self, ink: usize) -> bool {
        self.blends >= MAX_BLENDS || self.all[ink].cover >= 1.0
    }

    /// The upper one with what shines through it.
    fn over(&mut self, above: usize, below: usize) -> usize {
        let (above, below) = (&self.all[above], &self.all[below]);
        let through = below.cover * (1.0 - above.cover);
        let cover = above.cover + through;
        let blend = Ink {
            paint: None,
            place: above.place,
            colour: match (above.colour, below.colour) {
                (Some(above_parts), Some(parts)) => Some(std::array::from_fn(|at| {
                    (above_parts[at] * above.cover + parts[at] * through) / cover
                })),
                (known, _) => known,
            },
            cover,
            is_plain: above.is_plain && below.is_plain,
        };
        self.blend(blend)
    }

    fn paler(&mut self, ink: usize, left: f64) -> usize {
        let ink = &self.all[ink];
        let paler = Ink {
            paint: None,
            cover: ink.cover * left,
            ..ink.clone()
        };
        self.blend(paler)
    }

    fn blend(&mut self, blend: Ink) -> usize {
        // Two ways to nearly the same colour are one colour.
        let is_near = |a: f64, b: f64| (a - b).abs() < 1.0 / 512.0;
        let is_it = |ink: &Ink| {
            let is_same = match (ink.colour, blend.colour) {
                (Some(a), Some(b)) => a.iter().zip(b).all(|(&a, b)| is_near(a, b)),
                (a, b) => a == b,
            };
            is_same && is_near(ink.cover, blend.cover) && ink.is_plain == blend.is_plain
        };
        let known = self.all.iter().position(is_it);
        known.unwrap_or_else(|| {
            self.blends += 1;
            self.all.push(blend);
            self.all.len() - 1
        })
    }
}

fn rule(rule: usvg::FillRule) -> FillRule {
    match rule {
        usvg::FillRule::NonZero => FillRule::NonZero,
        usvg::FillRule::EvenOdd => FillRule::EvenOdd,
    }
}

struct Span {
    min: DVec2,
    max: DVec2,
}

impl Span {
    fn of(points: impl Iterator<Item = DVec2>) -> Self {
        let none = Self {
            min: DVec2::INFINITY,
            max: DVec2::NEG_INFINITY,
        };
        points.fold(none, |all, at| Self {
            min: all.min.min(at),
            max: all.max.max(at),
        })
    }

    fn middle(&self) -> DVec2 {
        self.min.midpoint(self.max)
    }

    /// The longer one. Negative if there is nothing.
    fn side(&self) -> f64 {
        (self.max - self.min).max_element()
    }
}

/// Turns places into whole numbers: 0 is the middle of the drawing.
struct Grid {
    middle: DVec2,
    /// In pixels.
    step: f64,
}

impl Grid {
    fn over(span: &Span) -> Option<Self> {
        let step = span.side() / STEPS;
        (step.is_finite() && step > 0.0).then(|| Self {
            middle: span.middle(),
            step,
        })
    }

    fn paths(&self, areas: &[Filled]) -> Vec<(Paths64, FillRule)> {
        let point = |at: &DVec2| {
            // What clips may be much larger than what is seen of it.
            let at = ((at - self.middle) / self.step).round();
            let at = at.clamp(DVec2::splat(-4.0 * STEPS), DVec2::splat(4.0 * STEPS));
            Point64::new(at.x as i64, at.y as i64)
        };
        let path = |outline: &Vec<DVec2>| outline.iter().map(point).collect();
        let paths = |area: &Filled| (area.outlines.iter().map(path).collect(), area.rule);
        areas.iter().map(paths).collect()
    }
}

/// What some shapes cover together, and what is still seen of each ink among them.
struct Layers {
    covered: Paths64,
    seen: BTreeMap<usize, Paths64>,
}

impl Layers {
    fn under(self, above: Self, inks: &mut Inks) -> Self {
        let covered = cut(ClipType::Union, &self.covered, &above.covered);
        let is_one = self.seen.len() == 1 && self.seen.keys().eq(above.seen.keys());
        if is_one && self.seen.keys().all(|&ink| inks.hides(ink)) {
            let seen = above.seen.into_keys().map(|ink| (ink, covered.clone()));
            return Self {
                seen: seen.collect(),
                covered,
            };
        }
        let mut seen = BTreeMap::new();
        for (ink, area) in above.seen {
            if inks.hides(ink) {
                add(&mut seen, ink, area);
                continue;
            }
            for (&other, below) in &self.seen {
                let both = cut(ClipType::Intersection, &area, &near(below, &area));
                if !both.is_empty() {
                    add(&mut seen, inks.over(ink, other), both);
                }
            }
            let alone = cut(ClipType::Difference, &area, &near(&self.covered, &area));
            add(&mut seen, ink, alone);
        }
        for (ink, area) in self.seen {
            let rest = cut(ClipType::Difference, &area, &near(&above.covered, &area));
            add(&mut seen, ink, rest);
        }
        Self { covered, seen }
    }

    fn paler(self, left: f64, inks: &mut Inks) -> Self {
        let mut seen = BTreeMap::new();
        for (ink, area) in self.seen {
            add(&mut seen, inks.paler(ink, left), area);
        }
        Self { seen, ..self }
    }
}

/// One more area of an ink.
fn add(seen: &mut BTreeMap<usize, Paths64>, ink: usize, area: Paths64) {
    if area.is_empty() {
        return;
    }
    let own = seen.entry(ink).or_default();
    *own = match own.is_empty() {
        true => area,
        false => cut(ClipType::Union, own, &area),
    };
}

fn cut(kind: ClipType, area: &Paths64, by: &Paths64) -> Paths64 {
    if by.is_empty() && kind != ClipType::Intersection {
        return area.clone();
    }
    boolean_op_64(kind, FillRule::NonZero, area, by)
}

fn united(areas: Vec<(Paths64, FillRule)>) -> Paths64 {
    let none = Paths64::new();
    let clean = |(paths, rule)| boolean_op_64(ClipType::Union, rule, &paths, &none);
    let mut areas: Vec<_> = areas.into_iter().map(clean).collect();
    match areas.len() {
        1 => areas.pop().unwrap_or_default(),
        _ => boolean_op_64(ClipType::Union, FillRule::NonZero, &areas.concat(), &none),
    }
}

/// Without the outlines that are too far away to matter for the area.
fn near(paths: &Paths64, area: &Paths64) -> Paths64 {
    let span = |points: &mut dyn Iterator<Item = &Point64>| {
        points.fold([i64::MAX, i64::MAX, i64::MIN, i64::MIN], |all, at| {
            let [left, low, right, high] = all;
            [
                left.min(at.x),
                low.min(at.y),
                right.max(at.x),
                high.max(at.y),
            ]
        })
    };
    let [left, low, right, high] = span(&mut area.iter().flatten());
    let is_near = |path: &&Path64| {
        let own = span(&mut path.iter());
        own[0] <= right && own[2] >= left && own[1] <= high && own[3] >= low
    };
    paths.iter().filter(is_near).cloned().collect()
}

/// Cleaning up what crosses itself all over takes ages and fills the memory.
fn refuse_tangles<'a>(paths: impl Iterator<Item = &'a Paths64>) -> Result<(), ImportError> {
    let mut lines = vec![];
    for path in paths.flatten() {
        let next = path.iter().cycle().skip(1);
        lines.extend(path.iter().zip(next).map(|(a, b)| match a.y <= b.y {
            true => [[a.x, a.y], [b.x, b.y]],
            false => [[b.x, b.y], [a.x, a.y]],
        }));
    }
    lines.sort_unstable_by_key(|[low, _]| low[1]);
    let side = |[a, b]: [[i64; 2]; 2], at: [i64; 2]| {
        ((b[0] - a[0]) * (at[1] - a[1]) - (b[1] - a[1]) * (at[0] - a[0])).signum()
    };
    let (mut compared, mut crossings) = (0, 0);
    for (number, &one) in lines.iter().enumerate() {
        let later = &lines[number + 1..];
        for &two in later.iter().take_while(|[low, _]| low[1] <= one[1][1]) {
            compared += 1;
            let apart = one[0][0].max(one[1][0]) < two[0][0].min(two[1][0])
                || two[0][0].max(two[1][0]) < one[0][0].min(one[1][0]);
            if !apart
                && side(one, two[0]) * side(one, two[1]) < 0
                && side(two, one[0]) * side(two, one[1]) < 0
            {
                crossings += 1;
            }
        }
        if compared > MAX_COMPARED || crossings > MAX_CROSSINGS {
            return Err(TOO_DETAILED);
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) const SAMPLE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 90 60">
<style>.a{fill:#c00}</style><defs><clipPath id="c"><circle cx="45" cy="30" r="25"/></clipPath>
<path id="p" d="M5 5h20v20a9 9 0 0 1-9 9q-9-3-11-9c-2-5 4-9 0-20z"/></defs><use href="#p" class="a"/>
<g clip-path="url(#c)" transform="rotate(20 45 30)"><rect x="30" y="20" width="50" height="9"/></g>
<path d="M5 50L85 40" stroke="blue" stroke-width="3" stroke-dasharray="9 4"/></svg>"##;

#[cfg(test)]
#[path = "svg_tests.rs"]
mod tests;
