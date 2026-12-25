import { describe, expect, it } from 'vitest';
import { project, viewFrom, DEFAULT_CAMERA } from './camera';
import {
  ARROW_LENGTH,
  RING_RADIUS,
  handleAt,
  handleAxes,
  partsTarget,
  transformTarget,
  type Axis,
  type TransformTarget,
} from './handles';
import { snapStep, startTransformDrag, type DragInput } from './transform-drag';
import type { CameraState, DragTool, TransformTool, ViewSide } from './types';
import { WORLD_AXES, type Vec3 } from './vectors';
import { editInfo, objectInfo } from './testing';

const size = { width: 800, height: 600 };
const free = { fine: false, snap: false };
const snap = { fine: false, snap: true };
const from = (side: ViewSide): CameraState => viewFrom(DEFAULT_CAMERA, side);

const cube = objectInfo(7, { boundsMin: [-0.5, -0.5, 0], boundsMax: [0.5, 0.5, 1] });
const cubeTarget = () => {
  const target = transformTarget([{ ...cube, selected: true, size: [1, 1, 1] }]);
  if (!target) throw new Error('nothing selected');
  return target;
};

function at(camera: CameraState, point: Vec3) {
  const place = project(camera, size, point);
  if (!place) throw new Error('behind the eye');
  return place;
}

function start(tool: TransformTool, axis: Axis | null, camera: CameraState, point: Vec3) {
  const pointer = at(camera, point);
  const target = cubeTarget();
  const grabbed = axis === null ? point : undefined;
  const drag = startTransformDrag({
    ...{ handle: { tool, axis }, target, camera, size, pointer, grabbed },
  });
  const pull = (place: DragInput['pointer'], keys: Omit<DragInput, 'pointer'>) =>
    drag.update({ pointer: place, ...keys });
  /** Drags on to a point of the model. */
  const to = (next: Vec3, keys: Omit<DragInput, 'pointer'> = free) => pull(at(camera, next), keys);
  const type = (typed: number) => pull(pointer, { ...free, typed })?.info;
  return { drag, to, pull, type, pointer };
}

const close = (values: readonly number[]) =>
  values.map((value) => expect.closeTo(value, 5) as number);

describe('moving', () => {
  it('follows the pointer exactly on the ground', () => {
    const { to } = start('move', null, DEFAULT_CAMERA, [0.2, -0.1, 1]);
    expect(to([1.2, 1.9, 1])?.command).toEqual({
      name: 'object.move',
      params: { objects: [7], offset: close([1, 2, 0]) },
    });
  });

  it('moves up and down when the ground is seen from the side', () => {
    const { to } = start('move', null, from('front'), [0, -0.5, 0.5]);
    expect(to([0.7, -0.5, 1.3])?.info).toMatchObject({ offset: close([0.7, 0, 0.8]) });
  });

  it('keeps to the axis of its arrow, and to one chosen with a key', () => {
    const arrow = start('move', 0, DEFAULT_CAMERA, [0, 0, 0.5]);
    expect(arrow.to([1.5, 0, 0.5])?.info).toMatchObject({ axis: 0, offset: close([1.5, 0, 0]) });

    const { drag, to } = start('move', null, DEFAULT_CAMERA, [0, 0, 0]);
    drag.toggleAxis(2);
    expect(to([0, 0, 2])?.info).toMatchObject({ axis: 2, offset: close([0, 0, 2]) });
    drag.toggleAxis(2);
    expect(to([1, 1, 0])?.info).toMatchObject({ axis: null, offset: close([1, 1, 0]) });
  });

  it('lands on round places when it snaps, even from a crooked start', () => {
    const { to } = start('move', null, DEFAULT_CAMERA, [0, 0, 0]);
    const offset = to([1.234, 0.512, 0], snap)?.info;
    expect(offset).toMatchObject({ offset: close([1.2, 0.5, 0]) });
  });

  it('docks with one of its points, along a locked axis only that far', () => {
    const { drag, to } = start('move', null, DEFAULT_CAMERA, [0, 0, 0]);
    const dock = { from: [0.5, 0.5, 1], to: [2, 0.4, 3] } satisfies DragInput['dock'];
    const offset = () => to([1, 1, 0], { ...snap, dock })?.info;
    expect(offset()).toMatchObject({ axis: null, offset: close([1.5, -0.1, 2]) });
    drag.toggleAxis(2);
    expect(offset()).toMatchObject({ axis: 2, offset: close([0, 0, 2]) });
    // A typed number says more than a place.
    expect(to([1, 1, 0], { ...snap, dock, typed: 5 })?.info).toMatchObject({
      offset: close([0, 0, 5]),
    });
  });

  it('is ten times slower with Shift, without a jump', () => {
    const { pull, pointer } = start('move', 0, from('front'), [0, 0, 0.5]);
    const x = (dx: number, fine: boolean) => {
      const result = pull({ x: pointer.x + dx, y: pointer.y }, { fine, snap: false });
      return result?.info.kind === 'move' ? result.info.offset[0] : NaN;
    };
    const hundred = x(100, false);
    expect(x(100, true)).toBeCloseTo(hundred, 9);
    expect(x(200, true)).toBeCloseTo(hundred * 1.1, 9);
    expect(x(300, false)).toBeCloseTo(hundred * 2.1, 9);
  });

  it('has no answer above the horizon', () => {
    const { pull } = start('move', null, { ...DEFAULT_CAMERA, pitch: 0.3 }, [0, 0, 0]);
    expect(pull({ x: 400, y: -500 }, free)).toBeNull();
  });
});

