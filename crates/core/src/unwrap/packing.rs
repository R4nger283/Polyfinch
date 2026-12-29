//! Puts all pieces into the smallest square that a simple rule finds: the highest first, each as
//! deep as it goes between those that are there already. Of every piece only its lower and its
//! upper outline count, in narrow columns (after "Tetris packing" in B. Lévy, S. Petitjean, N. Ray,
//! J. Maillot, "Least Squares Conformal Maps", 2002).

use glam::DVec2;

/// Between two pieces stay this many parts of the side, so that the colour of one does not reach
/// the other when the picture gets smaller: 4 pixels of 1024.
const GAP: f64 = 4.0 / 1024.0;
/// More columns fit more closely and take longer.
const FEWEST_COLUMNS: f64 = 384.0;
const COLUMNS_OF_PIECE: f64 = 8.0;
/// So many widths are tried; fewer if there are many pieces, which fit well at any width.
const WIDTHS: usize = 32;
const PIECES_FOR_ALL_WIDTHS: usize = 100;

/// A piece as the packing sees it.
pub(super) struct Outline {
    pub size: DVec2,
    /// How much of the surface it is.
    pub area: f64,
    pub lines: Vec<[DVec2; 2]>,
}

pub(super) struct Packed {
    /// Where the lower left corner of each piece goes.
    pub places: Vec<DVec2>,
    pub side: f64,
}

pub(super) fn pack(pieces: &[Outline]) -> Packed {
    let area: f64 = pieces.iter().map(|piece| piece.area).sum();
    let widest = pieces.iter().map(|piece| piece.size.x).fold(0.0, f64::max);
    let highest = pieces.iter().map(|piece| piece.size.y).fold(0.0, f64::max);
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    let height = |index: usize| pieces[index].size.y;
    order.sort_by(|&a, &b| height(b).total_cmp(&height(a)).then(a.cmp(&b)));

    let least = area.sqrt().max(widest).max(highest);
    // Without any size every place is as good as another.
    let least = if least > 0.0 { least } else { 1.0 };
    let mut best: Option<Packed> = None;
    // A few widths, from the narrowest that is possible to one with plenty of room.
    let stride = 1 + pieces.len() / PIECES_FOR_ALL_WIDTHS;
    for step in (stride.min(6)..WIDTHS.max(7)).step_by(stride) {
        let side = least * (1.0 + step as f64 * 0.03);
        if best.as_ref().is_some_and(|best| best.side <= side) {
            break;
        }
        let packed = fill(pieces, &order, side);
        if best.as_ref().is_none_or(|best| packed.side < best.side) {
            best = Some(packed);
        }
    }
    best.unwrap_or(Packed {
        places: vec![],
        side: 1.0,
    })
}

/// Fills a column of this width from the bottom, as high as it gets.
fn fill(pieces: &[Outline], order: &[usize], side: f64) -> Packed {
    let gap = side * GAP;
    let inside = side - gap;
    let count = (COLUMNS_OF_PIECE * (pieces.len() as f64).sqrt()).max(FEWEST_COLUMNS) as usize;
    let column = inside / count as f64;
    let mut ground = vec![gap; count];
    let mut places = vec![DVec2::ZERO; pieces.len()];
    let mut top = gap;
    for &index in order {
        let piece = &pieces[index];
        let columns = ((piece.size.x + gap) / column).ceil().max(1.0) as usize;
        let (low, high) = piece.profile(columns.min(count), column, gap);
        let mut best: Option<(f64, usize)> = None;
        for start in 0..=count - low.len() {
            let under = ground[start..].iter().zip(&low);
            let height = under.map(|(ground, low)| ground - low).fold(gap, f64::max);
            if best.is_none_or(|(lowest, _)| height < lowest - 1e-9 * side) {
                best = Some((height, start));
            }
        }
        let (height, start) = best.unwrap_or((top, 0));
        for (ground, high) in ground[start..].iter_mut().zip(&high) {
            *ground = ground.max(height + high + gap);
        }
        places[index] = DVec2::new(gap + start as f64 * column, height);
        top = top.max(height + piece.size.y + gap);
    }
    Packed {
        places,
        side: side.max(top),
    }
}

impl Outline {
    /// The lowest and the highest place in each column. The last ones also stand for the gap.
    fn profile(&self, count: usize, column: f64, gap: f64) -> (Vec<f64>, Vec<f64>) {
        let mut low = vec![f64::INFINITY; count];
        let mut high = vec![f64::NEG_INFINITY; count];
        for &[a, b] in &self.lines {
            let (left, right) = if a.x <= b.x { (a, b) } else { (b, a) };
            let slope = (right.y - left.y) / (right.x - left.x).max(f64::MIN_POSITIVE);
            let at = |x: f64| left.y + slope * (x.clamp(left.x, right.x) - left.x);
            let last = ((right.x + gap) / column) as usize;
            for number in (left.x / column) as usize..=last.min(count - 1) {
                let from = number as f64 * column - gap;
                let ends = [at(from), at(from + column + gap)];
                low[number] = low[number].min(ends[0]).min(ends[1]);
                high[number] = high[number].max(ends[0]).max(ends[1]);
            }
        }
        for (low, high) in low.iter_mut().zip(&mut high) {
            if low.is_infinite() {
                (*low, *high) = (0.0, self.size.y);
            }
        }
        (low, high)
    }
}
