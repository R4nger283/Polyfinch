/**
 * Makes a line that was drawn by hand look as it was meant: its corners stay, between them it runs
 * smoothly, and it has no more places than it needs. All lengths are in CSS pixels.
 */
import type { ScreenPoint } from './types';

/** From one place to the next while the line is being looked at. */
const STEP = 3;
/** So many steps before and after a place tell how the line turns there. */
const LOOK = 4;
/** Who turns more than this within these steps means a corner. */
const SHARPEST = (50 * Math.PI) / 180;
/** Half of the steps see less of a bend, but nearly all of a corner. */
const SUDDEN = 0.65;
/** How far places have a say about each other, in steps: the hand trembles about that fast. */
const TREMBLE = 2.5;
const REACH = Math.ceil(TREMBLE * 2.5);
/** How far the line may be away from what was smoothed. */
const TOLERANCE = 0.6;

/** `isClosed`: it ends where it begins, or nearly so. Then the end is not said a second time. */
export function tidied(points: readonly ScreenPoint[], isClosed: boolean): ScreenPoint[] {
  const even = evenly(points);
  if (even.length < 3) return even;
  if (!isClosed)
    return cutAt(even, cornersOf(even, false))
      .flatMap(withoutEnd)
      .concat(even.at(-1) as ScreenPoint);
  const ring = joined(even);
  const [first, ...others] = cornersOf(ring, true);
  if (first === undefined) return aroundOf(ring);
  // From corner to corner, once around.
  const turned = [...ring.slice(first), ...ring.slice(0, first), ring[first] as ScreenPoint];
  return cutAt(
    turned,
    others.map((at) => at - first),
  ).flatMap(withoutEnd);
}

const lerp = (a: ScreenPoint, b: ScreenPoint, part: number): ScreenPoint => ({
  x: a.x + (b.x - a.x) * part,
  y: a.y + (b.y - a.y) * part,
});
const away = (a: ScreenPoint, b: ScreenPoint) => Math.hypot(a.x - b.x, a.y - b.y);

/** The same line with places at even distances; its two ends stay. */
function evenly(points: readonly ScreenPoint[]): ScreenPoint[] {
  const [first] = points;
  if (!first) return [];
  const found = [first];
  let last = first;
  /** Since the last place that was taken. */
  let way = 0;
  for (const point of points) {
    let length = away(last, point);
    while (way + length >= STEP) {
      last = lerp(last, point, (STEP - way) / length);
      found.push(last);
      length = away(last, point);
      way = 0;
    }
    way += length;
    last = point;
  }
  const isNew = found.length === 1 ? way > 0 : way > STEP / 2;
  if (isNew) found.push(last);
  else found[found.length - 1] = last;
  return found;
}

/**
 * Once around: the last place is beside the first one again. What is missing in between is added,
 * and what went on beyond the beginning is left out.
 */
function joined(points: readonly ScreenPoint[]): ScreenPoint[] {
  const [first] = points as [ScreenPoint];
  const last = points.length - 1;
  let end = last;
  for (let at = last; at > last * 0.75; at -= 1) {
    if (away(points[at] as ScreenPoint, first) < away(points[end] as ScreenPoint, first)) end = at;
  }
  const line = points.slice(0, end + 1);
  if (end === last) return evenly([...line, first]).slice(0, -1);
  // It passed beside the beginning. All places on the way share how far.
  const passed = points[end] as ScreenPoint;
  const [x, y] = [first.x - passed.x, first.y - passed.y];
  return line
    .slice(0, -1)
    .map((point, at) => ({ x: point.x + (x * at) / end, y: point.y + (y * at) / end }));
}

function turnAt(points: readonly ScreenPoint[], at: number, look: number): number {
  const count = points.length;
  const [before, here, after] = [at - look, at, at + look].map(
    (index) => points[(index + count) % count],
  ) as [ScreenPoint, ScreenPoint, ScreenPoint];
  const [a, b] = [
    { x: here.x - before.x, y: here.y - before.y },
    { x: after.x - here.x, y: after.y - here.y },
  ] as const;
  return Math.abs(Math.atan2(a.x * b.y - a.y * b.x, a.x * b.x + a.y * b.y));
}

