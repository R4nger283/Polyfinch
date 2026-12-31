/** The numbers behind the panel in which a surface lies flat. Nothing here draws or asks the core. */
import type { FlatBox } from '../../session';

/** To the right and upwards in the picture, or to the right and downwards on the canvas. */
export type Spot = readonly [number, number];

/** Which part of the picture is in sight: the place in the middle, and how many pixels one unit is. */
export interface Look {
  middle: Spot;
  scale: number;
}

export interface CanvasSize {
  width: number;
  height: number;
}

/** What can be taken hold of beside the selected pieces. */
export type Grip = 'size' | 'turn';
export type DragKind = 'move' | Grip;

/** The numbers of `mesh.transformPlaces`. */
export interface Transformed {
  offset: [number, number];
  angle: number;
  factor: [number, number];
}

/** Room for the grips around what fills the canvas. */
const MARGIN = 40;
/** The corners are taken a little outside of the box, so that small pieces can still be moved. */
const CORNER_OUT = 8;
const TURN_OUT = 26;
/** A finger or a hand that trembles has 32 pixels. */
const REACH = 16;
/** Like the core: outside of it nothing can be seen any more. */
const FACTORS = [1e-3, 1e3] as const;
const SNAP_ANGLE = Math.PI / 12;

export function toCanvas({ middle, scale }: Look, size: CanvasSize, [x, y]: Spot): Spot {
  return [size.width / 2 + (x - middle[0]) * scale, size.height / 2 - (y - middle[1]) * scale];
}

export function toPicture({ middle, scale }: Look, size: CanvasSize, [x, y]: Spot): Spot {
  return [middle[0] + (x - size.width / 2) / scale, middle[1] - (y - size.height / 2) / scale];
}

/**
 * Twice the area of a face, below zero if its corners go around to the right. They are pairs of
 * numbers; `first` and `count` are about corners.
 */
export function signedArea(corners: ArrayLike<number>, first: number, count: number): number {
  let twice = 0;
  for (let corner = 0; corner < count; corner += 1) {
    const [a, b] = [first + corner, first + ((corner + 1) % count)];
    const [ax, ay] = [corners[2 * a] ?? 0, corners[2 * a + 1] ?? 0];
    const [bx, by] = [corners[2 * b] ?? 0, corners[2 * b + 1] ?? 0];
    twice += ax * by - bx * ay;
  }
  return twice;
}

/** The box in the middle, as large as it fits. */
export function lookAt({ min, max }: FlatBox, size: CanvasSize): Look {
  const wide = Math.max(max[0] - min[0], 0);
  const high = Math.max(max[1] - min[1], 0);
  const room = (side: number) => Math.max(side - 2 * MARGIN, 16);
  const scale = Math.min(
    wide > 0 ? room(size.width) / wide : Infinity,
    high > 0 ? room(size.height) / high : Infinity,
  );
  return { middle: middleOf({ min, max }), scale: Number.isFinite(scale) ? scale : 100 };
}

/** Whether a box is in sight as a whole, and not as something tiny. */
export function fits(box: FlatBox, look: Look, size: CanvasSize): boolean {
  const [left, bottom] = toCanvas(look, size, box.min);
  const [right, top] = toCanvas(look, size, box.max);
  const isInside = left >= 0 && top >= 0 && right <= size.width && bottom <= size.height;
  const share = Math.max((right - left) / size.width, (bottom - top) / size.height);
  return isInside && share > 0.25;
}

/** Closer to what is at a place on the canvas, or farther away from it. */
export function zoomed(look: Look, size: CanvasSize, at: Spot, factor: number): Look {
  const scale = Math.min(Math.max(look.scale * factor, 1e-3), 1e7);
  const [x, y] = toPicture(look, size, at);
  const [newX, newY] = toPicture({ ...look, scale }, size, at);
  return { middle: [look.middle[0] + x - newX, look.middle[1] + y - newY], scale };
}

export function middleOf({ min, max }: FlatBox): Spot {
  return [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2];
}

/** Everything that has to be in sight: the surface, and the picture if it is one square. */
export function around(box: FlatBox, withSquare: boolean): FlatBox {
  if (!withSquare) return box;
  return {
    min: [Math.min(box.min[0], 0), Math.min(box.min[1], 0)],
    max: [Math.max(box.max[0], 1), Math.max(box.max[1], 1)],
  };
}

/** Where the grips of a box are on the canvas. */
export function gripsOf(box: FlatBox, look: Look, size: CanvasSize): { kind: Grip; at: Spot }[] {
  const [left, bottom] = toCanvas(look, size, box.min);
  const [right, top] = toCanvas(look, size, box.max);
  const corners = [left - CORNER_OUT, right + CORNER_OUT].flatMap((x) =>
    [top - CORNER_OUT, bottom + CORNER_OUT].map((y) => ({
      kind: 'size' as const,
      at: [x, y] as const,
    })),
  );
  return [{ kind: 'turn', at: [(left + right) / 2, top - TURN_OUT] }, ...corners];
}

/** The nearest grip at a place on the canvas. */
export function gripAt(grips: readonly { kind: Grip; at: Spot }[], place: Spot): Grip | null {
  let best: { kind: Grip; away: number } | null = null;
  for (const { kind, at } of grips) {
    const away = Math.hypot(at[0] - place[0], at[1] - place[1]);
    if (away <= REACH && (!best || away < best.away)) best = { kind, away };
  }
  return best?.kind ?? null;
}

/**
 * What a drag from one place in the picture to another one does to the selected faces; null if
 * nothing. `isSteady`: only straight, or in steps of 15 degrees.
 */
export function transformed(
  kind: DragKind,
  box: FlatBox,
  from: Spot,
  to: Spot,
  isSteady: boolean,
): Transformed | null {
  const still: Transformed = { offset: [0, 0], angle: 0, factor: [1, 1] };
  if (kind === 'move') {
    const offset: [number, number] = [to[0] - from[0], to[1] - from[1]];
    if (isSteady) offset[Math.abs(offset[0]) < Math.abs(offset[1]) ? 0 : 1] = 0;
    return offset[0] === 0 && offset[1] === 0 ? null : { ...still, offset };
  }
  const middle = middleOf(box);
  const [a, b] = [from, to].map(([x, y]) => [x - middle[0], y - middle[1]] as const) as [
    Spot,
    Spot,
  ];
  if (kind === 'turn') {
    const way = Math.atan2(b[1], b[0]) - Math.atan2(a[1], a[0]);
    // The short way around.
    const short = Math.atan2(Math.sin(way), Math.cos(way));
    const angle = isSteady ? Math.round(short / SNAP_ANGLE) * SNAP_ANGLE : short;
    return angle === 0 ? null : { ...still, angle };
  }
  const reach = Math.hypot(...a);
  if (reach === 0) return null;
  const factor = Math.min(Math.max(Math.hypot(...b) / reach, FACTORS[0]), FACTORS[1]);
  return factor === 1 ? null : { ...still, factor: [factor, factor] };
}
