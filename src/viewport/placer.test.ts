import { describe, expect, it, vi } from 'vitest';
import { CoreError, type Command, type Ray, type Rest, type Surface } from '../session';
import { DEFAULT_CAMERA, project, viewFrom } from './camera';
import { createPlacer } from './placer';
import { objectInfo } from './testing';
import type { DragInfo, ScreenPoint } from './types';
import type { Vec3 } from './vectors';

const size = { width: 800, height: 600 };
const free = { shiftKey: false, ctrlKey: false };
const ctrl = { shiftKey: false, ctrlKey: true };
const camera = { ...viewFrom(DEFAULT_CAMERA, 'top'), flat: true };
const at = (point: Vec3): ScreenPoint => {
  const place = project(camera, size, point);
  if (!place) throw new Error('not visible');
  return { x: place.x, y: place.y };
};
const beside = ({ x, y }: ScreenPoint, dx: number, dy = 0) => ({ x: x + dx, y: y + dy });
const key = (code: string, name = code) => ({ code, key: name, ctrlKey: false }) as KeyboardEvent;
const close = (values: readonly number[]) =>
  values.map((value) => expect.closeTo(value, 5) as unknown);
const cube = { kind: 'cube', size: 1 } as const;

/** The upper side of a table, two metres wide and one metre high; around it the ground, then sky. */
function setUp({ foot = [2, 0, 0] as Vec3, room = 1 } = {}) {
  const state = { refusal: null as string | null };
  const session = {
    objects: () => [objectInfo(1, { selected: true }), objectInfo(2), objectInfo(3)],
    restOf: vi.fn((): Rest => ({ side: 'back', at: foot })),
    surfaceQuery: vi.fn(({ origin: [x, y] }: Ray): Surface | null => {
      if (Math.abs(x) > 2.5) return null;
      const isTable = Math.abs(x) <= 1 && Math.abs(y) <= 1;
      const facing: Vec3 = [0, 0, 1];
      if (!isTable) {
        return { object: null, at: [x, y, 0], facing, middle: null, room: 0, along: null };
      }
      const middle: Vec3 = [0, 0, 1];
      return { object: 2, at: [x, y, 1], facing, middle, room, along: [1, 0, 0] };
    }),
    preview: vi.fn((command: Command) => {
      if (state.refusal) throw new CoreError(state.refusal, `error.${state.refusal}`);
      return { command } as never;
    }),
    commit: vi.fn(() => ({}) as never),
    cancel: vi.fn(() => ({}) as never),
  };
  const onDrag = vi.fn<(info: DragInfo | null) => void>();
  const onProblem = vi.fn<(error: CoreError) => void>();
  const placer = createPlacer({ session, camera: () => camera, size, onDrag, onProblem });
  const command = () => session.preview.mock.lastCall?.[0];
  const place = () => {
    const last = command();
    if (last?.name === 'object.placeOn') return last.params.at;
    return last?.name === 'object.add' ? last.params.position : undefined;
  };
  const ends = () => [session.commit, session.cancel].map((it) => it.mock.calls.length);
  return { state, session, placer, onDrag, onProblem, command, place, ends };
}

