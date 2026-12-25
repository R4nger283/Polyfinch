import { readdirSync, readFileSync, statSync } from 'node:fs';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { initSync } from '../../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type CoreSession } from '../../session';
import { examples, loadExample } from './exampleModels';

const wasmFile = new URL('../../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);
const folder = new URL('./examples/', import.meta.url);

beforeAll(() => {
  initSync({ module: readFileSync(wasmFile) });
});

async function open(name: string): Promise<CoreSession> {
  const session = await createSession();
  session.open(readFileSync(new URL(name, folder)));
  return session;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('example models', () => {
  it('has a file for each language and a picture for each theme, and nothing else', () => {
    const wanted = examples.flatMap((id) => [
      ...[`${id}.dark.webp`, `${id}.light.webp`],
      ...[`${id}.en.polyfinch`, `${id}.tr.polyfinch`],
    ]);
    expect(readdirSync(folder).sort()).toEqual(wanted.sort());
  });

  // Anything else would end the session with the crash screen, unsaved work and all.
  it('is a missing file, not a crash, when one cannot be loaded', async () => {
    for (const answer of [
      () => Promise.resolve(new Response('', { status: 404 })),
      () => Promise.reject(new TypeError('Failed to fetch')),
    ]) {
      vi.stubGlobal('fetch', answer);
      await expect(loadExample('rocket', 'tr')).rejects.toMatchObject({ code: 'file.notFound' });
    }
  });

  it('stays small', () => {
    const sizes = readdirSync(folder).map((name) => statSync(new URL(name, folder)).size);
    expect(sizes.reduce((sum, size) => sum + size, 0)).toBeLessThan(300_000);
  });

  it.each(examples)('%s opens, the same in both languages but for the names', async (id) => {
    const turkish = (await open(`${id}.tr.polyfinch`)).objects();
    const english = (await open(`${id}.en.polyfinch`)).objects();
    expect(turkish.length).toBeGreaterThan(5);
    const places = (objects: typeof turkish) => objects.map(({ transform }) => transform);
    expect(places(turkish)).toEqual(places(english));
    expect(turkish.map(({ name }) => name)).not.toEqual(english.map(({ name }) => name));
  });

  // Faces that look inwards are drawn in the warning colour, and an open edge is a hole.
  it.each(examples)('%s is made of closed bodies that face outwards', async (id) => {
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
    expect(seen.size).toBeGreaterThan(3);
  });
});