describe('rotating', () => {
  it('turns with the pointer around the middle', () => {
    const { to } = start('rotate', 2, from('top'), [0.8, 0, 0.5]);
    expect(to([0, 0.8, 0.5])?.command).toEqual({
      name: 'object.rotate',
      params: {
        ...{ objects: [7], axis: [0, 0, 1], pivot: [0, 0, 0.5] },
        angle: expect.closeTo(Math.PI / 2, 5) as number,
      },
    });
  });

  it('can go round more than once', () => {
    const { to } = start('rotate', 2, from('top'), [0.8, 0, 0.5]);
    let angle = 0;
    for (let quarter = 1; quarter <= 6; quarter += 1) {
      const turn = (quarter * Math.PI) / 2;
      const info = to([0.8 * Math.cos(turn), 0.8 * Math.sin(turn), 0.5])?.info;
      if (info?.kind === 'rotate') ({ angle } = info);
    }
    expect(angle).toBeCloseTo(3 * Math.PI, 5);
  });

  it('snaps to 15 degrees', () => {
    const { to } = start('rotate', 2, from('top'), [0.8, 0, 0.5]);
    const angle = (20 * Math.PI) / 180;
    expect(to([0.8 * Math.cos(angle), 0.8 * Math.sin(angle), 0.5], snap)?.info).toMatchObject({
      angle: expect.closeTo(Math.PI / 12, 9) as number,
    });
  });

  it('works on a ring that is seen from the side: the front follows the pointer', () => {
    const { pull, pointer } = start('rotate', 2, from('front'), [0, -0.5, 0.5]);
    const info = pull({ x: pointer.x + RING_RADIUS, y: pointer.y }, free)?.info;
    // The front of the object goes to the right: counter-clockwise from above.
    expect(info).toMatchObject({ kind: 'rotate', angle: expect.closeTo(1, 5) as number });
  });
});

describe('resizing', () => {
  it('stretches along one axis and says the new size', () => {
    const { to } = start('resize', 0, DEFAULT_CAMERA, [0.5, 0, 0.5]);
    const result = to([1, 0, 0.5]);
    expect(result?.command).toEqual({
      name: 'object.resize',
      params: { objects: [7], factor: close([2, 1, 1]), pivot: [0, 0, 0] },
    });
    expect(result?.info).toMatchObject({ size: close([2, 1, 1]) });
  });

  it('grows in all directions from the middle handle', () => {
    const { pull, pointer } = start('resize', null, DEFAULT_CAMERA, [0, 0, 0.5]);
    const larger = pull({ x: pointer.x + 150, y: pointer.y }, free)?.info;
    expect(larger).toMatchObject({ factor: expect.closeTo(Math.E, 5) as number });
    const smaller = pull({ x: pointer.x, y: pointer.y + 150 }, free)?.info;
    expect(smaller).toMatchObject({ factor: expect.closeTo(1 / Math.E, 5) as number });
  });

  it('snaps the size, never to nothing', () => {
    const { to } = start('resize', 0, DEFAULT_CAMERA, [0.5, 0, 0.5]);
    expect(to([0.78, 0, 0.5], snap)?.info).toMatchObject({ size: close([1.6, 1, 1]) });
    expect(to([-3, 0, 0.5], snap)?.info).toMatchObject({ size: close([0.1, 1, 1]) });
    const factor = to([-3, 0, 0.5])?.info;
    expect(factor?.kind === 'resize' && factor.factor).toBeGreaterThan(0);
  });
});