describe('putting an object on a face', () => {
  it('takes what is selected along, and stands it on the face under the pointer', () => {
    const { session, placer, command, onDrag, ends } = setUp();
    const start = at([2, 0, 0]);
    const drag = placer.start(start);
    expect(session.restOf).toHaveBeenCalledWith([1]);
    drag?.move(at([0.6, 0.5, 1]), free);
    // Itself is not in the way.
    expect(session.surfaceQuery.mock.lastCall?.at(1)).toEqual([1]);
    expect(command()).toEqual({
      name: 'object.placeOn',
      params: {
        ...{ objects: [1], side: 'back', at: close([0.6, 0.5, 1]) },
        on: { facing: [0, 0, 1], along: [1, 0, 0] },
      },
    });
    expect(onDrag.mock.lastCall?.[0]).toMatchObject({ kind: 'place', on: 'face', degrees: 0 });
    drag?.finish(free);
    expect(onDrag).toHaveBeenLastCalledWith(null);
    expect(ends()).toEqual([1, 0]);
    expect(placer.isDragging()).toBe(false);
  });

  it('does not jump when it is held away from its base, which comes to the pointer later', () => {
    const { placer, place } = setUp();
    const start = beside(at([2, 0, 0]), 0, -50);
    const drag = placer.start(start);
    drag?.move(beside(start, 0, 1), free);
    expect(place()?.[0]).toBeCloseTo(2, 2);
    expect(Math.abs(place()?.[1] ?? NaN)).toBeLessThan(0.05);
    const there = at([0.5, 0.5, 1]);
    drag?.move(there, free);
    expect(place()).toEqual(close([0.5, 0.5, 1]));
  });

  it('finds the middle of a face, unless the face is so small that nothing else would be left', () => {
    const { placer, place, onDrag } = setUp();
    const middle = at([0, 0, 1]);
    const drag = placer.start(at([2, 0, 0]));
    drag?.move(beside(middle, 9), free);
    expect(place()).toEqual([0, 0, 1]);
    expect(onDrag.mock.lastCall?.[0]).toMatchObject({ isCentered: true, dock: middle });
    drag?.move(beside(middle, 20), free);
    expect(place()?.[0]).toBeGreaterThan(0);
    expect(onDrag.mock.lastCall?.[0]).toMatchObject({ isCentered: false, dock: null });

    const small = setUp({ room: 0.1 });
    small.placer.start(at([2, 0, 0]))?.move(beside(middle, 9), free);
    expect(small.place()?.[0]).toBeGreaterThan(0);
  });

  it('stands at round places with Ctrl, or without it while snapping is on', () => {
    const { placer, place, onDrag } = setUp();
    const drag = placer.start(at([2, 0, 0]));
    const crooked = at([0.52, -0.31, 1]);
    drag?.move(crooked, ctrl);
    expect(place()).toEqual(close([0.5, -0.3, 1]));
    drag?.move(at([1.52, 0.31, 0]), ctrl);
    expect(place()).toEqual(close([1.5, 0.3, 0]));
    // Whatever else things would snap to.
    placer.setSnapping(false, 'corner');
    drag?.move(crooked, ctrl);
    expect(place()).toEqual(close([0.5, -0.3, 1]));
    placer.setSnapping(true, 'grid');
    drag?.move(crooked, free);
    expect(place()).toEqual(close([0.5, -0.3, 1]));
    drag?.move(crooked, ctrl);
    expect(place()).toEqual(close([0.52, -0.31, 1]));
    drag?.move(beside(at([0, 0, 1]), 3), ctrl);
    expect(onDrag.mock.lastCall?.[0]).toMatchObject({ isCentered: false });
  });

  it('turns with the wheel, the arrow keys and a typed number', () => {
    const { placer, onDrag, command } = setUp();
    const drag = placer.start(at([2, 0, 0]));
    drag?.move(at([0.5, 0.5, 1]), free);
    const degrees = () => {
      const info = onDrag.mock.lastCall?.[0];
      return info?.kind === 'place' ? info.degrees : NaN;
    };
    placer.turnWheel(30);
    expect(degrees()).toBe(15);
    placer.turnWheel(9); // What was left of the last notch counts.
    expect(degrees()).toBe(15);
    placer.turnWheel(9);
    expect(degrees()).toBe(30);
    drag?.press?.(key('ArrowRight'));
    drag?.press?.(key('ArrowRight'));
    drag?.press?.(key('ArrowRight'));
    expect(degrees()).toBe(-15);
    drag?.press?.(key('Digit9', '9'));
    drag?.press?.(key('Digit0', '0'));
    expect(degrees()).toBe(90);
    expect(onDrag.mock.lastCall?.[0]).toMatchObject({ typed: '90' });
    expect(command()).toMatchObject({ params: { on: { turn: Math.PI / 2 } } });
    drag?.press?.(key('ArrowLeft'));
    expect(degrees()).toBe(0);
  });

  it('stays where it was over the sky and too far away, and tells other problems once', () => {
    const { state, session, placer, onProblem, ends } = setUp();
    const drag = placer.start(at([2, 0, 0]));
    drag?.move(at([0.5, 0.5, 1]), free);
    drag?.move({ x: 5, y: 300 }, free);
    expect(session.preview).toHaveBeenCalledTimes(1);
    state.refusal = 'object.outOfRange';
    drag?.move(at([0.6, 0.5, 1]), free);
    expect(onProblem).not.toHaveBeenCalled();
    state.refusal = 'image.noGeometry';
    drag?.move(at([0.7, 0.5, 1]), free);
    drag?.move(at([0.8, 0.5, 1]), free);
    expect(onProblem).toHaveBeenCalledTimes(1);
    drag?.cancel();
    expect(ends()).toEqual([0, 1]);
  });

  it('takes nothing without a selection, and leaves no step without a movement', () => {
    const { session, placer, ends } = setUp();
    placer.start(at([2, 0, 0]))?.finish(free);
    expect(ends()).toEqual([0, 0]);
    session.objects = () => [objectInfo(1)];
    expect(placer.start(at([2, 0, 0]))).toBeNull();
  });
});

