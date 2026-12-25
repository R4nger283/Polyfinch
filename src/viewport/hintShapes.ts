/** What the hints of a lesson look like in numbers. Nothing here needs a graphics card. */
import { Box3, Matrix4, Quaternion, Vector3 } from 'three';

import type { ObjectId, ObjectInfo } from '../session';
import { atLeast, type Bounds, type ScreenSize } from './camera';
import type { Eye } from './gizmo';
import { boundsOf } from './mirror';
import type { Vec3 } from './vectors';

/** What a step of a lesson shows in the 3D view. All places are in the world, in metres. */
export interface Hints {
  /** Not drawn: `focusBounds` says what the camera should show. */
  focus: ObjectId | readonly ObjectId[] | null;
  /** An object as it should become. `size` is the real size along its own axes. */
  ghost: Ghost | null;
  arrow: { from: Vec3; direction: Vec3 } | null;
  /**
   * Not drawn: how much stays free on the left and right of what is in focus, as a share of its
   * width. New objects appear there.
   */
  room?: number;
  /** The number of a face only counts until the shape of its object changes. */
  pick: { object: ObjectId; face: number } | null;
}
export interface Ghost {
  object: ObjectId;
  size: Vec3;
  position: Vec3;
}

type Shaped = Pick<ObjectInfo, 'transform' | 'size' | 'localMin' | 'localMax'>;

const AXES = [0, 1, 2] as const;
/** How far off an object may be, as a share of its longest wanted side. */
const TOLERANCE = 0.03;
/** Focusing on something small still shows this share of the scene around it. */
const SURROUNDINGS = 0.25;
/** Room for an arrow, whose length is only known in pixels: this share of what is in focus. */
const ARROW_ROOM = 0.5;

/** The scale that gives an object this size. A side without any length cannot be stretched. */
export function ghostScale({ transform, localMin, localMax }: Shaped, size: Vec3): Vec3 {
  const along = (axis: 0 | 1 | 2) => {
    const now = transform.scale[axis];
    const length = localMax[axis] - localMin[axis];
    // A mirrored object stays mirrored.
    return length > 0 ? (size[axis] / length) * (now < 0 ? -1 : 1) : now;
  };
  return [along(0), along(1), along(2)];
}

/** Whether an object is, as far as one can see, where and how its ghost shows it. */
export function hasArrived(object: Shaped, { size, position }: Omit<Ghost, 'object'>): boolean {
  const near = TOLERANCE * Math.max(...size);
  return AXES.every((axis) => {
    const isFlat = object.localMax[axis] === object.localMin[axis];
    const fits = isFlat || Math.abs(object.size[axis] - size[axis]) <= near;
    return fits && Math.abs(object.transform.position[axis] - position[axis]) <= near;
  });
}

/**
 * What the camera should show: the objects in focus together with ghost and arrow, and enough
 * around them that a thin leg does not fill the picture. `frameBounds` turns this into target and
 * distance. Null when there is nothing to turn to.
 */
export function focusBounds(
  objects: readonly ObjectInfo[],
  {
    focus,
    ghost,
    arrow,
    room = 0,
  }: Pick<Hints, 'focus' | 'ghost' | 'room'> & Partial<Pick<Hints, 'arrow'>>,
): Bounds | null {
  const wanted = [focus ?? []].flat();
  const chosen = objects.filter(({ id }) => wanted.includes(id));
  const own = boundsOf(chosen);
  if (!own) return null;
  const box = new Box3(new Vector3(...own.min), new Vector3(...own.max));
  const object = chosen.find(({ id }) => id === ghost?.object);
  if (ghost && object) {
    const place = new Matrix4().compose(
      new Vector3(...ghost.position),
      new Quaternion(...object.transform.rotation),
      new Vector3(...ghostScale(object, ghost.size)),
    );
    const future = new Box3(new Vector3(...object.localMin), new Vector3(...object.localMax));
    box.union(future.applyMatrix4(place));
  }
  if (arrow) {
    const length = ARROW_ROOM * Math.max(...box.getSize(new Vector3()).toArray());
    const end = new Vector3(...arrow.direction).setLength(length);
    box.expandByPoint(end.add(new Vector3(...arrow.from)));
  }
  box.expandByVector(new Vector3(room * (box.max.x - box.min.x), 0, 0));
  const all = boundsOf(objects) ?? own;
  const side = Math.max(...AXES.map((axis) => all.max[axis] - all.min[axis]));
  return atLeast({ min: box.min.toArray(), max: box.max.toArray() }, SURROUNDINGS * side);
}

/**
 * One face of a mesh, cut out of the buffers of the whole; null if there is no such face. Like
 * `edgeIndices` this relies on the core: the corners of a face follow each other around it.
 */
export function faceShape(
  positions: Float32Array,
  indices: Uint32Array,
  triangleFaces: Uint32Array,
  face: number,
): { points: Float32Array; triangles: Uint32Array } | null {
  const start = triangleFaces.indexOf(face);
  if (start < 0) return null;
  let end = start;
  while (triangleFaces[end] === face) end += 1;
  const triangles = indices.slice(3 * start, 3 * end);
  let [first, last] = [Infinity, 0];
  for (const vertex of triangles) {
    first = Math.min(first, vertex);
    last = Math.max(last, vertex);
  }
  return {
    points: positions.slice(3 * first, 3 * (last + 1)),
    triangles: triangles.map((vertex) => vertex - first),
  };
}

