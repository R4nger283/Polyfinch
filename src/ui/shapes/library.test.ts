import { readdirSync, readFileSync, statSync } from 'node:fs';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { initSync } from '../../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type CoreSession } from '../../session';
import en from '../i18n/locales/en.json';
import tr from '../i18n/locales/tr.json';
import { loadPart, readyParts } from './library';

const wasmFile = new URL('../../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);
const folder = new URL('./parts/', import.meta.url);
const ids = Object.values(readyParts).flat();

beforeAll(() => {
  initSync({ module: readFileSync(wasmFile) });
});

afterEach(() => {
  vi.unstubAllGlobals();
});

async function open(name: string): Promise<CoreSession> {
  const session = await createSession();
  session.open(readFileSync(new URL(name, folder)));
  return session;
}

describe('ready parts', () => {
  it('has a file for each language and a picture, and nothing else', () => {
    const wanted = ids.flatMap((id) => [
      ...[`${id}.webp`, `${id}.en.polyfinch`, `${id}.tr.polyfinch`],
    ]);
    expect(readdirSync(folder).sort()).toEqual(wanted.sort());
  });

  // Everybody downloads them with the program, wanted or not.
  it('stays small', () => {
    const sizes = readdirSync(folder).map((name) => statSync(new URL(name, folder)).size);
    expect(sizes.reduce((sum, size) => sum + size, 0)).toBeLessThan(700_000);
  });

  it('is a missing file, not a crash, when one cannot be loaded', async () => {
    vi.stubGlobal('fetch', () => Promise.reject(new TypeError('Failed to fetch')));
    await expect(loadPart('chair', 'tr')).rejects.toMatchObject({ code: 'file.notFound' });
  });

  it.each(ids)('%s is one thing in both languages, called as on its tile', async (id) => {
    const places: unknown[] = [];
    for (const [language, texts] of Object.entries({ tr, en })) {
      const session = await open(`${id}.${language}.polyfinch`);
      const objects = session.objects();
      const groups = session.groups();
      expect(groups.length).toBe(objects.length > 1 ? 1 : 0);
      expect((groups[0] ?? objects[0])?.name.custom).toBe(texts.readyParts[id]);
      places.push(objects.map(({ transform }) => transform));
    }
    expect(places[0]).toEqual(places[1]);
  });

  it.each(ids)('%s stands on the ground, in the middle, as large as in life', async (id) => {
    const objects = (await open(`${id}.tr.polyfinch`)).objects();
    const lowest = (axis: 0 | 1 | 2) => Math.min(...objects.map((it) => it.boundsMin[axis]));
    const highest = (axis: 0 | 1 | 2) => Math.max(...objects.map((it) => it.boundsMax[axis]));
    expect(Math.abs(lowest(2))).toBeLessThan(0.05);
    expect(highest(2)).toBeGreaterThan(0.2);
    expect(highest(2)).toBeLessThan(4.5);
    for (const axis of [0, 1] as const) {
      expect(lowest(axis)).toBeLessThan(0);
      expect(highest(axis)).toBeGreaterThan(0);
    }
  });

  // Faces that look inwards are drawn in the warning colour, and an open edge is a hole.
  it.each(ids)('%s is made of closed bodies that face outwards', async (id) => {
    const session = await open(`${id}.tr.polyfinch`);
    const seen = new Set<number>();
    for (const { id: object, meshId, name } of session.objects()) {
      if (seen.has(meshId)) continue;
      seen.add(meshId);
      session.execute({ name: 'edit.start', params: { object, kind: 'faces' } });
      expect(session.editInfo(), name.custom ?? '').toMatchObject({ openEdges: 0 });
      // Refuses when there is nothing to turn.
      expect(() => {
        session.execute({ name: 'mesh.fixFacing', params: {} });
      }, name.custom ?? '').toThrow(expect.objectContaining({ code: 'edit.nothingChanges' }));
      session.execute({ name: 'edit.stop', params: {} });
    }
  });
});
