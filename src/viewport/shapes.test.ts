import { readFileSync } from 'node:fs';
import { beforeAll, expect, it } from 'vitest';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type Command, type ScreenView } from '../session';
import { createShapes } from './shapes';
import { graphicsMemory } from './testing';

const nowhere = new Set<never>();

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
    const wanted = { lines: true, textured: nowhere };
    const ids = shapes.missing([shapeId], wanted);
    while (!shapes.bring(session, ids, wanted, 0)) turns += 1;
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

/** The start of a PNG of 2 x 2 pixels; the core reads no further. */
const PICTURE = Uint8Array.of(
  ...[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52],
  ...[0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0, 0, 0, 0x72, 0xb6, 0x0d, 0x24],
);

it('gets the places in a picture only where one is shown', async () => {
  const session = await createSession();
  const [cube] = session.objects();
  if (!cube) throw new Error('expected an object');
  session.setTexture(PICTURE, { objects: [cube.id] });
  const shapeId = session.objects()[0]?.shapeId ?? -1;

  const card = graphicsMemory();
  const shapes = createShapes(card.gl);
  const bring = (textured: ReadonlySet<number>) => {
    const wanted = { lines: false, textured };
    const ids = shapes.missing([shapeId], wanted);
    const { size } = ids;
    while (!shapes.bring(session, ids, wanted, Infinity));
    shapes.settle(new Set([shapeId]));
    return { size, seen: card.readAll(shapes.get(shapeId)!.surface) };
  };
  expect(bring(new Set()).seen.uv).toBeUndefined();
  const { size, seen } = bring(new Set([shapeId]));
  expect(size).toBe(1);
  // Each side of the cube has the picture once: its corners are half a side from the middle.
  const { uv = [], position = [] } = seen;
  expect(uv.length / 2).toBe(position.length / 3);
  // Each side has the middle of the picture in its own middle.
  const across = position.filter((_, at) => at % 3 === 0);
  const half = Math.max(...across.map(Math.abs));
  for (const place of uv) expect(Math.abs(place)).toBeCloseTo(half, 5);
  // Whoever wants fewer keeps what is there.
  expect(bring(new Set()).size).toBe(0);
});

/** 20 m x 10 m around the origin from above, on 200 x 100 pixels. */
const FROM_ABOVE = {
  corners: [
    [-10, 5],
    [10, 5],
    [10, -5],
    [-10, -5],
  ].map(([x = 0, y = 0]) => ({ origin: [x, y, 50], direction: [0, 0, -1] })),
  size: [200, 100],
  sight: { eye: null, direction: [0, 0, -1], through: false },
} as unknown as ScreenView;

it('makes room for paint when the first of it comes', async () => {
  const session = await createSession();
  const [cube] = session.objects();
  if (!cube) throw new Error('expected an object');
  const card = graphicsMemory();
  const shapes = createShapes(card.gl);
  const wanted = { lines: false, textured: nowhere };
  const look = () => {
    const shapeId = session.objects()[0]?.shapeId ?? -1;
    shapes.change([shapeId]);
    const ids = shapes.missing([shapeId], wanted);
    while (!shapes.bring(session, ids, wanted, Infinity));
    shapes.settle(new Set([shapeId]));
    return shapes.get(shapeId)!.surface;
  };
  const before = look();
  expect(shapes.hasPaint()).toBe(false);
  const stroke = { object: cube.id, view: FROM_ABOVE, radius: 30, strength: 1 };
  const params = { ...stroke, path: [[100, 50]] as [number, number][], color: '#ff0000' };
  session.execute({ name: 'object.paint', params });
  const after = look();
  expect(after).toBe(before);
  expect(shapes.hasPaint()).toBe(true);
  // The top is red, and what is below it bare.
  const { position = [], coat = [] } = card.readAll(after);
  expect(coat.length / 4).toBe(position.length / 3);
  const highest = Math.max(...position.filter((_, at) => at % 3 === 2));
  for (let vertex = 0; vertex < coat.length / 4; vertex += 1) {
    const isTop = position[3 * vertex + 2] === highest;
    const own = coat.slice(4 * vertex, 4 * vertex + 4);
    expect(own).toEqual(isTop ? [255, 0, 0, 255] : [0, 0, 0, 0]);
  }
  session.undo();
  expect(card.readAll(look()).coat?.every((part) => part === 0)).toBe(true);
});
