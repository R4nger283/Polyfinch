/**
 * Camera maths without Three.js or WebGL, so that all of it can be unit-tested.
 * Every function returns a new state; states are never changed in place.
 */
import type { CameraState, ViewSide } from './types';
// With their endings, so that Node can run this file directly.
import { roundLength } from './roundLength.ts';
import { dot, moved, normalized, subtract, type Vec3 } from './vectors.ts';

export type { Vec3 };

export interface Bounds {
  min: Vec3;
  max: Vec3;
}

/** Vertical opening angle of the perspective camera. */
export const FIELD_OF_VIEW = (40 * Math.PI) / 180;
export const MIN_DISTANCE = 0.01;
export const MAX_DISTANCE = 5000;
export const DEFAULT_CAMERA: CameraState = {
  ...{ target: [0, 0, 0], distance: 6 },
  ...{ yaw: 0.6, pitch: 0.5, flat: false },
};

const HALF_TURN = Math.PI;
const POLE = Math.PI / 2;
/** Free orbiting stops this short of straight up and down, where turning would feel like spinning. */
const POLE_GAP = 0.01;
const RADIANS_PER_PIXEL = 0.008;
const ZOOM_PER_PIXEL = 0.005;
/** Empty space left around the objects by `frameBounds`. */
const FRAME_MARGIN = 1.25;
/**
 * The flat view also shows what lies behind the eye, so its lines of sight begin this many metres
 * further back. Numbers here have enough digits for that.
 */
const FAR_BEHIND = 1e6;

const SIDES: Record<ViewSide, Pick<CameraState, 'yaw' | 'pitch'>> = {
  front: { yaw: 0, pitch: 0 },
  back: { yaw: HALF_TURN, pitch: 0 },
  right: { yaw: HALF_TURN / 2, pitch: 0 },
  left: { yaw: -HALF_TURN / 2, pitch: 0 },
  top: { yaw: 0, pitch: POLE },
  bottom: { yaw: 0, pitch: -POLE },
};

export interface CameraBasis {
  right: Vec3;
  up: Vec3;
  /** From the target towards the eye. */
  back: Vec3;
}

/** Built from the angles instead of a "look at", which has no answer straight above the target. */
export function cameraBasis({ yaw, pitch }: Pick<CameraState, 'yaw' | 'pitch'>): CameraBasis {
  const [sinYaw, cosYaw] = [Math.sin(yaw), Math.cos(yaw)];
  const [sinPitch, cosPitch] = [Math.sin(pitch), Math.cos(pitch)];
  return {
    right: [cosYaw, sinYaw, 0],
    up: [-sinYaw * sinPitch, cosYaw * sinPitch, cosPitch],
    back: [sinYaw * cosPitch, -cosYaw * cosPitch, sinPitch],
  };
}

export function eyePosition(camera: CameraState): Vec3 {
  return moved(camera.target, cameraBasis(camera).back, camera.distance);
}

/**
 * The line of sight through a place in the picture, in CSS pixels from its top left corner.
 * The only place where the pointer meets the model; what it hits is decided by the core.
 */
export function rayThrough(
  camera: CameraState,
  point: { x: number; y: number },
  size: ScreenSize,
): { origin: Vec3; direction: Vec3 } {
  const { right, up, back } = cameraBasis(camera);
  const perPixel = metresPerPixel(camera.flat ? camera.distance : 1, size);
  const across = (point.x - size.width / 2) * perPixel;
  const upwards = (size.height / 2 - point.y) * perPixel;
  const aside = (from: Vec3) => moved(moved(from, right, across), up, upwards);
  const ahead: Vec3 = [-back[0], -back[1], -back[2]];
  const eye = eyePosition(camera);
  return camera.flat
    ? { origin: moved(aside(eye), back, FAR_BEHIND), direction: ahead }
    : { origin: eye, direction: aside(ahead) };
}

export interface ScreenSize {
  width: number;
  height: number;
}

/** Metres that one CSS pixel covers at this distance from the eye, measured along the view. */
export const metresPerPixel = (depth: number, { height }: ScreenSize): number =>
  (2 * depth * Math.tan(FIELD_OF_VIEW / 2)) / Math.max(height, 1);

/**
 * The opposite of `rayThrough`; null for points at or behind the eye. `depth` is what
 * `metresPerPixel` needs, so in the flat view it is the same everywhere.
 */
export function project(
  camera: CameraState,
  size: ScreenSize,
  point: Vec3,
): { x: number; y: number; depth: number } | null {
  const { right, up, back } = cameraBasis(camera);
  const offset = subtract(point, eyePosition(camera));
  const depth = camera.flat ? camera.distance : -dot(offset, back);
  if (depth <= 0) return null;
  const scale = metresPerPixel(depth, size);
  return {
    x: size.width / 2 + dot(offset, right) / scale,
    y: size.height / 2 - dot(offset, up) / scale,
    depth,
  };
}

