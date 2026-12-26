/** Where the handles of the transform tools are, and which one is under the pointer. */
import type { CutHit, EditInfo, ObjectId, ObjectInfo } from '../session';
import { cameraBasis, metresPerPixel, project, type ScreenSize } from './camera';
import type { Frame } from './frames';
import type { CameraState, DragTool, ScreenPoint } from './types';
import { WORLD_AXES, acrossFrom, dot, moved, rotated, type Vec3 } from './vectors';

export type Axis = 0 | 1 | 2;
export const AXES: readonly Axis[] = [0, 1, 2];

/**
 * `axis: null` is the middle handle of the resize tool (all directions at once), and the only
 * handle of the tools that pull out and inset.
 */
export interface Handle {
  tool: DragTool;
  axis: Axis | null;
}

/** What the tools act on: the selected objects that can be seen, or parts of the edited one. */
export interface TransformTarget {
  /** Null for the selected parts of the object that is being edited. */
  objects: ObjectId[] | null;
  /** Middle of everything; the handles stand here, and things turn around it. */
  center: Vec3;
  /** Middle of the ground side: stays in place while resizing, so nothing sinks into the ground. */
  base: Vec3;
  /** Directions in which the resize tool stretches; null when the objects are turned differently. */
  ownAxes: readonly [Vec3, Vec3, Vec3] | null;
  /** Real size of a single object. */
  size: Vec3 | null;
  /** Where parts are pulled out to; null for objects and if parts go different ways. */
  pull: Vec3 | null;
  /** There is a picture among them, so nothing can be stretched in one direction only. */
  keepsProportions?: true;
  /** Missing if everything is as usual: only resizing goes along the axes of the object. */
  frame?: Frame;
}

export function transformTarget(objects: readonly ObjectInfo[]): TransformTarget | null {
  const chosen = objects.filter(({ selected, visible }) => selected && visible);
  const [first] = chosen;
  if (!first) return null;
  // The handles belong around what is there to be seen, not around the holes in it.
  const shown = chosen.some(({ seen }) => seen) ? chosen.filter(({ seen }) => seen) : chosen;
  const min: Vec3 = [Infinity, Infinity, Infinity];
  const max: Vec3 = [-Infinity, -Infinity, -Infinity];
  for (const { boundsMin, boundsMax } of shown) {
    for (const axis of AXES) {
      min[axis] = Math.min(min[axis], boundsMin[axis]);
      max[axis] = Math.max(max[axis], boundsMax[axis]);
    }
  }
  const center: Vec3 = [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, (min[2] + max[2]) / 2];
  const { rotation, position } = first.transform;
  const turnedAlike = chosen.every(({ transform }) =>
    transform.rotation.every((value, index) => value === rotation[index]),
  );
  const hasPicture = chosen.some(({ image }) => image);
  const single = chosen.length === 1;
  const [x, y, z] = WORLD_AXES;
  return {
    objects: chosen.map(({ id }) => id),
    center,
    base: single ? [...position] : [center[0], center[1], min[2]],
    ownAxes: turnedAlike
      ? [rotated(x, rotation), rotated(y, rotation), rotated(z, rotation)]
      : null,
    ...(hasPicture && { keepsProportions: true }),
    size: single ? [...first.size] : null,
    pull: null,
  };
}

/** The same for parts of an object. They keep their middle in place when they are resized. */
export function partsTarget(
  { object, middle, direction }: EditInfo,
  objects: readonly ObjectInfo[],
): TransformTarget | null {
  const owner = objects.find(({ id }) => id === object);
  if (!middle || !owner) return null;
  const { rotation } = owner.transform;
  const [x, y, z] = WORLD_AXES;
  return {
    objects: null,
    center: [...middle],
    base: [...middle],
    ownAxes: [rotated(x, rotation), rotated(y, rotation), rotated(z, rotation)],
    size: null,
    pull: direction && [...direction],
  };
}

/** For a new line, which needs nothing to be selected. */
export const cutTarget = ({ rail }: CutHit): TransformTarget => ({
  ...{ objects: null, center: rail.from, base: rail.from },
  ...{ ownAxes: null, size: null, pull: null },
});