// --- Arrow ---------------------------------------------------------------------------------------

// CSS pixels. Broader than the arrows of the tools, which may lie on top of this one.
export const HINT_ARROW_LENGTH = 104;
const HEAD_LENGTH = 34;
const HEAD_HALF = 23;
const SHAFT_HALF = 8;
const PLATE = { outside: 19, inside: 13 };
const DOT = { outside: 6, inside: 0 };
const RING_STEPS = 40;
/** An arrow that points almost at the eye keeps this share of its length. */
const SHORTEST = 0.55;
/** Below this share its direction on the screen says nothing, and would spin around. */
const UNCERTAIN = 0.05;

/**
 * Three numbers for each corner, in pixels: across, along, and whether `along` counts from the
 * tip (1) or from the tail (0), so that the head keeps its shape when the arrow gets shorter.
 * `rim` makes it wider by that much on every side.
 */
export function arrowShape(rim = 0): { points: Float32Array; triangles: Uint32Array } {
  const half = SHAFT_HALF + rim;
  const slope = HEAD_HALF / HEAD_LENGTH;
  const tip = rim * Math.hypot(1, 1 / slope);
  const base = -HEAD_LENGTH - rim;
  const wide = (tip - base) * slope;
  // prettier-ignore
  const points = new Float32Array([
    -half, -rim, 0,   half, -rim, 0,   half, base, 1,   -half, base, 1,
    -wide, base, 1,   wide, base, 1,   0, tip, 1,
  ]);
  return { points, triangles: new Uint32Array([0, 1, 2, 0, 2, 3, 4, 5, 6]) };
}

/** Lies around the tail like a plate that the arrow stands on. The same three numbers. */
export const plateShape = (rim = 0) => ringShape(PLATE.outside + rim, PLATE.inside - rim);
/** The tip of an arrow that points exactly at the eye or away from it. */
export const dotShape = (rim = 0) => ringShape(DOT.outside + rim, DOT.inside);

function ringShape(outside: number, inside: number) {
  const points = new Float32Array(6 * RING_STEPS);
  const triangles = new Uint32Array(6 * RING_STEPS);
  for (let step = 0; step < RING_STEPS; step += 1) {
    const angle = (2 * Math.PI * step) / RING_STEPS;
    const [x, y] = [Math.cos(angle), Math.sin(angle)];
    points.set([x * outside, y * outside, 0, x * inside, y * inside, 0], 6 * step);
    const [a, b] = [2 * step, 2 * ((step + 1) % RING_STEPS)];
    triangles.set([a, a + 1, b, b, a + 1, b + 1], 6 * step);
  }
  return { points, triangles };
}

export interface ArrowPlace {
  /** The tail, in CSS pixels from the middle of the picture; y goes up. */
  x: number;
  y: number;
  /** Where it points on the screen, of length 1; both 0 when that cannot be seen from here. */
  alongX: number;
  alongY: number;
  length: number;
  /** How round the plate looks: 0 from the side, 1 when the arrow points at the eye or away. */
  roundness: number;
  /** Whether it points towards the eye. */
  isTowards: boolean;
}

const tail = new Vector3();
const tip = new Vector3();

/** Fills in `place`, once per frame; false when the arrow begins behind the eye. */
export function placeArrow(
  eye: Eye,
  { height }: ScreenSize,
  from: Vec3,
  direction: Vec3,
  place: ArrowPlace,
): boolean {
  const isFlat = 'isOrthographicCamera' in eye;
  tail.set(...from).applyMatrix4(eye.matrixWorldInverse);
  if (!isFlat && -tail.z <= eye.near) return false;
  const perPixel = (depth: number) =>
    (2 * (isFlat ? 1 : depth)) / ((eye.projectionMatrix.elements[5] ?? 1) * Math.max(height, 1));
  const scale = perPixel(-tail.z);
  tip.set(...direction).transformDirection(eye.matrixWorldInverse);
  place.isTowards = isFlat ? tip.z > 0 : tip.dot(tail) < 0;
  tip.multiplyScalar(HINT_ARROW_LENGTH * scale).add(tail);
  const tipScale = perPixel(-tip.z);
  place.x = tail.x / scale;
  place.y = tail.y / scale;
  const x = tip.x / tipScale - place.x;
  const y = tip.y / tipScale - place.y;
  const seen = Math.hypot(x, y);
  const share = Math.min(seen / HINT_ARROW_LENGTH, 1);
  const isCertain = share >= UNCERTAIN;
  // No arrow at all then: one that points anywhere on the screen would send the hand astray.
  place.alongX = isCertain ? x / seen : 0;
  place.alongY = isCertain ? y / seen : 0;
  place.length = HINT_ARROW_LENGTH * Math.max(share, SHORTEST);
  place.roundness = Math.sqrt(1 - share * share);
  return true;
}

// --- Motion --------------------------------------------------------------------------------------

const BEAT_MS = 1800;
const BEATS = 4;
const WEAKEST = 0.45;

/** How strongly a hint glows, up to 1, this long after it has appeared. It then comes to rest. */
export function pulseAt(milliseconds: number): number {
  if (!isPulsing(milliseconds)) return 1;
  const swing = (1 - Math.cos((2 * Math.PI * milliseconds) / BEAT_MS)) / 2;
  return 1 - (1 - WEAKEST) * swing;
}

export const isPulsing = (milliseconds: number): boolean =>
  milliseconds >= 0 && milliseconds < BEATS * BEAT_MS;
