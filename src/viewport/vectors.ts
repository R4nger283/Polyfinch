/** Small vector maths for pure code; Three.js classes stay in the drawing files. */

export type Vec3 = [number, number, number];
export type Quat = readonly [x: number, y: number, z: number, w: number];

export const WORLD_AXES: readonly [Vec3, Vec3, Vec3] = [
  [1, 0, 0],
  [0, 1, 0],
  [0, 0, 1],
];

/** `point + direction * length` */
export const moved = (point: Vec3, direction: Vec3, length: number): Vec3 => [
  point[0] + direction[0] * length,
  point[1] + direction[1] * length,
  point[2] + direction[2] * length,
];

export const subtract = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];

export const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

export const cross = (a: Vec3, b: Vec3): Vec3 => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];

/** A zero vector stays zero. */
export function normalized(vector: Vec3): Vec3 {
  const length = Math.hypot(...vector) || 1;
  return [vector[0] / length, vector[1] / length, vector[2] / length];
}

export function rotated(vector: Vec3, [x, y, z, w]: Quat): Vec3 {
  const axis: Vec3 = [x, y, z];
  const twice = cross(axis, vector).map((value) => value * 2) as Vec3;
  return moved(moved(vector, twice, w), cross(axis, twice), 1);
}

/** Two directions that form a right-handed frame with `axis`. */
export function acrossFrom(axis: Vec3): [Vec3, Vec3] {
  const helper: Vec3 = Math.abs(axis[2]) < 0.9 ? [0, 0, 1] : [1, 0, 0];
  const u = normalized(cross(helper, axis));
  return [u, cross(axis, u)];
}
