import { describe, expect, it } from 'vitest';
import type { GroupInfo, ObjectInfo } from '../session';
import { DEFAULT_CAMERA, project, viewFrom } from './camera';
import { directionsOf, framed, unitsOf } from './frames';
import {
  ARROW_LENGTH,
  handleAt,
  handleAxes,
  partsTarget,
  transformTarget,
  type Axis,
} from './handles';
import { editInfo, objectInfo } from './testing';
import { startTransformDrag } from './transform-drag';
import type { ToolFrames, TransformTool } from './types';
import { WORLD_AXES, type Quat, type Vec3 } from './vectors';

const size = { width: 800, height: 600 };
const usual: ToolFrames = {
  move: { axes: 'world' },
  rotate: { around: 'middle', axes: 'world' },
  resize: { around: 'base', axes: 'own' },
};
/** Everything about the object itself. */
const own: ToolFrames = {
  move: { axes: 'own' },
  rotate: { around: 'origins', axes: 'own' },
  resize: { around: 'origins', axes: 'own' },
};
const [s, c] = [Math.sin(Math.PI / 12), Math.cos(Math.PI / 12)];
/** A sixth of a half turn, 30 degrees, around Z: X points a little to the back. */
const slanted: Quat = [0, 0, s, c];
const slantedX: Vec3 = [Math.cos(Math.PI / 6), Math.sin(Math.PI / 6), 0];

/** A cube of 1 m that stands on the ground at `x`. */
function cube(
  id: number,
  x: number,
  change: Partial<ObjectInfo> = {},
  rotation: Quat = [0, 0, 0, 1],
) {
  return objectInfo(id, {
    ...{
      selected: true,
      size: [1, 1, 1],
      boundsMin: [x - 0.5, -0.5, 0],
      boundsMax: [x + 0.5, 0.5, 1],
    },
    transform: { position: [x, 0, 0], rotation: [...rotation], scale: [1, 1, 1] },
    ...change,
  });
}
const group = (id: number, parent: number | null = null): GroupInfo => ({
  ...{ id, parent, name: { key: 'object.group', custom: null, number: 1 } },
});

function targetOf(
  objects: ObjectInfo[],
  tool: TransformTool,
  frames: ToolFrames,
  groups: GroupInfo[] = [],
) {
  const target = transformTarget(objects);
  if (!target) throw new Error('nothing selected');
  return framed(target, tool, frames, { objects, groups: () => groups, edited: null });
}

const close = (values: readonly number[]) =>
  values.map((value) => expect.closeTo(value, 5) as number);

function drag(
  objects: ObjectInfo[],
  [tool, axis]: [TransformTool, Axis | null],
  frames: ToolFrames,
  start: Vec3,
  camera = DEFAULT_CAMERA,
) {
  const at = (point: Vec3) => {
    const place = project(camera, size, point);
    if (!place) throw new Error('behind the eye');
    return place;
  };
  const target = targetOf(objects, tool, frames);
  const grabbed = axis === null ? start : undefined;
  const started = startTransformDrag({
    ...{ handle: { tool, axis }, target, camera, size, pointer: at(start), grabbed },
  });
  const free = { fine: false, snap: false };
  return {
    to: (point: Vec3, snap = false) => started.update({ pointer: at(point), fine: false, snap }),
    type: (typed: number) => started.update({ pointer: at(start), ...free, typed }),
    dock: (from: Vec3, to: Vec3) =>
      started.update({ pointer: at(start), ...free, dock: { from, to } }),
    lock: (next: Axis) => {
      started.toggleAxis(next);
    },
  };
}

describe('where the handles stand', () => {
  it('is the middle, unless a single thing turns around its own origin', () => {
    const one = [cube(1, 3)];
    expect(targetOf(one, 'rotate', usual).center).toEqual([3, 0, 0.5]);
    expect(targetOf(one, 'rotate', own)).toMatchObject({
      ...{ center: [3, 0, 0], frame: { params: { around: 'origins' } } },
    });
    // The cubes for resizing stay in the middle; only what they leave in place is different.
    expect(targetOf(one, 'resize', own)).toMatchObject({ center: [3, 0, 0.5], base: [3, 0, 0] });
    const middle: ToolFrames = { ...usual, resize: { around: 'middle', axes: 'own' } };
    expect(targetOf(one, 'resize', middle).base).toEqual([3, 0, 0.5]);
  });

  it('is the middle of all when each turns around its own origin', () => {
    const two = [cube(1, 0), cube(2, 4)];
    expect(targetOf(two, 'rotate', own)).toMatchObject({
      ...{ center: [2, 0, 0.5], frame: { params: { around: 'origins', axes: 'own' } } },
    });
  });

  it('is the origin of what the others follow', () => {
    const scene = [cube(1, 0), cube(2, 4, { follows: 1 })];
    const target = targetOf(scene, 'rotate', own);
    expect(target).toMatchObject({ center: [0, 0, 0], frame: { params: { axesOf: 1 } } });
    // Also when it is the only one that is selected, or the one between them is not.
    const alone = [cube(1, 0), cube(2, 4, { follows: 1, selected: false })];
    expect(targetOf(alone, 'rotate', own).center).toEqual([0, 0, 0]);
    expect(targetOf([...alone, cube(3, 8, { follows: 2 })], 'rotate', own).center).toEqual([
      0, 0, 0,
    ]);
  });

  it('is the middle of the base of a whole group, which is told to the core as a place', () => {
    const scene = [cube(1, 0, { group: 9 }), cube(2, 4, { group: 9 })];
    const target = targetOf(scene, 'rotate', own, [group(9)]);
    expect(target.center).toEqual([2, 0, 0]);
    expect(target.frame?.params.around).toBeUndefined();
  });
});

