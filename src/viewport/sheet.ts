/** Flat sheets in the scene, on which lines are drawn. */
import type { CoreSession, Ray } from '../session';
import { cameraBasis, type Bounds } from './camera';
import type { CameraState } from './types';
import {
  cross,
  dot,
  moved,
  normalized,
  rotated,
  subtract,
  WORLD_AXES,
  type Quat,
  type Vec3,
} from './vectors';

/** A place on a sheet: how far to the right of its origin and how far up, in metres. */
export type Spot = readonly [x: number, y: number];

export interface Sheet {
  origin: Vec3;
  /** These three are one metre long and at right angles to each other. */
  right: Vec3;
  up: Vec3;
  /** Towards whoever reads it. */
  front: Vec3;
}

const UP: Vec3 = [0, 0, 1];
export const GROUND: Sheet = { origin: [0, 0, 0], right: [1, 0, 0], up: [0, 1, 0], front: UP };

/** What is less than this out of the direction of a sheet lies in it. */
const FLAT = 1e-3;
/** Lines of sight that are steeper to it, as a sine, say too little about a place on a sheet. */
const EDGE_ON = 0.03;

export const isLevel = ({ front }: Sheet) => Math.abs(front[2]) > 1 - FLAT;

/** Where a line of sight meets a sheet; null beside it, or if the sheet is seen from its edge. */
export function meet({ origin, right, up, front }: Sheet, ray: Ray): Spot | null {
  const slope = dot(ray.direction, front);
  if (Math.abs(slope) < EDGE_ON * Math.hypot(...ray.direction)) return null;
  const way = dot(subtract(origin, ray.origin), front) / slope;
  if (way <= 0) return null;
  const place = subtract(moved(ray.origin, ray.direction, way), origin);
  return [dot(place, right), dot(place, up)];
}

export const placeOn = ({ origin, right, up }: Sheet, [x, y]: Spot): Vec3 =>
  moved(moved(origin, right, x), up, y);

/** How a sheet that lies on the ground has to be turned: around the X, then the Y, then the Z axis. */
export function degreesOf({ right, up, front }: Sheet): Vec3 {
  const angles = [
    Math.atan2(up[2], front[2]),
    Math.asin(Math.min(Math.max(-right[2], -1), 1)),
    Math.atan2(right[1], right[0]),
  ];
  // Adding 0 turns -0 into 0.
  return angles.map((angle) => Math.round((angle * 180e6) / Math.PI) / 1e6 + 0) as Vec3;
}

/**
 * On a flat face, turned towards the viewer and as straight to its object as it can lie there.
 * Null for a face without an area.
 */
export function sheetOnFace(
  corners: readonly Vec3[],
  { position, rotation }: { position: Vec3; rotation: Quat },
  sight: Vec3,
): Sheet | null {
  const [first] = corners;
  if (!first) return null;
  const total = areaOf(corners, first);
  if (Math.hypot(...total) === 0) return null;
  const front = normalized(dot(total, sight) > 0 ? moved([0, 0, 0], total, -1) : total);
  const level: Vec3 = Math.abs(front[2]) > 1 - FLAT ? [1, 0, 0] : normalized(cross(UP, front));
  const own = WORLD_AXES.map((axis) => rotated(axis, rotation))
    .flatMap((axis) => [axis, moved([0, 0, 0], axis, -1)])
    .filter((axis) => Math.abs(dot(axis, front)) < FLAT);
  const along = own.reduce((best, axis) => (dot(axis, level) > dot(best, level) ? axis : best), [
    ...(own[0] ?? level),
  ] as Vec3);
  const right = normalized(moved(along, front, -dot(along, front)));
  return {
    // Its middle is that of the object, so that round numbers lie evenly around that.
    origin: moved(position, front, dot(subtract(first, position), front)),
    ...{ right, up: cross(front, right), front },
  };
}

/** Of all triangles between the first corner and the sides, which is right for bent faces too. */
const areaOf = (corners: readonly Vec3[], first: Vec3) =>
  corners.reduce<Vec3>(
    (sum, corner, index) => {
      const next = corners[(index + 1) % corners.length] ?? first;
      return moved(sum, cross(subtract(corner, first), subtract(next, first)), 1);
    },
    [0, 0, 0],
  );

/** Straight to the front of a sheet, the right way up. */
export const viewOf = (camera: CameraState, { right, front }: Sheet): CameraState => ({
  ...camera,
  yaw: Math.atan2(right[1], right[0]),
  pitch: Math.asin(Math.min(Math.max(front[2], -1), 1)),
});
export const looksAt = (camera: CameraState, { front }: Sheet): boolean =>
  dot(cameraBasis(camera).back, front) > 1 - FLAT * FLAT;

/**
 * The reference picture whose outline somebody will want to follow: the selected one, or else the
 * newest. Null without one, and for a plan on the ground if something `upright` is drawn.
 */
export function pictureToFollow(
  session: Pick<CoreSession, 'objects' | 'faceCorners'>,
  upright: boolean,
): { sheet: Sheet; bounds: Bounds } | null {
  const pictures = session.objects().filter(({ image, seen }) => image && seen);
  const picture = pictures.find(({ selected }) => selected) ?? pictures.at(-1);
  if (!picture) return null;
  const corners = session.faceCorners(picture.id, 0);
  const [first] = corners;
  const back = first && moved([0, 0, 0], areaOf(corners, first), -1);
  const sheet = back && sheetOnFace(corners, picture.transform, back);
  if (!sheet || (upright && Math.abs(sheet.front[2]) > 0.5)) return null;
  return { sheet, bounds: { min: picture.boundsMin, max: picture.boundsMax } };
}

/** Upright, through the middle of the view and straight to the world, for looking from the side. */
export function uprightSheet(camera: CameraState): Sheet {
  const { back } = cameraBasis(camera);
  const isSide = Math.abs(back[0]) > Math.abs(back[1]);
  const front: Vec3 = isSide ? [Math.sign(back[0]), 0, 0] : [0, Math.sign(back[1]) || -1, 0];
  return {
    origin: moved([0, 0, 0], front, dot(camera.target, front)),
    ...{ right: cross(UP, front), up: UP, front },
  };
}

/** Upright and turned towards the viewer: x = 0 is an upright axis through `middle`. */
export function sheetAtAxis(camera: CameraState, [x, y]: Vec3): Sheet {
  const { right } = cameraBasis(camera);
  return { origin: [x, y, 0], right, up: UP, front: cross(right, UP) };
}
