import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it } from 'vitest';
import { initSync, Session } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import {
  CoreError,
  createSession,
  type Command,
  type CoreSession,
  type SessionEvent,
} from './index';

// These tests run the real WASM: build it first (`npm run wasm:dev`), or they test an old core.
const wasmFile = new URL('../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);
const hasDevtools = 'loadTestGrid' in Session.prototype;

let memory: WebAssembly.Memory;

beforeAll(() => {
  // Node cannot fetch file URLs. Once this has run, the `init()` in `createSession` is a no-op.
  ({ memory } = initSync({ module: readFileSync(wasmFile) }));
});

function onlyObject(session: CoreSession) {
  const [object, ...others] = session.objects();
  if (!object || others.length > 0) throw new Error('expected exactly one object');
  return object;
}

function thrownBy(call: () => unknown): unknown {
  try {
    call();
  } catch (error) {
    return error;
  }
  throw new Error('expected an error');
}

describe('the list of objects', () => {
  it('is made once for every change, because every panel asks for it while dragging', async () => {
    const session = await createSession();
    const before = session.objects();
    expect(session.objects()).toBe(before);
    const params = {
      objects: [onlyObject(session).id],
      offset: [1, 0, 0] as [number, number, number],
    };
    for (const x of [1, 2]) {
      session.preview({ name: 'object.move', params: { ...params, offset: [x, 0, 0] } });
      expect(onlyObject(session).transform.position).toEqual([x, 0, 0]);
      expect(session.objects()).toBe(session.objects());
    }
    session.cancel();
    expect(session.objects()).toEqual(before);
    session.execute({ name: 'object.move', params });
    session.undo();
    expect(session.objects()).toEqual(before);
    session.redo();
    expect(onlyObject(session).transform.position).toEqual([1, 0, 0]);
  });
});

describe('the starting document', () => {
  it('holds one cube of 1 m on the ground', async () => {
    const session = await createSession();
    expect(session.revision).toBe(0);
    expect(onlyObject(session)).toEqual({
      id: expect.any(Number) as number,
      name: { key: 'shape.cube', custom: null, number: 1 },
      ...{ meshId: expect.any(Number) as number, shapeId: expect.any(Number) as number },
      ...{ sourceId: expect.any(Number) as number, materials: [] },
      sourceMin: [-0.5, -0.5, 0],
      sourceMax: [0.5, 0.5, 1],
      modifiers: [],
      ...{ hole: false, role: 'solid', uncut: null },
      transform: { position: [0, 0, 0], rotation: [0, 0, 0, 1], scale: [1, 1, 1] },
      degrees: [0, 0, 0],
      visible: true,
      seen: true,
      selected: false,
      group: null,
      follows: null,
      pointCount: 8,
      faceCount: 6,
      triangleCount: 12,
      size: [1, 1, 1],
      localMin: [-0.5, -0.5, 0],
      localMax: [0.5, 0.5, 1],
      boundsMin: [-0.5, -0.5, 0],
      boundsMax: [0.5, 0.5, 1],
    });
  });

  it('gives buffers whose triangles face outwards', async () => {
    const session = await createSession();
    const buffers = session.withRenderBuffers(onlyObject(session).meshId, (views) => ({
      positions: [...views.positions],
      normals: [...views.normals],
      indices: [...views.indices],
      triangleFaces: [...views.triangleFaces],
    }));
    expect(buffers.positions).toHaveLength(24 * 3);
    expect(buffers.normals).toHaveLength(24 * 3);
    expect(buffers.indices).toHaveLength(12 * 3);
    expect(buffers.triangleFaces).toEqual([0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5]);

    const at = (values: number[], vertex: number) => values.slice(vertex * 3, vertex * 3 + 3);
    const dot = (a: number[], b: number[]) => a.reduce((sum, x, i) => sum + x * (b[i] ?? NaN), 0);
    for (const vertex of buffers.indices) {
      const [x = NaN, y = NaN, z = NaN] = at(buffers.positions, vertex);
      const normal = at(buffers.normals, vertex);
      expect(dot(normal, normal)).toBe(1);
      // Every side of the cube is half a metre away from its centre.
      expect(dot(normal, [x, y, z - 0.5])).toBe(0.5);
    }
  });
});

const shift = (id: number, x: number): Command => ({
  name: 'object.move',
  params: { objects: [id], offset: [x, 0, 0] },
});

function record(session: CoreSession) {
  const events: SessionEvent[] = [];
  session.subscribe((event) => events.push(event));
  return events;
}

describe('commands', () => {
  it('are one step each, can be undone and tell the listeners', async () => {
    const session = await createSession();
    const events = record(session);
    const { id } = onlyObject(session);
    const x = () => onlyObject(session).transform.position[0];

    session.execute(shift(id, 1.5));
    expect(x()).toBe(1.5);
    expect(session.history()).toEqual({
      undo: shift(id, 1.5),
      redo: null,
      adjustable: shift(id, 1.5),
    });
    expect([session.undo(), x(), session.undo()]).toEqual([true, 0, false]);
    expect([session.redo(), x(), session.redo()]).toEqual([true, 1.5, false]);

    const common = { command: shift(id, 1.5), changedObjects: [id], changedMeshes: [] };
    // Undo and redo without a step say nothing.
    expect(events).toEqual([
      { ...common, revision: 1, kind: 'execute' },
      { ...common, revision: 2, kind: 'undo' },
      { ...common, revision: 3, kind: 'redo' },
    ]);
  });

  it('that are dragged become one step, or none after `cancel`', async () => {
    const session = await createSession();
    const events = record(session);
    const { id } = onlyObject(session);
    const x = () => onlyObject(session).transform.position[0];

    for (const distance of [1, 2, 3]) session.preview(shift(id, distance));
    expect(x()).toBe(3);
    expect(thrownBy(() => session.undo())).toMatchObject({ code: 'session.busy' });
    session.commit();
    session.preview(shift(id, 1));
    expect(x()).toBe(4);
    session.cancel();
    expect(x()).toBe(3);
    session.undo();
    expect([x(), session.history().undo]).toEqual([0, null]);
    expect(events.map(({ kind }) => kind)).toEqual([
      ...['preview', 'preview', 'preview', 'commit'],
      ...['preview', 'cancel', 'undo'],
    ]);
  });

  it('are counted when a drag has ended, not on every step of it', async () => {
    const session = await createSession();
    const { id } = onlyObject(session);
    session.execute({ name: 'edit.start', params: { object: id, kind: 'faces' } });
    session.execute({ name: 'edit.select', params: { elements: { faces: [1] } } });
    const before = session.counts();
    expect(before.scene).toMatchObject({ points: 8, faces: 6 });
    const pull = (distance: number) =>
      session.preview({ name: 'mesh.extrude', params: { distance } });
    pull(0.1);
    expect(session.counts()).toBe(before);
    pull(0.2);
    expect(session.counts()).toBe(before);
    session.cancel();
    expect(session.counts()).toEqual(before);
    pull(0.3);
    session.commit();
    expect(session.counts().scene).toMatchObject({ points: 12, faces: 10 });
  });

  it('can be adjusted afterwards: a new shape keeps its place in the list', async () => {
    const session = await createSession();
    const add = (radius: number): Command => ({
      name: 'object.add',
      params: { shape: { kind: 'sphere', radius, segments: 32, rings: 16 }, position: [2, 0, 0] },
    });
    session.execute(add(0.5));
    const before = session.objects();
    const change = session.adjustLast(add(1));
    const [cube, sphere, ...others] = session.objects();
    expect(others).toEqual([]);
    expect(cube).toEqual(before[0]);
    expect(sphere).toMatchObject({ id: before[1]?.id, selected: true, localMax: [1, 1, 2] });
    expect(change).toMatchObject({ kind: 'adjust', changedMeshes: [sphere?.meshId] });
  });
});

describe('objects that belong together', () => {
  async function sceneWithGroup() {
    const session = await createSession();
    const { id } = onlyObject(session);
    const offset: [number, number, number] = [2, 0, 0];
    session.execute({ name: 'object.duplicate', params: { objects: [id], offset, linked: false } });
    const objects = session.objects().map((object) => object.id);
    session.execute({ name: 'group.create', params: { objects, text: 'Masa' } });
    return { session, objects };
  }

  it('are selected together and survive copying into another document', async () => {
    const { session, objects } = await sceneWithGroup();
    const [group] = session.groups();
    expect(group?.name).toEqual({ key: 'object.group', custom: 'Masa', number: 1 });
    expect(session.objects().map((object) => object.group)).toEqual([group?.id, group?.id]);
    expect(session.withGroups(objects.slice(1))).toEqual(objects);

    expect(session.paste()).toBeNull();
    session.copy(objects);
    session.begin();
    expect(session.groups()).toEqual([]);
    const change = session.paste();
    expect(change?.command).toMatchObject({ name: 'object.paste' });
    // The starting cube stands where the first one was, so the copies go beside it.
    expect(session.groups()).toHaveLength(1);
    expect(session.objects()).toHaveLength(3);
    expect(session.objects().filter(({ selected }) => selected)).toHaveLength(2);
  });
});

describe('the history', () => {
  it('can be walked and its last step done once more', async () => {
    const session = await createSession();
    const { id } = onlyObject(session);
    const move: Command = { name: 'object.move', params: { objects: [id], offset: [1, 0, 0] } };
    session.execute({ name: 'selection.set', params: { objects: [id] } });
    expect(thrownBy(() => session.repeatLast())).toMatchObject({
      messageKey: 'error.session.nothingToRepeat',
    });
    session.execute(move);
    session.repeatLast();
    session.repeatLast();
    const x = () => onlyObject(session).transform.position[0];
    expect(x()).toBe(3);
    const events = record(session);
    expect(session.walk(-2)).toBe(true);
    expect([x(), events.length]).toEqual([1, 1]);
    expect(session.steps()).toEqual({
      done: ['selection.set', 'object.move'],
      undone: ['object.move', 'object.move'],
    });
    expect(session.walk(9)).toBe(true);
    expect(x()).toBe(3);
    expect(session.walk(1)).toBe(false);
  });
});

describe('views into WASM memory', () => {
  it('are valid after the memory has grown, while kept ones are dead', async () => {
    const session = await createSession();
    const { meshId } = onlyObject(session);
    const kept = session.withRenderBuffers(meshId, (views) => views.positions);
    const copy = [...kept];

    const oldBuffer = memory.buffer;
    const others: CoreSession[] = [];
    while (memory.buffer === oldBuffer && others.length < 100_000) {
      others.push(await createSession());
    }
    expect(memory.buffer).not.toBe(oldBuffer);
    expect(kept).toHaveLength(0);

    session.withRenderBuffers(meshId, (views) => {
      expect(views.positions.buffer).toBe(memory.buffer);
      expect([...views.positions]).toEqual(copy);
    });
  });
});

describe('errors', () => {
  it('arrive as CoreError with an i18n key', async () => {
    const session = await createSession();
    const error = thrownBy(() =>
      session.execute({ name: 'object.delete', params: { objects: [99] } }),
    );
    expect(error).toBeInstanceOf(CoreError);
    expect(error).toMatchObject({
      code: 'document.objectNotFound',
      messageKey: 'error.document.objectNotFound',
      params: { id: 99 },
    });
  });

  it('of unknown commands and impossible values leave the document alone', async () => {
    const session = await createSession();
    const { id } = onlyObject(session);
    const before = session.objects();
    const unknown = { name: 'object.explode', params: {} } as unknown as Command;
    expect(thrownBy(() => session.execute(unknown))).toMatchObject({ code: 'command.invalid' });
    // JSON has no NaN; it arrives as `null`, which is no number either.
    expect(thrownBy(() => session.execute(shift(id, NaN)))).toMatchObject({
      code: 'command.invalid',
    });
    expect(thrownBy(() => session.execute(shift(id, 1e9)))).toMatchObject({
      code: 'object.outOfRange',
    });
    expect(session.objects()).toEqual(before);
    expect(session.revision).toBe(0);
  });

  it.each([NaN, Infinity, -1, 0.5, 2.5])('refuse the mesh id %d', async (id) => {
    const session = await createSession();
    expect(() => session.withRenderBuffers(id, () => undefined)).toThrow(CoreError);
  });

  it('of the reader pass through unchanged', async () => {
    const session = await createSession();
    const failure = new Error('upload failed');
    const read = () => {
      throw failure;
    };
    expect(thrownBy(() => session.withRenderBuffers(onlyObject(session).meshId, read))).toBe(
      failure,
    );
  });
});

it('has loadTestGrid only when the WASM has it', async () => {
  expect('loadTestGrid' in (await createSession())).toBe(hasDevtools);
});

describe.runIf(hasDevtools)('loadTestGrid', () => {
  it('replaces the document and tells the listeners', async () => {
    const session = await createSession();
    const events: SessionEvent[] = [];
    const unsubscribe = session.subscribe((event) => events.push(event));
    const cube = onlyObject(session);

    session.loadTestGrid?.(2);
    const grid = onlyObject(session);
    expect(grid).toMatchObject({ name: { key: 'shape.plane' }, faceCount: 4, triangleCount: 8 });
    expect(grid.id).not.toBe(cube.id);
    expect(session.revision).toBe(1);
    expect(events).toEqual([
      {
        revision: 1,
        kind: 'reset',
        command: null,
        changedObjects: [cube.id, grid.id],
        changedMeshes: [cube.meshId, grid.meshId],
      },
    ]);

    unsubscribe();
    session.loadTestGrid?.(3);
    expect(events).toHaveLength(1);
  });

  it('gives a million triangles, although preparing them grows the memory', async () => {
    // Loading a grid leaves room behind that the first buffers fit into. Every session keeps
    // its buffers, so the next ones need new memory.
    const sessions = await Promise.all([1, 2, 3, 4].map(() => createSession()));
    sessions.forEach((session) => session.loadTestGrid?.(708));
    expect(sessions.map(checkMillion)).toContain(true);
  });

  /** Answers whether the memory grew on the way. */
  function checkMillion(session: CoreSession): boolean {
    const { meshId, triangleCount, pointCount } = onlyObject(session);
    expect(triangleCount).toBe(2 * 708 * 708);
    expect(pointCount).toBe(709 * 709);

    const sizeBefore = memory.buffer.byteLength;
    session.withRenderBuffers(meshId, ({ positions, normals, indices, triangleFaces }) => {
      expect(positions).toHaveLength(4 * 708 * 708 * 3);
      expect(indices).toHaveLength(triangleCount * 3);
      expect([...positions.slice(0, 3)]).toEqual([-5, -5, 0]);
      expect([...normals.slice(-3)]).toEqual([0, 0, 1]);
      // The last quad ends with its upper left corner, vertex 4 * n - 1.
      expect(indices.at(-1)).toBe(4 * 708 * 708 - 1);
      expect(triangleFaces.at(-1)).toBe(708 * 708 - 1);
    });
    return memory.buffer.byteLength > sizeBefore;
  }

  it('refuses a bad size and keeps the document', async () => {
    const session = await createSession();
    const before = session.objects();
    expect(thrownBy(() => session.loadTestGrid?.(5000))).toMatchObject({
      code: 'shape.segmentsOutOfRange',
      params: { segments: 5000, min: 1, max: 1024 },
    });
    expect(session.objects()).toEqual(before);
    expect(session.revision).toBe(0);
  });
});
