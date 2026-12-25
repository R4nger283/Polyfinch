import { describe, expect, it, vi } from 'vitest';
import { CoreError, type Command } from '../session';
import { DEFAULT_CAMERA, project, rayThrough, viewFrom } from './camera';
import { createSlicer, planeThrough } from './slicer';
import { editInfo, objectInfo } from './testing';
import type { DragInfo } from './types';
import { dot, moved, subtract, type Vec3 } from './vectors';

const size = { width: 800, height: 600 };
const free = { shiftKey: false, ctrlKey: false };
const stepped = { shiftKey: false, ctrlKey: true };
const close = (values: readonly number[]) =>
  values.map((value) => expect.closeTo(value, 6) as unknown);
const flatFront = { ...viewFrom(DEFAULT_CAMERA, 'front'), flat: true };

describe('planeThrough', () => {
  const [from, to] = [
    { x: 180, y: 420 },
    { x: 700, y: 130 },
  ];

  it.each([DEFAULT_CAMERA, { ...DEFAULT_CAMERA, flat: true }])(
    'is seen as the line itself, however far away (flat: $flat)',
    (camera) => {
      const { place, direction } = planeThrough(camera, size, from, to, [0.2, 0.1, 0.5]);
      expect(Math.hypot(...direction)).toBeCloseTo(1, 9);
      for (const point of [from, to, { x: 440, y: 275 }]) {
        const { origin, direction: sight } = rayThrough(camera, point, size);
        for (const distance of [0, 3, 50]) {
          const there = moved(origin, sight, distance);
          expect(dot(subtract(there, place), direction)).toBeCloseTo(0, 6);
        }
      }
      // Near the model, where the numbers of the core have enough digits.
      expect(Math.hypot(...place)).toBeLessThan(5);
    },
  );

  it('faces the middle of the object, whichever way the line was drawn', () => {
    const middle: Vec3 = [0, 0, 0.5];
    const there = planeThrough(flatFront, size, { x: 100, y: 200 }, { x: 700, y: 200 }, middle);
    const back = planeThrough(flatFront, size, { x: 700, y: 200 }, { x: 100, y: 200 }, middle);
    expect(there.direction).toEqual(close([0, 0, -1]));
    expect(back.direction).toEqual(close([0, 0, -1]));
    expect(project(flatFront, size, there.place)?.y).toBeCloseTo(200, 6);
  });
});

/** A cube of one metre on the ground. The core cuts it unless `refusal` says otherwise. */
function setUp({ camera = flatFront, selected = 0 } = {}) {
  const state = { refusal: null as string | null };
  const session = {
    editInfo: () => editInfo({ selected }),
    objects: () => [objectInfo(1, { boundsMin: [-0.5, -0.5, 0], boundsMax: [0.5, 0.5, 1] })],
    preview: vi.fn((command: Command) => {
      if (state.refusal) throw new CoreError(state.refusal, `error.${state.refusal}`);
      return { command } as never;
    }),
    commit: vi.fn(() => ({}) as never),
    cancel: vi.fn(() => ({}) as never),
  };
  const onDrag = vi.fn<(info: DragInfo | null) => void>();
  const onProblem = vi.fn<(error: CoreError) => void>();
  const slicer = createSlicer({ session, camera: () => camera, size, onDrag, onProblem });
  return { state, session, slicer, onDrag, onProblem };
}
const start = { x: 100, y: 250 };

describe('createSlicer', () => {
  it('shows the cut while the line is drawn and makes one step of it', () => {
    const { session, slicer, onDrag } = setUp();
    const drag = slicer.start(start);
    drag?.move({ x: 400, y: 252 }, free);
    drag?.move({ x: 700, y: 250 }, free);
    expect(session.preview).toHaveBeenCalledTimes(2);
    expect(session.preview.mock.lastCall?.[0]).toMatchObject({
      name: 'mesh.bisect',
      // Below the middle of the cube, so the upper part stays.
      params: { direction: close([0, 0, 1]), keep: 'front', close: true },
    });
    expect(onDrag.mock.lastCall?.[0]).toMatchObject({ kind: 'bisect', from: start, x: 700 });
    drag?.finish(free);
    expect(onDrag).toHaveBeenLastCalledWith(null);
    expect([session.commit, session.cancel].map((it) => it.mock.calls.length)).toEqual([1, 0]);
  });

  it('only draws a line on faces that are selected', () => {
    const { session, slicer, onDrag } = setUp({ selected: 2 });
    slicer.start(start)?.move({ x: 700, y: 250 }, free);
    const command = session.preview.mock.lastCall?.[0];
    expect(Object.keys(command?.params ?? {}).sort()).toEqual(['direction', 'place']);
    expect(onDrag.mock.lastCall?.[0]).toMatchObject({ onlyFaces: true });
    // All six of them are the whole cube.
    const all = setUp({ selected: 6 });
    all.slicer.start(start)?.move({ x: 700, y: 250 }, free);
    expect(all.onDrag.mock.lastCall?.[0]).toMatchObject({ onlyFaces: false });
  });

  it('goes in steps of 15 degrees with Ctrl, or without it while snapping is on', () => {
    const { slicer, onDrag } = setUp();
    const steepness = () => {
      const info = onDrag.mock.lastCall?.[0];
      return info?.kind === 'bisect' ? (info.steepness * 180) / Math.PI : NaN;
    };
    const drag = slicer.start(start);
    drag?.move({ x: 500, y: 270 }, stepped);
    expect(steepness()).toBeCloseTo(0, 9);
    drag?.move({ x: 110, y: 20 }, stepped);
    expect(steepness()).toBeCloseTo(90, 9);
    drag?.move({ x: 300, y: 60 }, stepped);
    expect(steepness()).toBeCloseTo(45, 9);
    drag?.move({ x: 500, y: 270 }, free);
    expect(steepness()).toBeCloseTo(2.862, 3);
    slicer.setSnapping(true);
    drag?.move({ x: 500, y: 270 }, free);
    expect(steepness()).toBeCloseTo(0, 9);
  });

  it('says that the line missed only when it is left like that', () => {
    const { state, session, slicer, onProblem } = setUp();
    const drag = slicer.start(start);
    drag?.move({ x: 700, y: 250 }, free);
    state.refusal = 'edit.nothingChanges';
    drag?.move({ x: 700, y: 20 }, free);
    // The cut of before must not stay on the screen.
    expect(session.cancel).toHaveBeenCalledTimes(1);
    expect(onProblem).not.toHaveBeenCalled();
    drag?.finish(free);
    expect(onProblem.mock.lastCall?.[0].code).toBe('edit.cutMissed');
    expect(session.commit).not.toHaveBeenCalled();
  });

  it('leaves nothing behind when it is cancelled or comes back to its start', () => {
    const { session, slicer, onDrag, onProblem } = setUp();
    const drag = slicer.start(start);
    drag?.move({ x: 700, y: 250 }, free);
    drag?.move({ x: 102, y: 251 }, free);
    expect(session.cancel).toHaveBeenCalledTimes(1);
    drag?.finish(free);
    expect(session.commit).not.toHaveBeenCalled();
    expect(onProblem).not.toHaveBeenCalled();

    const other = slicer.start(start);
    other?.move({ x: 700, y: 250 }, free);
    other?.cancel();
    expect(session.cancel).toHaveBeenCalledTimes(2);
    expect(onDrag).toHaveBeenLastCalledWith(null);
  });
});