// CSS pixels.
export const ARROW_LENGTH = 92;
export const RING_RADIUS = 78;
const MIDDLE_RADIUS = 13;
const REACH = 9;
/** The part next to the middle belongs to no arrow; there all of them are equally near. */
const ARROW_START = 0.2;

/** An arrow that points at the viewer is only a dot and would move things wildly. */
export const isUsable = (axis: Vec3, camera: CameraState): boolean =>
  Math.abs(dot(axis, cameraBasis(camera).back)) < 0.97;

/** A ring point counts as visible unless it is clearly behind the middle; in ring radii. */
export const RING_BACK = -0.15;

export function handleAxes(tool: DragTool, target: TransformTarget) {
  if (tool === 'resize' && target.keepsProportions) return null;
  if (target.frame) return target.frame.axes;
  if (tool === 'resize') return target.ownAxes;
  return tool === 'move' || tool === 'rotate' ? WORLD_AXES : null;
}

/** Whether something in the middle can be taken; cuts begin anywhere on the model instead. */
export const hasMiddle = (tool: DragTool) =>
  tool !== 'move' && tool !== 'rotate' && tool !== 'cutLoop';

/** The arrow for pulling out; null when a handle in the middle has to do. */
export const pullArrow = (tool: DragTool, { pull }: TransformTarget, camera: CameraState) =>
  tool === 'extrude' && pull && isUsable(pull, camera) ? pull : null;

export function handleAt(
  pointer: ScreenPoint,
  tool: DragTool,
  target: TransformTarget,
  camera: CameraState,
  size: ScreenSize,
): Handle | null {
  const middle = project(camera, size, target.center);
  if (!middle) return null;
  const scale = metresPerPixel(middle.depth, size);
  const arrow = pullArrow(tool, target, camera);
  if (arrow) {
    const tip = project(camera, size, moved(target.center, arrow, ARROW_LENGTH * scale));
    const away = tip ? distanceToSegment(pointer, middle, tip) : Infinity;
    return away <= REACH ? { tool, axis: null } : null;
  }
  if (hasMiddle(tool) && distance(pointer, middle) <= MIDDLE_RADIUS) return { tool, axis: null };

  let best: Handle | null = null;
  let nearest = REACH;
  for (const axis of AXES) {
    const direction = handleAxes(tool, target)?.[axis];
    if (!direction) continue;
    const line =
      tool === 'rotate'
        ? ringPoints(target.center, direction, RING_RADIUS * scale, camera)
        : [ARROW_START, 1].map((part) =>
            moved(target.center, direction, part * ARROW_LENGTH * scale),
          );
    if (tool !== 'rotate' && !isUsable(direction, camera)) continue;
    const places = line.map((point) => point && project(camera, size, point));
    for (let index = 1; index < places.length; index += 1) {
      const [from, to] = [places[index - 1], places[index]];
      if (!from || !to) continue;
      const away = distanceToSegment(pointer, from, to);
      if (away < nearest) {
        nearest = away;
        best = { tool, axis };
      }
    }
  }
  return best;
}

/** Points around the ring; null where it runs behind the middle. */
function ringPoints(center: Vec3, axis: Vec3, radius: number, camera: CameraState) {
  const steps = 64;
  const [u, v] = acrossFrom(axis);
  const { back } = cameraBasis(camera);
  return Array.from({ length: steps + 1 }, (_, step) => {
    const angle = (2 * Math.PI * step) / steps;
    const [c, s] = [Math.cos(angle), Math.sin(angle)];
    if (c * dot(u, back) + s * dot(v, back) < RING_BACK) return null;
    return moved(moved(center, u, c * radius), v, s * radius);
  });
}

const distance = (a: ScreenPoint, b: ScreenPoint) => Math.hypot(a.x - b.x, a.y - b.y);

function distanceToSegment(point: ScreenPoint, a: ScreenPoint, b: ScreenPoint): number {
  const [dx, dy] = [b.x - a.x, b.y - a.y];
  const squared = dx * dx + dy * dy;
  const along = squared === 0 ? 0 : ((point.x - a.x) * dx + (point.y - a.y) * dy) / squared;
  const part = Math.min(Math.max(along, 0), 1);
  return distance(point, { x: a.x + part * dx, y: a.y + part * dy });
}