it('snaps to 1, 2 or 5 times a power of ten', () => {
  expect([0.0072, 0.01, 0.011, 0.03, 0.9].map((scale) => snapStep(scale))).toEqual([
    ...[0.1, 0.1, 0.2, 0.5, 10],
  ]);
});

describe('typing a number', () => {
  it('moves by that length in the direction of the drag', () => {
    const { to, type } = start('move', null, DEFAULT_CAMERA, [0, 0, 0]);
    to([-0.3, 0.1, 0]);
    expect(type(2)).toMatchObject({ axis: 0, offset: [-2, 0, 0] });
    expect(type(-2.5)).toMatchObject({ axis: 0, offset: [2.5, 0, 0] });
  });

  it('turns by degrees in the direction of the drag', () => {
    const { to, type } = start('rotate', 2, from('top'), [0.8, 0, 0.5]);
    to([0.7, -0.2, 0.5]);
    expect(type(90)).toMatchObject({ angle: expect.closeTo(-Math.PI / 2, 9) as number });
  });

  it('sets the size, and a zero on the way to "0,5" does nothing', () => {
    const { type } = start('resize', 0, DEFAULT_CAMERA, [0.5, 0, 0.5]);
    expect(type(0)).toBeUndefined();
    expect(type(0.5)).toMatchObject({ size: close([0.5, 1, 1]) });
  });
});

describe('handles', () => {
  const find = (tool: TransformTool, camera: CameraState, x: number, y: number) =>
    handleAt({ x, y }, tool, cubeTarget(), camera, size)?.axis;

  it('are found under the pointer, and only there', () => {
    const camera = from('front');
    const { x, y } = at(camera, [0, 0, 0.5]);
    expect(find('move', camera, x + ARROW_LENGTH - 5, y + 3)).toBe(0);
    expect(find('move', camera, x, y - ARROW_LENGTH + 5)).toBe(2);
    expect(find('move', camera, x + 40, y + 40)).toBeUndefined();
    // Seen from the front the Y arrow is a dot, and the middle belongs to nobody.
    expect(find('move', camera, x, y)).toBeUndefined();
    expect(find('resize', camera, x, y)).toBeNull();
    const diagonal = RING_RADIUS * Math.SQRT1_2;
    expect(find('rotate', camera, x + diagonal, y + diagonal)).toBe(1);
    expect(find('rotate', camera, x + 30, y)).toBe(2);
  });

  it('stand in the middle of everything selected and keep the ground', () => {
    const other = objectInfo(8, {
      ...{ selected: true, boundsMin: [3, -1, 1], boundsMax: [5, 1, 4] },
      transform: { position: [4, 0, 1], rotation: [0, 0, 1, 0], scale: [1, 1, 1] },
    });
    const hidden = objectInfo(9, { selected: true, visible: false, boundsMin: [-99, 0, 0] });
    const target = transformTarget([{ ...cube, selected: true }, other, hidden]);
    expect(target).toEqual({
      ...{ objects: [7, 8], center: [2.25, 0, 2], base: [2.25, 0, 0] },
      ...{ ownAxes: null, size: null, pull: null },
    });
    expect(transformTarget([cube, hidden])).toBeNull();
  });

  it('never squeeze a picture: only the middle one resizes it, also among others', () => {
    const picture = objectInfo(9, {
      selected: true,
      image: {
        image: 1,
        look: { opacity: 1, depth: 'scene', mirrored: false, locked: false },
      },
    });
    for (const chosen of [[picture], [{ ...cube, selected: true }, picture]]) {
      const target = transformTarget(chosen);
      if (!target) throw new Error('nothing selected');
      expect(target.objects).toHaveLength(chosen.length);
      expect(handleAxes('resize', target)).toBeNull();
      // Nor along axes that the user has chosen.
      const framed = { ...target, frame: { axes: WORLD_AXES, params: {} } };
      expect(handleAxes('resize', framed)).toBeNull();
      expect(handleAxes('rotate', framed)).toBe(WORLD_AXES);
    }
  });
});

