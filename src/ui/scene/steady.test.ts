import { readFileSync } from 'node:fs';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { initSync } from '../../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type Command, type CoreSession, type ObjectId } from '../../session';
import { editState } from '../tools/useEditing';
import { listedObjects } from './steady';

const wasmFile = new URL('../../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);

let session: CoreSession;
let cube: ObjectId;

beforeAll(() => {
  initSync({ module: readFileSync(wasmFile) });
});
beforeEach(async () => {
  session = await createSession();
  cube = session.objects()[0]?.id ?? 0;
});

/** One step of a drag, with the values of before and after. */
function dragging<T>(read: (session: CoreSession) => T, command: Command): [T, T] {
  const before = read(session);
  session.preview(command);
  return [before, read(session)];
}

describe('what a drag leaves alone is not drawn again', () => {
  it('the scene list, while an object is moved, turned or stretched', () => {
    const [before, after] = dragging(listedObjects, {
      name: 'object.move',
      params: { objects: [cube], offset: [1, 0, 0] },
    });
    expect(after).toBe(before);
    expect(session.objects()).not.toBe(before);
    expect(session.objects()[0]?.transform.position[0]).toBe(1);
  });

  it('the tools, while a part of an object is moved', () => {
    session.execute({ name: 'edit.start', params: { object: cube, kind: 'faces' } });
    session.execute({ name: 'edit.select', params: { elements: { faces: [0] } } });
    const [before, after] = dragging(editState, {
      name: 'mesh.move',
      params: { offset: [0, 0, 1] },
    });
    expect(before).toMatchObject({ object: cube, kind: 'faces', selected: 1 });
    expect(after).toBe(before);
    expect(session.editInfo()?.middle).not.toEqual(before);
  });
});

describe('what the scene list shows', () => {
  const changes: [string, () => void][] = [
    ['a name', () => rename('Table')],
    ['what is selected', () => run({ name: 'selection.set', params: { objects: [cube] } })],
    [
      'what can be seen',
      () => run({ name: 'object.setVisible', params: { objects: [cube], visible: false } }),
    ],
    ['how many there are', () => run({ name: 'object.delete', params: { objects: [cube] } })],
  ];
  const run = (command: Command) => {
    session.execute(command);
  };
  const rename = (text: string) => {
    run({ name: 'object.rename', params: { object: cube, text } });
  };

  it.each(changes)('is new when it is different: %s', (_, change) => {
    const before = listedObjects(session);
    change();
    expect(listedObjects(session)).not.toBe(before);
    expect(listedObjects(session)).toBe(session.objects());
  });
});

describe('what the tools know of the edited object', () => {
  it('is new when something else is selected, and gone when editing ends', () => {
    expect(editState(session)).toBeNull();
    session.execute({ name: 'edit.start', params: { object: cube, kind: 'faces' } });
    session.execute({ name: 'edit.select', params: { elements: { faces: [0] } } });
    const one = editState(session);
    session.execute({ name: 'edit.select', params: { elements: { faces: [1, 2] } } });
    expect(editState(session)).toMatchObject({ kind: 'faces', selected: 2 });
    expect(editState(session)).not.toBe(one);
    session.execute({ name: 'edit.stop', params: {} });
    expect(editState(session)).toBeNull();
  });
});