/** Whether all of `bounds` is seen beside what lies over the left and the right edge of the view. */
export function isUncovered(
  camera: CameraState,
  size: ScreenSize,
  bounds: Bounds,
  covered: { left: number; right: number },
): boolean {
  return cornersOf(bounds).every((corner) => {
    const seen = project(camera, size, corner);
    if (!seen || seen.y < 0 || seen.y > size.height) return false;
    return seen.x >= covered.left && seen.x <= size.width - covered.right;
  });
}

/** Brings a state from outside into the allowed range. */
export function normalizeCamera(camera: CameraState): CameraState {
  return {
    target: [...camera.target],
    distance: clamp(camera.distance, MIN_DISTANCE, MAX_DISTANCE),
    yaw: wrapAngle(camera.yaw),
    pitch: clamp(camera.pitch, -POLE, POLE),
    flat: camera.flat,
  };
}

/** The model follows the pointer: dragging right turns it to the right, dragging down shows its top. */
export function orbit(camera: CameraState, dx: number, dy: number): CameraState {
  const limit = POLE - POLE_GAP;
  return {
    ...camera,
    yaw: wrapAngle(camera.yaw - dx * RADIANS_PER_PIXEL),
    pitch: clamp(camera.pitch + dy * RADIANS_PER_PIXEL, -limit, limit),
  };
}

/** Whatever is at the target's depth stays exactly under the pointer. */
export function pan(
  camera: CameraState,
  dx: number,
  dy: number,
  viewportHeight: number,
): CameraState {
  const scale = metresPerPixel(camera.distance, { width: 0, height: viewportHeight });
  const { right, up } = cameraBasis(camera);
  const sideways = moved(camera.target, right, -dx * scale);
  return { ...camera, target: moved(sideways, up, dy * scale) };
}

/** Exponential, so that every pixel feels the same near and far. Positive moves closer. */
export function zoom(camera: CameraState, pixels: number): CameraState {
  const distance = camera.distance * Math.exp(-pixels * ZOOM_PER_PIXEL);
  return { ...camera, distance: clamp(distance, MIN_DISTANCE, MAX_DISTANCE) };
}

export function viewFrom(camera: CameraState, side: ViewSide): CameraState {
  return { ...camera, ...SIDES[side] };
}

/** How far to the side the eye may be of what is still seen well: 70 degrees, as the cosine. */
const SEEN_WELL = 0.34;
/** After turning it is seen from the side as well, not flat like a picture. */
const TURNED_ANGLE = Math.PI / 5;

/** Turns as little as needed to see something from its front. Null looks the same from anywhere. */
export function facing(camera: CameraState, front: Vec3 | null): CameraState {
  const { back, up } = cameraBasis(camera);
  if (!front || dot(back, front) >= SEEN_WELL) return camera;
  // Towards the front on the shortest way; from exactly behind over the top.
  const beside = subtract(back, moved([0, 0, 0], front, dot(back, front)));
  const isBehind = Math.hypot(...beside) < 1e-3;
  const way = normalized(isBehind ? up : beside);
  const eye = moved(moved([0, 0, 0], front, Math.cos(TURNED_ANGLE)), way, Math.sin(TURNED_ANGLE));
  return normalizeCamera({
    ...camera,
    yaw: Math.atan2(eye[0], -eye[1]),
    pitch: Math.asin(clamp(eye[2], -1, 1)),
  });
}

/** Grows around its middle until every side has at least this length. */
export function atLeast(bounds: Bounds, side: number): Bounds {
  const [x, y, z] = centerOf(bounds);
  const half = side / 2;
  const { min, max } = bounds;
  return {
    min: [Math.min(min[0], x - half), Math.min(min[1], y - half), Math.min(min[2], z - half)],
    max: [Math.max(max[0], x + half), Math.max(max[1], y + half), Math.max(max[2], z + half)],
  };
}

/** Same viewing direction, all of `bounds` visible; without bounds the starting position. */
export function frameBounds(
  camera: CameraState,
  bounds: Bounds | null,
  aspect: number,
): CameraState {
  if (!bounds) {
    return {
      ...camera,
      target: [...DEFAULT_CAMERA.target],
      distance: DEFAULT_CAMERA.distance,
    };
  }
  const { right, up, back } = cameraBasis(camera);
  const tanVertical = Math.tan(FIELD_OF_VIEW / 2);
  const tanHorizontal = tanVertical * aspect;
  const target = centerOf(bounds);

  let distance = 0;
  for (const corner of cornersOf(bounds)) {
    const offset = subtract(corner, target);
    const reach = Math.max(
      Math.abs(dot(offset, right)) / tanHorizontal,
      Math.abs(dot(offset, up)) / tanVertical,
    );
    // A corner nearer to the eye than the target needs that much more distance.
    const nearer = camera.flat ? 0 : dot(offset, back);
    distance = Math.max(distance, reach * FRAME_MARGIN + nearer);
  }
  return { ...camera, target, distance: clamp(distance, MIN_DISTANCE, MAX_DISTANCE) };
}

