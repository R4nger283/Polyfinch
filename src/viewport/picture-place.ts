/** Where a new reference picture goes. Pure, like the camera maths. */
import type { NewImage, ObjectInfo } from '../session';
import {
  cameraBasis,
  metresPerPixel,
  nearestSide,
  project,
  viewFrom,
  type ScreenSize,
} from './camera';
import type { CameraState } from './types';
import { moved, type Vec3 } from './vectors';

export type PicturePlace = Required<Pick<NewImage, 'position' | 'width' | 'facing'>> & {
  /** Whether all of it can be seen without moving the camera. */
  isInView: boolean;
};

/** Of the height of the view. */
const LARGEST_PART = 0.5;

/**
 * Upright (from above: flat) and turned towards the user, behind everything that is there already,
 * so that the model stands in front of its picture. A second one goes beside the first. All numbers
 * are round, because the user sees them in the properties.
 */
export function placeForPicture(
  camera: CameraState,
  size: ScreenSize,
  [columns, rows]: readonly [number, number],
  objects: readonly ObjectInfo[],
): PicturePlace {
  const facing = nearestSide(camera);
  const { right, up, back } = cameraBasis(viewFrom(camera, facing));
  const [across, upwards, depth] = [axisOf(right), axisOf(up), axisOf(back)];

  const span = metresPerPixel(camera.distance, size) * size.height * LARGEST_PART;
  const width = roundedDown(Math.min(span, (span * columns) / rows));
  const height = (width * rows) / columns;
  const step = width / 10;
  const rounded = (value: number) => clean(Math.round(value / step) * step);

  const middle: Vec3 = [0, 0, 0];
  middle[across] = rounded(camera.target[across]);
  middle[upwards] = rounded(camera.target[upwards]);
  // It stands on the ground unless the user looks at something high above.
  if (upwards === 2) middle[2] = Math.max(middle[2], clean(height / 2));

  const visible = objects.filter((object) => object.visible);
  const isBeside = ({ image, boundsMin, boundsMax }: ObjectInfo) =>
    image !== undefined && boundsMax[depth] - boundsMin[depth] < step / 100;
  const neighbours = visible.filter(isBeside);
  /** How far away from the user, in the direction of the picture. */
  const farEnd = ({ boundsMin, boundsMax }: ObjectInfo) =>
    back[depth] > 0 ? -boundsMin[depth] : boundsMax[depth];
  const others = visible.filter((object) => !isBeside(object));
  let away = Math.max(...others.map(farEnd), -Infinity);
  // A plan lies on the ground, just deep enough that the grid is still seen on it.
  if (facing === 'top') away = Math.max(away, 0) + width / 1000;
  else if (away > -Infinity) away = Math.ceil((away + step / 2) / step) * step;
  away = Math.max(away, ...neighbours.map(farEnd));
  middle[depth] = away === -Infinity ? 0 : clean(back[depth] > 0 ? -away : away);

  for (const { boundsMin, boundsMax } of [...neighbours].sort(
    (a, b) => a.boundsMin[across] - b.boundsMin[across],
  )) {
    const isBlocked = (axis: 0 | 1 | 2, side: number) =>
      boundsMin[axis] < middle[axis] + side / 2 && boundsMax[axis] > middle[axis] - side / 2;
    if (!isBlocked(across, width) || !isBlocked(upwards, height)) continue;
    middle[across] = clean(Math.ceil((boundsMax[across] + step / 2) / step) * step + width / 2);
  }

  const corners = [-1, 1].flatMap((x) =>
    [-1, 1].map((z) => moved(moved(middle, right, (x * width) / 2), up, (z * height) / 2)),
  );
  const isInView = corners.every((corner) => {
    const seen = project(camera, size, corner);
    return seen && seen.x >= 0 && seen.x <= size.width && seen.y >= 0 && seen.y <= size.height;
  });
  return { position: middle, width, facing, isInView };
}

/** For directions along an axis, also when they are not quite exact. */
const axisOf = (direction: Vec3): 0 | 1 | 2 =>
  ([0, 1, 2] as const).find((axis) => Math.abs(direction[axis]) > 0.9) ?? 0;

/** To 1, 2 or 5 times a power of ten. */
function roundedDown(value: number): number {
  const power = 10 ** Math.floor(Math.log10(value));
  return clean(([5, 2].find((part) => part * power <= value) ?? 1) * power);
}

/** 0.30000000000000004 becomes 0.3, and -0 becomes 0. */
const clean = (value: number): number => Number(value.toPrecision(12)) + 0;