describe('bringing a new shape', () => {
  it('is an ordinary one on the ground, and stands on the face of something else', () => {
    const { placer, command } = setUp();
    const drag = placer.bring(cube);
    drag.move(at([1.8, 0.2, 0]), free);
    const add = { name: 'object.add', params: { shape: cube, position: close([1.8, 0.2, 0]) } };
    expect(command()).toEqual(add);
    drag.move(at([0.5, 0.5, 1]), free);
    expect(command()).toMatchObject({
      params: { position: close([0.5, 0.5, 1]), on: { facing: [0, 0, 1], along: [1, 0, 0] } },
    });
    drag.move(at([1.8, 0.2, 0]), free);
    drag.press?.(key('ArrowLeft'));
    expect(command()).toMatchObject({ params: { on: { turn: Math.PI / 12 } } });
  });

  it('is gone again beside the 3D view, and leaves nothing behind there', () => {
    const { placer, ends, onDrag } = setUp();
    const drag = placer.bring(cube);
    drag.leave();
    expect(ends()).toEqual([0, 0]);
    drag.move(at([0.5, 0.5, 1]), free);
    drag.leave();
    expect(ends()).toEqual([0, 1]);
    expect(onDrag).toHaveBeenLastCalledWith(null);
    drag.finish(free);
    expect(ends()).toEqual([0, 1]);
  });

  it('does not come back beside the 3D view, whatever is typed there', () => {
    const { session, placer, ends } = setUp();
    const drag = placer.bring(cube);
    drag.move(at([0.5, 0.5, 1]), free);
    expect(drag.stands()).toBe(true);
    drag.leave();
    drag.press?.(key('ArrowLeft'));
    drag.press?.(key('Digit4', '4'));
    placer.turnWheel(120);
    expect(session.preview).toHaveBeenCalledTimes(1);
    expect(drag.stands()).toBe(false);
    drag.finish(free);
    expect(ends()).toEqual([0, 1]);
  });

  it('never leaves the core waiting, also when a preview went wrong', () => {
    const { state, placer, ends } = setUp();
    state.refusal = 'object.notFound';
    const drag = placer.bring(cube);
    drag.move(at([0.5, 0.5, 1]), free);
    expect(drag.stands()).toBe(false);
    drag.cancel();
    expect(ends()).toEqual([0, 1]);
  });
});