function isCorner(points: readonly ScreenPoint[], at: number, isRing: boolean): boolean {
  if (points.length < 2 * LOOK + 1) return false;
  if (!isRing && (at < LOOK || at + LOOK >= points.length)) return false;
  const turn = turnAt(points, at, LOOK);
  if (turn < SHARPEST || turnAt(points, at, LOOK / 2) < SUDDEN * turn) return false;
  // Of all places around a corner only the one that sees it best.
  for (let step = -LOOK; step <= LOOK; step += 1) {
    const other = at + step;
    if (step === 0 || (!isRing && (other < LOOK || other + LOOK >= points.length))) continue;
    const there = turnAt(points, (other + points.length) % points.length, LOOK);
    if (there > turn || (there === turn && step < 0)) return false;
  }
  return true;
}

const cornersOf = (points: readonly ScreenPoint[], isRing: boolean): number[] =>
  points.flatMap((_, at) => (isCorner(points, at, isRing) ? [at] : []));

/** Both sides of a cut have the corner there. */
function cutAt(points: readonly ScreenPoint[], corners: readonly number[]): ScreenPoint[][] {
  const ends = [0, ...corners, points.length - 1];
  return ends.slice(1).map((end, index) => points.slice(ends[index], end + 1));
}

/** One piece between two corners, which stay where they are. The next piece begins with the end. */
function withoutEnd(piece: readonly ScreenPoint[]): ScreenPoint[] {
  const last = piece.length - 1;
  // Beyond its ends the line goes on as if it were turned around them: so they do not move.
  const at = (index: number): ScreenPoint => {
    const end = piece[index < 0 ? 0 : last] as ScreenPoint;
    if (index >= 0 && index <= last) return piece[index] as ScreenPoint;
    const inside = piece[Math.min(Math.max(index < 0 ? -index : 2 * last - index, 0), last)];
    const { x, y } = inside as ScreenPoint;
    return { x: 2 * end.x - x, y: 2 * end.y - y };
  };
  return simpler(piece.map((_, index) => smoothed(at, index))).slice(0, -1);
}

function aroundOf(ring: readonly ScreenPoint[]): ScreenPoint[] {
  const count = ring.length;
  const at = (index: number) => ring[(index + count * REACH) % count] as ScreenPoint;
  const smooth = ring.map((_, index) => smoothed(at, index));
  const [first] = smooth as [ScreenPoint, ...ScreenPoint[]];
  const far = smooth.reduce(
    (best, point, index) =>
      away(point, first) > away(smooth[best] as ScreenPoint, first) ? index : best,
    0,
  );
  return cutAt([...smooth, first], [far]).flatMap((half) => simpler(half).slice(0, -1));
}

function smoothed(at: (index: number) => ScreenPoint, index: number): ScreenPoint {
  let [x, y, total] = [0, 0, 0];
  for (let step = -REACH; step <= REACH; step += 1) {
    const weight = Math.exp(-(step * step) / (2 * TREMBLE * TREMBLE));
    const point = at(index + step);
    x += point.x * weight;
    y += point.y * weight;
    total += weight;
  }
  return { x: x / total, y: y / total };
}

/** Without the places that the line passes closely anyway: Douglas and Peucker. */
function simpler(points: readonly ScreenPoint[]): ScreenPoint[] {
  const [first, last] = [points[0], points.at(-1)] as [ScreenPoint, ScreenPoint];
  let [far, reach] = [0, TOLERANCE];
  for (let index = 1; index < points.length - 1; index += 1) {
    const distance = beside(points[index] as ScreenPoint, first, last);
    if (distance > reach) [far, reach] = [index, distance];
  }
  if (far === 0) return [first, last];
  return [...simpler(points.slice(0, far + 1)).slice(0, -1), ...simpler(points.slice(far))];
}

/** From a place to the nearest one between `a` and `b`. */
function beside(point: ScreenPoint, a: ScreenPoint, b: ScreenPoint): number {
  const [x, y] = [b.x - a.x, b.y - a.y];
  const square = x * x + y * y;
  const part = square === 0 ? 0 : ((point.x - a.x) * x + (point.y - a.y) * y) / square;
  return away(point, lerp(a, b, Math.min(Math.max(part, 0), 1)));
}
