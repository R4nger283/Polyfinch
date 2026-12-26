import { readFileSync } from 'node:fs';
import { beforeAll, expect, it } from 'vitest';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type Command } from '../session';
import { createShapes } from './shapes';
import { graphicsMemory } from './testing';

beforeAll(() => {
  const file = new URL('../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);
  initSync({ module: readFileSync(file) });
});

/** The three numbers that each of these vertices has, as text. */
const at = (numbers: ArrayLike<number>, vertices: readonly number[]) =>
  vertices.map((vertex) => [0, 1, 2].map((axis) => numbers[3 * vertex + axis]).join(' '));

it('shows in the end what the core would give at once', async () => {
  const session = await createSession();
  const run = (command: Command) => session.execute(command);
  // Large enough for several parts.
  const shape = { kind: 'sphere', radius: 1, segments: 200, rings: 100 } as const;
  run({ name: 'object.delete', params: { objects: session.objects().map(({ id }) => id) } });
  run({ name: 'object.add', params: { shape, position: [0, 0, 0] } });
  const [object] = session.objects();
  if (!object) throw new Error('expected an object');
  const { id, shapeId } = object;

  const card = graphicsMemory();
  const shapes = createShapes(card.gl);
  for (const smooth of [false, true]) {
    run({ name: 'object.setSmooth', params: { objects: [id], smooth } });
    shapes.change([shapeId]);
    let turns = 1;
    const ids = shapes.missing([shapeId], true);
    while (!shapes.bring(session, ids, true, 0)) turns += 1;
    expect(turns).toBeGreaterThan(3);
    shapes.settle(new Set([shapeId]));

    const { surface, lines } = shapes.get(shapeId)!;
    const { position = [], normal = [], index = [] } = card.readAll(surface);
    const { index: ends = [] } = card.readAll(lines!);
    session.withRenderBuffers(shapeId, (wanted) => {
      const seen = [...wanted.indices];
      expect(at(position, index)).toEqual(at(wanted.positions, seen));
      expect(at(normal, index)).toEqual(at(wanted.normals, seen));
      // At every corner of a face one line begins and one ends.
      const corners = Array.from({ length: wanted.positions.length / 3 }, (_, corner) => corner);
      const places = at(wanted.positions, corners);
      const side = (which: number) => ends.filter((_, place) => place % 2 === which);
      expect(at(position, side(0))).toEqual(places);
      expect(at(position, side(1)).sort()).toEqual(places.sort());
      // Only where the surface is curved, faces share their vertices.
      expect(position.length < wanted.positions.length / 3).toBe(smooth);
    });
    expect(card.buffers.size).toBe(4);
  }
});
