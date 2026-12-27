import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type Command, type CoreError } from '../session';
import { DEFAULT_CAMERA, project, viewFrom } from './camera';
import { bringPaint } from './painter';
import type { Vec3 } from './vectors';

beforeAll(() => {
  const file = new URL('../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);
  initSync({ module: readFileSync(file) });
});

const size = { width: 800, height: 600 };
const camera = viewFrom(DEFAULT_CAMERA, 'top');
const none = { shiftKey: false, ctrlKey: false };
const at = (point: Vec3) => {
  const place = project(camera, size, point);
  if (!place) throw new Error('not visible');
  return { x: place.x, y: place.y };
};
const RED = { change: { color: '#ff0000' } };

/** Two cubes, seen from above. */
async function setUp() {
  const session = await createSession();
  const run = (command: Command) => session.execute(command);
  run({ name: 'object.delete', params: { objects: session.objects().map(({ id }) => id) } });
  for (const x of [-1, 1]) {
    run({ name: 'object.add', params: { shape: { kind: 'cube', size: 1 }, position: [x, 0, 0] } });
  }
  const [first = 0] = session.objects().map(({ id }) => id);
  const onProblem = vi.fn<(error: CoreError) => void>();
  const bring = () =>
    bringPaint({ session, size, onProblem, camera: () => camera, isThrough: () => false }, RED);
  const painted = () => session.objects().map(({ materials }) => materials.length);
  return { session, run, first, bring, painted, onProblem };
}

describe('bringPaint', () => {
  it('shows the paint on what is under the pointer, and keeps it at the end', async () => {
    const { session, bring, painted } = await setUp();
    const drag = bring();
    drag.move(at([-1, 0, 1]), none);
    expect(painted()).toEqual([1, 0]);
    // Only one at a time.
    drag.move(at([1, 0, 1]), none);
    expect(painted()).toEqual([0, 1]);
    expect(drag.stands()).toBe(true);
    drag.finish(none);
    expect(painted()).toEqual([0, 1]);
    session.undo();
    expect(painted()).toEqual([0, 0]);
  });

  it('leaves no trace beside the model, outside of the view or after Esc', async () => {
    const { session, bring, painted } = await setUp();
    const { revision } = session;
    const onCube = at([-1, 0, 1]);
    const drag = bring();
    drag.move(onCube, none);
    drag.move({ x: 1, y: 1 }, none);
    expect(painted()).toEqual([0, 0]);
    expect(drag.stands()).toBe(false);
    drag.move(onCube, none);
    drag.leave();
    expect(painted()).toEqual([0, 0]);
    drag.finish(none);
    const second = bring();
    second.move(onCube, none);
    second.cancel();
    expect(painted()).toEqual([0, 0]);
    expect(session.revision).toBeGreaterThanOrEqual(revision);
    // Nothing is left open: the next command is not refused.
    session.execute({ name: 'selection.set', params: { objects: [] } });
  });

  it('means one face in the middle of editing, or all selected ones', async () => {
    const { session, run, first, bring, onProblem } = await setUp();
    run({ name: 'edit.start', params: { object: first, kind: 'faces' } });
    const { face = 0 } = session.rayQuery({ origin: [-1, 0, 5], direction: [0, 0, -1] }) ?? {};
    const others = [0, 1, 2, 3, 4, 5].filter((it) => it !== face).slice(0, 2);
    run({ name: 'edit.select', params: { elements: { faces: others } } });
    const top = at([-1, 0, 1]);
    const drop = () => {
      const drag = bring();
      drag.move(top, none);
      drag.finish(none);
    };
    const count = () => {
      const { materials } = session.editInfo()!;
      return materials.length;
    };
    drop();
    expect(count()).toBe(1); // The selected ones are still plain.
    expect(session.materials()).toHaveLength(1);
    // Once more there is nothing to do, and nobody is told off for it.
    drop();
    expect(onProblem).not.toHaveBeenCalled();
    session.undo();
    run({ name: 'edit.select', params: { elements: { faces: [face, ...others] } } });
    drop();
    expect(session.editInfo()?.materials).toEqual([session.materials()[0]?.id]);
    // Another object is not meant now.
    const drag = bring();
    drag.move(at([1, 0, 1]), none);
    expect(drag.stands()).toBe(false);
    drag.cancel();
  });
});
