import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import {
  createSession,
  JobCancelled,
  type Command,
  type CoreError,
  type CoreSession,
  type JobControl,
} from '../session';
import { DEFAULT_CAMERA, project, viewFrom } from './camera';
import { bringPaint } from './painter';
import type { CarryOut, Coat } from './types';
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
  const carryOut = vi.fn<CarryOut>();
  const bring = (painting: CoreSession = session, coat: Coat = RED) =>
    bringPaint(
      { size, onProblem, camera: () => camera, isThrough: () => false, session: painting },
      coat,
      carryOut,
    );
  const painted = () => session.objects().map(({ materials }) => materials.length);
  return { session, run, first, bring, painted, onProblem, carryOut };
}

/** A session where every surface takes until `done` to be laid out flat. */
function slowly(session: CoreSession) {
  let done: () => void = () => undefined;
  let asked: JobControl = {};
  const slow: CoreSession = {
    ...session,
    prepare: (_, control = {}) =>
      new Promise((resolve, reject) => {
        done = resolve;
        asked = control;
        control.signal?.addEventListener('abort', () => {
          reject(new JobCancelled());
        });
      }),
  };
  return {
    slow,
    done: () => {
      done();
    },
    asked: () => asked,
    settle: () => new Promise((resolve) => setTimeout(resolve)),
  };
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

  it('waits for a surface that has to be laid out flat first', async () => {
    const { session, bring, painted, onProblem, carryOut } = await setUp();
    const onCube = at([-1, 0, 1]);
    const { slow, done, asked, settle } = slowly(session);
    const drag = bring(slow);
    drag.move(onCube, none);
    expect(painted()).toEqual([0, 0]);
    expect(drag.stands()).toBe(true);
    done();
    await settle();
    expect(painted()).toEqual([1, 0]);
    // The other one is not ready when the hand leaves it.
    drag.move(at([1, 0, 1]), none);
    expect(painted()).toEqual([0, 0]);
    drag.move({ x: 1, y: 1 }, none);
    expect(asked().signal?.aborted).toBe(true);
    await settle();
    expect(painted()).toEqual([0, 0]);
    expect(drag.stands()).toBe(false);
    expect(onProblem).not.toHaveBeenCalled();
    expect(carryOut).not.toHaveBeenCalled();
  });

  it('hands over what is not ready when the button is let go', async () => {
    const { session, bring, painted, onProblem, carryOut } = await setUp();
    const { slow, done, asked, settle } = slowly(session);
    const letGo = () => {
      const drag = bring(slow);
      drag.move(at([-1, 0, 1]), none);
      asked().onProgress?.(0.5);
      drag.finish(none);
      const [command, rest] = carryOut.mock.lastCall!;
      const control = { signal: new AbortController(), onProgress: vi.fn() };
      const ready = rest({ signal: control.signal.signal, onProgress: control.onProgress });
      return { command, ready, ...control };
    };
    const first = letGo();
    // It goes on where it was, and is not begun anew.
    expect(first.onProgress).toHaveBeenLastCalledWith(0.5);
    asked().onProgress?.(0.75);
    expect(first.onProgress).toHaveBeenLastCalledWith(0.75);
    done();
    await first.ready;
    await settle();
    // Whoever has it now does it, as one step.
    expect(painted()).toEqual([0, 0]);
    session.execute(first.command);
    expect(painted()).toEqual([1, 0]);
    session.undo();
    expect(painted()).toEqual([0, 0]);

    const second = letGo();
    second.signal.abort();
    await expect(second.ready).rejects.toThrow(JobCancelled);
    await settle();
    expect(painted()).toEqual([0, 0]);
    expect(onProblem).not.toHaveBeenCalled();
  });

  it('paints with a material that was kept, under the name that it has now', async () => {
    const { session, run, first, bring, painted } = await setUp();
    run({ name: 'object.setMaterial', params: { objects: [first], paint: RED } });
    const file = session.savedMaterial(session.materials()[0]!.id);
    session.undo();
    expect(session.materials()).toEqual([]);

    const saved = session.materialIn(file);
    const drag = bring(session, { saved, name: 'Rust' });
    drag.move(at([1, 0, 1]), none);
    expect(painted()).toEqual([0, 1]);
    drag.move(at([-1, 0, 1]), none);
    expect(painted()).toEqual([1, 0]);
    drag.finish(none);
    saved.free();
    // The command has everything that it needs: the file and its handle are gone by now.
    session.undo();
    expect(session.materials()).toEqual([]);
    session.redo();
    expect(session.materials()).toMatchObject([
      { name: { custom: 'Rust' }, look: { color: '#ff0000' } },
    ]);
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
