import { readFileSync } from 'node:fs';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { initSync } from '../../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type CoreSession } from '../../session';
import en from '../i18n/locales/en.json';
import tr from '../i18n/locales/tr.json';
import { useUi } from '../state/store';
import { finderTools, lookWider } from './finderTools';
import type { ToolContext } from './registry';
import { runTool } from './runTool';

const wasmFile = '../../../crates/core-wasm/pkg/polyfinch_core_bg.wasm';
let session: CoreSession;

beforeAll(() => {
  initSync({ module: readFileSync(new URL(wasmFile, import.meta.url)) });
});
beforeEach(async () => {
  session = await createSession();
  session.execute({ name: 'selection.set', params: { objects: [] } });
  useUi.getState().clearNotice();
});
afterEach(() => {
  vi.useRealTimers();
});

function use(id: string) {
  const tool = finderTools.find((it) => it.id === id);
  if (!tool) throw new Error(`no tool ${id}`);
  runTool(tool, { session } as ToolContext);
}
const notice = () => useUi.getState().notice;

/** One flat face with four corners, selected. */
function editPlane() {
  const shape = { kind: 'plane', size: 1, segments: 1 } as const;
  session.execute({ name: 'object.add', params: { shape, position: [3, 0, 0] } });
  const object = session.objects().at(-1)?.id ?? 0;
  session.execute({ name: 'edit.start', params: { object, kind: 'faces' } });
  session.execute({ name: 'edit.selectBy', params: { by: 'all' } });
}

describe('tools that select by a rule', () => {
  it('say what it means that there is nothing, and leave the selection alone', () => {
    editPlane();
    for (const id of ['findCrowdedEdges', 'findInterior', 'findLoose', 'findManySided']) {
      use(id);
      expect(notice()).toEqual({ kind: 'foundNothing', tool: id, wider: [] });
    }
    expect(session.editInfo()).toMatchObject({ kind: 'faces', selected: 1 });
  });

  it('tell nothing there from already selected', () => {
    editPlane();
    use('findOpenEdges');
    expect(session.editInfo()).toMatchObject({ kind: 'edges', selected: 4 });
    use('findOpenEdges');
    expect(notice()).toMatchObject({ kind: 'coreError', error: { code: 'edit.nothingChanges' } });
  });

  it('look wider until there is something, or nothing at all', () => {
    editPlane();
    use('similarSize');
    const nothing = notice();
    if (nothing?.kind !== 'foundNothing') throw new Error('a notice expected');
    expect(nothing.wider).toHaveLength(5);
    lookWider(session, nothing.tool, nothing.wider);
    expect(notice()).toEqual({ kind: 'foundNothing', tool: 'similarSize', wider: [] });
    expect(session.history().adjustable?.name).not.toBe('edit.selectSimilar');

    // Its two triangles meet in an edge that bends by a few degrees.
    session.execute({ name: 'edit.select', params: { elements: { points: [0] } } });
    session.execute({ name: 'mesh.move', params: { offset: [0, 0, 0.1] } });
    session.execute({ name: 'edit.selectKind', params: { kind: 'faces' } });
    session.execute({ name: 'edit.selectBy', params: { by: 'all' } });
    session.execute({ name: 'mesh.triangulate', params: {} });
    use('findSharp');
    const flat = notice();
    if (flat?.kind !== 'foundNothing') throw new Error('a notice expected');
    lookWider(session, flat.tool, flat.wider);
    expect(session.editInfo()).toMatchObject({ kind: 'edges', selected: 1 });
    expect(session.history().adjustable).toMatchObject({ name: 'edit.selectTrait' });
  });

  it('leave more time to look wider than to read that there is nothing', () => {
    editPlane();
    vi.useFakeTimers();
    use('findInterior');
    vi.advanceTimersByTime(7000);
    expect(notice()).toBeNull();
    use('similarSize');
    vi.advanceTimersByTime(15_000);
    expect(notice()).toMatchObject({ kind: 'foundNothing', tool: 'similarSize' });
    vi.advanceTimersByTime(6000);
    expect(notice()).toBeNull();
  });

  it('have a Blender name each, and a sentence for finding nothing', () => {
    const missing = finderTools.filter(({ id, menu }) => !menu && id !== 'selectPath');
    for (const texts of [tr, en]) {
      expect(Object.keys(texts.notice.foundNothing).sort()).toEqual(
        missing.map(({ id }) => id).sort(),
      );
      const named = Object.entries(texts.tool).filter(([, text]) => 'blender' in text);
      expect(named.map(([id]) => id)).toEqual(
        expect.arrayContaining(finderTools.map(({ id }) => id)),
      );
    }
  });
});