/** `amount` runs from 0 to 1. Turns the short way round. */
export function blendCameras(from: CameraState, to: CameraState, amount: number): CameraState {
  if (amount >= 1) return to;
  const mix = (a: number, b: number) => a + (b - a) * amount;
  return {
    target: [
      mix(from.target[0], to.target[0]),
      mix(from.target[1], to.target[1]),
      mix(from.target[2], to.target[2]),
    ],
    distance: from.distance * (to.distance / from.distance) ** amount,
    yaw: wrapAngle(from.yaw + wrapAngle(to.yaw - from.yaw) * amount),
    pitch: mix(from.pitch, to.pitch),
    flat: to.flat,
  };
}

export function sameCamera(a: CameraState, b: CameraState): boolean {
  return (
    a.distance === b.distance &&
    a.yaw === b.yaw &&
    a.pitch === b.pitch &&
    a.flat === b.flat &&
    a.target.every((value, axis) => value === b.target[axis])
  );
}

/**
 * Depth range that contains `bounds` and everything up to `reach` metres from the eye.
 * `near` follows the distance: a fixed one would either cut small models or make far faces flicker.
 */
export function clipPlanes(
  camera: CameraState,
  bounds: Bounds | null,
  reach: number,
): { near: number; far: number } {
  const eye = eyePosition(camera);
  let far = Math.max(reach, camera.distance * 2);
  if (bounds) {
    for (const corner of cornersOf(bounds)) {
      far = Math.max(far, Math.hypot(...subtract(corner, eye)));
    }
  }
  // In the flat view nothing gets larger by being near, and what is behind the eye is seen too.
  return { near: camera.flat ? -far * 1.01 : camera.distance / 100, far: far * 1.01 };
}

/**
 * Metres between neighbouring lines of the grid, a power of ten, and how strongly they are drawn:
 * zooming out they fade from 1 to 0, and then every tenth line takes over.
 */
export function gridSpacing({ distance }: Pick<CameraState, 'distance'>): {
  spacing: number;
  strength: number;
} {
  const level = Math.log10(distance / 2);
  const power = Math.floor(level);
  return {
    spacing: Number((10 ** power).toPrecision(1)),
    strength: clamp((1 - (level - power)) / 0.4, 0, 1),
  };
}

/** The side that the camera looks at straight, if any. Computed angles may be a hair beside it. */
export function exactSide({ yaw, pitch }: Pick<CameraState, 'yaw' | 'pitch'>): ViewSide | null {
  const isNear = (a: number, b: number) => Math.abs(wrapAngle(a - b)) < 1e-4;
  const sides = Object.entries(SIDES) as [ViewSide, (typeof SIDES)[ViewSide]][];
  const found = sides.find(([, side]) => isNear(side.pitch, pitch) && isNear(side.yaw, yaw));
  return found?.[0] ?? null;
}

/** The side from which the camera looks more or less. */
export function nearestSide(camera: Pick<CameraState, 'yaw' | 'pitch'>): ViewSide {
  const { back } = cameraBasis(camera);
  const sides = Object.keys(SIDES) as ViewSide[];
  const facing = (side: ViewSide) => dot(back, cameraBasis(SIDES[side]).back);
  return sides.reduce((best, side) => (facing(side) > facing(best) ? side : best));
}

/**
 * How much smaller than usual a new shape is, so that it suits what the user looks at. For as long
 * as the squares of the grid are 1 m or larger it is not: 1 is then as large as a square. The
 * `last` one is kept while it can be seen well, since things that are added after each other
 * belong together.
 */
export function newShapeScale({ distance }: Pick<CameraState, 'distance'>, last: number): number {
  if (distance >= 2) return 1;
  const suits = last < 1 && distance >= 2 * last && distance <= 25 * last;
  return suits ? last : roundLength(distance / 10);
}

export function joined(a: Bounds, b: Bounds): Bounds {
  const each = (pick: (...values: number[]) => number, from: Vec3, to: Vec3): Vec3 => [
    pick(from[0], to[0]),
    pick(from[1], to[1]),
    pick(from[2], to[2]),
  ];
  return { min: each(Math.min, a.min, b.min), max: each(Math.max, a.max, b.max) };
}

export function centerOf({ min, max }: Bounds): Vec3 {
  return [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, (min[2] + max[2]) / 2];
}

function cornersOf({ min, max }: Bounds): Vec3[] {
  return [min[0], max[0]].flatMap((x) =>
    [min[1], max[1]].flatMap((y) => [min[2], max[2]].map((z): Vec3 => [x, y, z])),
  );
}

function clamp(value: number, low: number, high: number): number {
  return Math.min(Math.max(value, low), high);
}

/** Into (-PI, PI]; values already inside come back unchanged. */
function wrapAngle(angle: number): number {
  if (angle > -HALF_TURN && angle <= HALF_TURN) return angle;
  const turned = (angle + HALF_TURN) % (2 * HALF_TURN);
  return turned <= 0 ? turned + HALF_TURN : turned - HALF_TURN;
}