describe('parts of the object that is being edited', () => {
  /** The top of the cube. */
  const top = (change: Partial<TransformTarget> = {}): TransformTarget => {
    const target = partsTarget(editInfo({ object: 7, middle: [0, 0, 1] }), [cube]);
    if (!target) throw new Error('nothing selected');
    return { ...target, ...change };
  };
  function drag(tool: DragTool, axis: Axis | null, target: TransformTarget, from: Vec3) {
    const camera = DEFAULT_CAMERA;
    const started = startTransformDrag({
      ...{ handle: { tool, axis }, target, camera, size, pointer: at(camera, from), grabbed: from },
    });
    return {
      to: (point: Vec3, keys = free) => started.update({ pointer: at(camera, point), ...keys }),
      type: (typed: number) => started.update({ pointer: at(camera, from), ...free, typed }),
    };
  }

  it('have handles in their middle, unless nothing is selected', () => {
    expect(top()).toMatchObject({ objects: null, center: [0, 0, 1], pull: [0, 0, 1] });
    expect(partsTarget(editInfo({ object: 7, middle: null }), [cube])).toBeNull();
    // The object is gone: an old answer of the core.
    expect(partsTarget(editInfo({ object: 8 }), [cube])).toBeNull();
  });

  it('are changed by commands that name no object', () => {
    expect(drag('move', null, top(), [0, 0, 1]).to([0.5, 0, 1])?.command).toEqual({
      name: 'mesh.move',
      params: { offset: close([0.5, 0, 0]) },
    });
    expect(drag('rotate', 2, top(), [0.4, 0, 1]).type(90)?.command).toEqual({
      name: 'mesh.rotate',
      params: { axis: [0, 0, 1], angle: Math.PI / 2, pivot: [0, 0, 1] },
    });
    expect(drag('resize', null, top(), [0, 0, 1]).type(0.5)?.command).toEqual({
      name: 'mesh.resize',
      params: { factor: [0.5, 0.5, 0.5], pivot: [0, 0, 1] },
    });
  });

  it('are pulled out along their direction, wherever the face was taken', () => {
    const pulled = drag('extrude', null, top(), [0.3, 0.2, 1]);
    expect(pulled.to([0.3, 0.2, 1.4])?.command).toEqual({
      name: 'mesh.extrude',
      params: { distance: expect.closeTo(0.4, 5) as number },
    });
    // A typed number goes on in the direction of the drag.
    expect(pulled.to([0.3, 0.2, 0.8])?.info).toMatchObject({ kind: 'extrude' });
    expect(pulled.type(0.25)?.info).toEqual({ kind: 'extrude', distance: -0.25 });
  });

  it('are pulled by the way on the screen when they have no common direction', () => {
    const pulled = drag('extrude', null, top({ pull: null }), [0, 0, 1]);
    const info = pulled.to([0, 0, 1.3])?.info;
    expect(info?.kind === 'extrude' && info.distance).toBeGreaterThan(0.1);
  });

  it('are torn off like something that is moved', () => {
    const torn = drag('rip', null, top(), [0, 0, 1]);
    const step = torn.to([0.3, 0.2, 1]);
    const offset = close([0.3, 0.2, 0]);
    expect(step?.command).toEqual({ name: 'mesh.rip', params: { offset } });
    expect(step?.info).toEqual({ kind: 'move', axis: null, offset });
    expect(torn.type(0.5)?.command).toEqual({ name: 'mesh.rip', params: { offset: [0.5, 0, 0] } });
  });

  it('get a frame that grows towards their middle and never turns inside out', () => {
    const inset = drag('inset', null, top(), [0.4, 0, 1]);
    const thickness = (point: Vec3) => {
      const info = inset.to(point)?.info;
      return info?.kind === 'inset' ? info.thickness : null;
    };
    const [little, more] = [thickness([0.3, 0, 1]), thickness([0.2, 0, 1])];
    expect(little).toBeGreaterThan(0.05);
    expect(more).toBeGreaterThan(little ?? Infinity);
    expect(thickness([0.6, 0, 1])).toBe(0);
    expect(inset.type(0.1)?.command).toEqual({ name: 'mesh.inset', params: { thickness: 0.1 } });
  });

  it('are rounded as far as the pointer goes in any direction, but only while there is room', () => {
    const pointer = at(DEFAULT_CAMERA, [0.5, 0, 1]);
    const rounded = (room: number | null, typedLength = 1) => {
      const started = startTransformDrag({
        ...{ handle: { tool: 'bevel', axis: null }, target: top(), camera: DEFAULT_CAMERA, size },
        ...{ pointer, grabbed: [0.5, 0, 1], room, typedLength },
      });
      const to = (dx: number, dy: number, keys: Omit<DragInput, 'pointer'> = free) => {
        const place = { x: pointer.x + dx, y: pointer.y + dy };
        const step = started.update({ pointer: place, ...keys });
        return step?.info.kind === 'bevel' ? step.info.width : null;
      };
      const type = (typed: number) => started.update({ pointer, ...free, typed })?.command;
      return { to, type };
    };
    const { to, type } = rounded(0.5);
    const little = to(20, 0) ?? 0;
    expect(little).toBeGreaterThan(0.01);
    expect(to(0, 40)).toBeCloseTo(2 * little, 9);
    expect(to(-40, 0)).toBeCloseTo(2 * little, 9);
    expect(to(0, 0)).toBe(0);
    expect(to(4000, 0)).toBe(0.5);
    expect(rounded(null).to(4000, 0)).toBeGreaterThan(5);
    const step = to(20, 0, snap) ?? 0;
    expect(Number(step.toPrecision(1))).toBeCloseTo(step, 9);

    expect(type(0.1)).toEqual({ name: 'mesh.bevel', params: { width: 0.1, segments: 4 } });
    expect(type(-3)).toMatchObject({ params: { width: 0 } });
    expect(type(3)).toMatchObject({ params: { width: 0.5 } });
    expect(rounded(0.5, 0.001).type(20)).toMatchObject({ params: { width: 0.02 } });
  });

  describe('that run along the edges beside them', () => {
    /** The upper edge of the front, cut in the middle: 1 leads to the right. */
    const rail = {
      from: [0, -0.5, 1] satisfies Vec3,
      forward: [0.5, -0.5, 1] satisfies Vec3,
      back: [-0.5, -0.5, 1] satisfies Vec3,
    };
    const slide = (tool: 'slide' | 'cutLoop', way = rail) => {
      const pointer = at(DEFAULT_CAMERA, way.from);
      const started = startTransformDrag({
        ...{ handle: { tool, axis: null }, target: top(), camera: DEFAULT_CAMERA, size, pointer },
        ...{ rail: way, edge: [4, 5] },
      });
      return {
        to: (x: number, keys = free) =>
          started.update({ pointer: at(DEFAULT_CAMERA, [x, -0.5, 1]), ...keys }),
        type: (typed: number) => started.update({ pointer, ...free, typed }),
      };
    };
    const share = (value: number) => expect.closeTo(value, 1) as number;

    it('go as far as the pointer, but not beyond the next line', () => {
      const { to, type } = slide('slide');
      expect(to(0.25)?.command).toEqual({ name: 'mesh.slide', params: { amount: share(0.5) } });
      expect(to(-0.25)?.info).toEqual({ kind: 'slide', amount: share(-0.5) });
      expect(to(-3)?.info).toEqual({ kind: 'slide', amount: -1 });
      expect(to(-0.21, snap)?.info).toEqual({ kind: 'slide', amount: -0.4 });
      // Percent, in the direction of the drag.
      expect(type(25)?.info).toEqual({ kind: 'slide', amount: -0.25 });
      expect(type(400)?.info).toEqual({ kind: 'slide', amount: -1 });
    });

    it('stay where they are on the side where there is nothing', () => {
      const { to } = slide('slide', { ...rail, back: rail.from });
      expect(to(-0.3)?.info).toEqual({ kind: 'slide', amount: 0 });
      expect(to(0.25)?.info).toEqual({ kind: 'slide', amount: share(0.5) });
    });

    it('leave a single point to the edge that the pointer goes along', () => {
      const corner: Vec3 = [0.5, -0.5, 1];
      const ends: Vec3[] = [
        [-0.5, -0.5, 1],
        [0.5, 0.5, 1],
        [0.5, -0.5, 0],
      ];
      const pointer = at(DEFAULT_CAMERA, corner);
      const drag = startTransformDrag({
        ...{ handle: { tool: 'slide', axis: null }, target: top(), camera: DEFAULT_CAMERA },
        ...{ size, pointer, pointRails: { from: corner, ends } },
      });
      const to = (point: Vec3, keys = free) =>
        drag.update({ pointer: at(DEFAULT_CAMERA, point), ...keys });
      const type = (typed: number) => drag.update({ pointer, ...free, typed });
      // Nobody can tell yet which edge is meant.
      expect(type(50)).toBeNull();
      expect(to([0.2, -0.5, 1])?.command).toEqual({
        name: 'mesh.slidePoints',
        // Exactly below the pointer, although the edge leads away from the viewer.
        params: { direction: [-1, 0, 0], amount: expect.closeTo(0.3, 4) as number },
      });
      expect(to([0.5, -0.5, 0.52], snap)?.command).toEqual({
        name: 'mesh.slidePoints',
        params: { direction: [0, 0, -1], amount: 0.5 },
      });
      expect(to([0.5, -0.5, -2])?.info).toEqual({ kind: 'slide', amount: 1 });
      expect(type(25)?.info).toEqual({ kind: 'slide', amount: 0.25 });
      expect(type(-25)?.info).toEqual({ kind: 'slide', amount: 0 });
    });

    it('are new ones when cutting: a number says how many', () => {
      const { to, type } = slide('cutLoop');
      const params = { edge: [4, 5], cuts: 1, slide: 0 };
      expect(to(0)?.command).toEqual({ name: 'mesh.cutLoop', params });
      expect(to(0.25)?.info).toEqual({ kind: 'cutLoop', cuts: 1, slide: share(0.5) });
      expect(to(0.5)?.info).toEqual({ kind: 'cutLoop', cuts: 1, slide: 0.95 });
      to(0);
      expect(type(3)?.info).toEqual({ kind: 'cutLoop', cuts: 3, slide: 0 });
      expect(type(0)?.info).toMatchObject({ cuts: 1 });
      expect(type(5000)?.info).toMatchObject({ cuts: 100 });
      to(0.1);
      // All of them move as far as the pointer: a tenth of the edge is much of the room.
      expect(type(3)?.info).toEqual({ kind: 'cutLoop', cuts: 3, slide: share(0.4) });
    });

    it('have a handle only if they are there already', () => {
      const middle = at(DEFAULT_CAMERA, [0, 0, 1]);
      const handleOf = (tool: DragTool) => handleAt(middle, tool, top(), DEFAULT_CAMERA, size);
      expect(handleOf('slide')).toEqual({ tool: 'slide', axis: null });
      expect(handleOf('cutLoop')).toBeNull();
    });
  });

  it('offer one arrow for pulling out, and a middle handle where it would be only a dot', () => {
    const camera = from('front');
    const middle = at(camera, [0, 0, 1]);
    const above = { x: middle.x, y: middle.y - ARROW_LENGTH / 2 };
    const handle = { tool: 'extrude', axis: null };
    expect(handleAt(above, 'extrude', top(), camera, size)).toEqual(handle);
    expect(handleAt({ x: middle.x + 40, y: middle.y }, 'extrude', top(), camera, size)).toBeNull();

    const towardsViewer = top({ pull: [0, -1, 0] });
    expect(handleAt(middle, 'extrude', towardsViewer, camera, size)).toEqual(handle);
    expect(handleAt(above, 'extrude', towardsViewer, camera, size)).toBeNull();
    expect(handleAt(middle, 'inset', top(), camera, size)).toEqual({ tool: 'inset', axis: null });
  });
});