describe('what the core is told', () => {
  const params = (objects: ObjectInfo[], tool: TransformTool, frames: ToolFrames) =>
    targetOf(objects, tool, frames).frame?.params;
  const alike = [cube(1, 0), cube(2, 4)];
  const mixed = [cube(1, 0), cube(2, 4, {}, slanted)];

  it('names only what is not usual for the command', () => {
    expect(params(alike, 'move', usual)).toBeUndefined();
    expect(params(alike, 'rotate', usual)).toEqual({ around: 'middle' });
    expect(params(alike, 'resize', usual)).toEqual({});
    expect(params(alike.slice(0, 1), 'resize', usual)).toEqual({ around: 'origins' });
    expect(params(alike.slice(0, 1), 'rotate', own)).toEqual({ around: 'origins', axes: 'own' });
    const world: ToolFrames = { ...usual, resize: { around: 'base', axes: 'world' } };
    expect(params(alike, 'resize', world)).toEqual({ axes: 'world' });
  });

  it('names one object if several that are turned differently change together', () => {
    const together: ToolFrames = { ...usual, rotate: { around: 'middle', axes: 'own' } };
    expect(params(mixed, 'rotate', together)).toEqual({ around: 'middle', axesOf: 1 });
    expect(params(mixed, 'resize', usual)).toEqual({ axesOf: 1 });
    expect(params(mixed, 'resize', own)).toEqual({ around: 'origins' });
  });
});

describe('handles along the axes of the object', () => {
  const scene = [cube(1, 0, {}, slanted)];

  it('point there, and are found there', () => {
    for (const tool of ['move', 'rotate', 'resize'] as const) {
      expect(handleAxes(tool, targetOf(scene, tool, own))?.[0], tool).toEqual(close(slantedX));
    }
    const world: ToolFrames = { ...usual, resize: { around: 'base', axes: 'world' } };
    expect(handleAxes('resize', targetOf(scene, 'resize', world))).toBe(WORLD_AXES);
    expect(directionsOf([0, 0, 0, 1])).toBe(WORLD_AXES);

    const camera = viewFrom(DEFAULT_CAMERA, 'top');
    const target = targetOf(scene, 'move', own);
    const middle = project(camera, size, target.center);
    if (!middle) throw new Error('behind the eye');
    const [x, y] = [
      middle.x + slantedX[0] * ARROW_LENGTH * 0.8,
      middle.y - slantedX[1] * ARROW_LENGTH * 0.8,
    ];
    expect(handleAt({ x, y }, 'move', target, camera, size)?.axis).toBe(0);
    expect(handleAt({ x, y }, 'move', targetOf(scene, 'move', usual), camera, size)).toBeNull();
  });

  it('move along them: dragged, snapped, docked and typed', () => {
    const { to, type, dock } = drag(scene, ['move', 0], own, [0, 0, 0.5]);
    const way = (length: number) => close(slantedX.map((value) => value * length));
    const there: Vec3 = [slantedX[0] * 1.03, slantedX[1] * 1.03, 0.5];
    expect(to(there)).toEqual({
      command: { name: 'object.move', params: { objects: [1], offset: way(1.03) } },
      info: { kind: 'move', axis: 0, offset: way(1.03), own: close([1.03, 0, 0]) },
    });
    expect(to(there, true)?.info).toMatchObject({ offset: way(1), own: close([1, 0, 0]) });
    expect(type(2)?.info).toMatchObject({ offset: way(2) });
    // Only as far as the place lies along the arrow.
    expect(dock([0, 0, 0], [0, 2, 5])?.info).toMatchObject({ offset: way(1) });
  });

  it('are what X, Y and Z lock to', () => {
    const { to, lock, type } = drag(scene, ['move', null], own, [0, 0, 0]);
    expect(to([1, 0, 0])?.info).toMatchObject({
      ...{ axis: null, offset: close([1, 0, 0]), own: close([slantedX[0], -0.5, 0]) },
    });
    // The first number goes where the object has been going so far.
    expect(type(2)?.info).toMatchObject({ axis: 0, own: close([2, 0, 0]) });
    lock(1);
    // Y of the object: to the back and a little to the left.
    expect(to([-slantedX[1], slantedX[0], 0])?.info).toMatchObject({
      ...{ axis: 1, own: close([0, 1, 0]) },
    });
  });

  it('turn and stretch along them', () => {
    const turn = drag(scene, ['rotate', 0], own, [0, 0, 0.8]).type(90);
    expect(turn?.command).toEqual({
      name: 'object.rotate',
      params: {
        ...{ objects: [1], axis: [1, 0, 0], angle: Math.PI / 2, pivot: [0, 0, 0] },
        ...{ around: 'origins', axes: 'own' },
      },
    });
    expect(drag(scene, ['resize', 0], own, [0.4, 0.2, 0.5]).type(2)?.info).toMatchObject({
      size: close([2, 1, 1]),
    });
  });

  it('count in times when the size along them is not known', () => {
    const world: ToolFrames = { ...usual, resize: { around: 'middle', axes: 'world' } };
    expect(drag(scene, ['resize', 0], world, [0.5, 0, 0.5]).type(2)).toEqual({
      command: {
        name: 'object.resize',
        params: {
          ...{ objects: [1], factor: [2, 1, 1], pivot: [0, 0, 0.5] },
          ...{ around: 'middle', axes: 'world' },
        },
      },
      info: { kind: 'resize', axis: 0, factor: 2, size: null },
    });
    // In all directions at once it is known, and so it is for an object that is not turned.
    expect(drag(scene, ['resize', null], world, [0, 0, 0.5]).type(2)?.info).toMatchObject({
      size: [2, 2, 2],
    });
    expect(drag([cube(1, 0)], ['resize', 0], world, [0.5, 0, 0.5]).type(2)?.info).toMatchObject({
      size: [2, 1, 1],
    });
  });
});

describe('parts of an object', () => {
  const owner = cube(1, 3, {}, slanted);
  const parts = (tool: TransformTool, frames: ToolFrames) => {
    const target = partsTarget(editInfo({ middle: [3, 0, 1] }), [owner]);
    if (!target) throw new Error('nothing selected');
    return framed(target, tool, frames, { objects: [owner], groups: () => [], edited: 1 });
  };

  it('turn along the axes of the object, which the core gets as directions', () => {
    const target = parts('rotate', own);
    expect(target.center).toEqual([3, 0, 0]);
    const pointer = { x: 400, y: 300 };
    const started = startTransformDrag({
      ...{ handle: { tool: 'rotate', axis: 0 }, target, camera: DEFAULT_CAMERA, size, pointer },
    });
    expect(started.update({ pointer, fine: false, snap: false, typed: 90 })?.command).toEqual({
      name: 'mesh.rotate',
      params: { axis: close(slantedX), angle: Math.PI / 2, pivot: [3, 0, 0] },
    });
    expect(parts('rotate', usual).center).toEqual([3, 0, 1]);
    expect(parts('rotate', usual).frame).toBeUndefined();
    expect(handleAxes('move', parts('move', own))?.[0]).toEqual(close(slantedX));
  });

  it('stretch only along these axes, whatever was chosen', () => {
    const world: ToolFrames = { ...usual, resize: { around: 'origins', axes: 'world' } };
    const target = parts('resize', world);
    expect(handleAxes('resize', target)?.[0]).toEqual(close(slantedX));
    expect(target).toMatchObject({ center: [3, 0, 1], base: [3, 0, 0] });
  });
});

describe('what turns as one', () => {
  const ids = (chosen: ObjectInfo[], objects: ObjectInfo[], groups: GroupInfo[]) =>
    unitsOf(chosen, objects, groups).map((unit) => unit.map(({ id }) => id).toSorted());

  it('is a whole group, the outermost one, but not a part of it', () => {
    const scene = [
      cube(1, 0, { group: 8 }),
      cube(2, 2, { group: 8 }),
      cube(3, 4, { group: 9 }),
      cube(4, 6),
    ];
    const groups = [group(8, 9), group(9)];
    expect(ids(scene, scene, groups)).toEqual([[1, 2, 3], [4]]);
    expect(ids(scene.slice(0, 2), scene, groups)).toEqual([[1, 2]]);
    expect(ids(scene.slice(1, 3), scene, groups)).toEqual([[2], [3]]);
    // What is hidden cannot be selected, and nobody misses it.
    const hidden = scene.map((it) => (it.id === 1 ? { ...it, visible: false } : it));
    expect(ids(hidden.slice(1, 3), hidden, groups)).toEqual([[2, 3]]);
  });

  it('is what follows another one, also over one that is not selected', () => {
    const scene = [cube(1, 0, { follows: 2 }), cube(2, 2, { follows: 3 }), cube(3, 4), cube(4, 6)];
    expect(ids(scene, scene, [])).toEqual([[1, 2, 3], [4]]);
    expect(
      ids(
        [scene[0], scene[2]].flatMap((it) => it ?? []),
        scene,
        [],
      ),
    ).toEqual([[1, 3]]);
  });
});
