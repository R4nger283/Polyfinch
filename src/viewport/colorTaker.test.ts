import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type Command, type CoreError } from '../session';
import { DEFAULT_CAMERA, project, viewFrom } from './camera';
import { createColorTaker } from './colorTaker';
import { screenViewOf } from './sight';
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

/** Three cubes in a row; the first one is red with a blue face on top. */
async function setUp() {
  const session = await createSession();
  const run = (command: Command) => session.execute(command);
  run({ name: 'object.delete', params: { objects: session.objects().map(({ id }) => id) } });
  for (const x of [-1.5, 0, 1.5]) {
    run({ name: 'object.add', params: { shape: { kind: 'cube', size: 1 }, position: [x, 0, 0] } });
  }
  const [first = 0, second = 0, third = 0] = session.objects().map(({ id }) => id);
  const look = (color: string) => ({
    look: { color, metallic: 0, roughness: 0.5, glow: 0, transparency: 0 },
  });
  run({ name: 'object.setMaterial', params: { objects: [first], paint: look('#ff0000') } });
  run({ name: 'edit.start', params: { object: first, kind: 'faces' } });
  const { x, y, z } = { x: -1.5, y: 0, z: 5 };
  const above = session.rayQuery({ origin: [x, y, z], direction: [0, 0, -1] });
  run({ name: 'edit.select', params: { elements: { faces: [above?.face ?? 0] } } });
  run({ name: 'mesh.setMaterial', params: { paint: look('#0000ff') } });
  run({ name: 'edit.stop', params: {} });
  const [onTaken, onProblem] = [vi.fn(), vi.fn<(error: CoreError) => void>()];
  const taker = createColorTaker({
    ...{ session, size, onTaken, onProblem },
    camera: () => camera,
  });
  const select = (...objects: number[]) => run({ name: 'selection.set', params: { objects } });
  const colors = () => {
    const known = new Map(session.materials().map(({ id, look }) => [id, look.color]));
    return session
      .objects()
      .map(({ materials }) => materials.map((id) => (id === null ? null : known.get(id))));
  };
  return { session, taker, select, colors, ids: [first, second, third], onTaken, onProblem };
}

describe('createColorTaker', () => {
  it('paints what is selected with the colour of the face there', async () => {
    const { session, taker, select, colors, ids, onTaken } = await setUp();
    select(ids[1]!, ids[2]!);
    taker.take(at([-1.5, 0, 1]));
    expect(colors().slice(1)).toEqual([['#0000ff'], ['#0000ff']]);
    expect(onTaken).toHaveBeenCalledTimes(1);
    // The same material, and one step.
    expect(session.materials()).toHaveLength(2);
    session.undo();
    expect(colors().slice(1)).toEqual([[], []]);
  });

  it('takes what the brush has painted as a colour alone', async () => {
    const { session, taker, select, colors, ids } = await setUp();
    const place = at([-1.5, 0, 1]);
    // So large that all of the cube gets the same.
    const stroke = { path: [[place.x, place.y]] as [number, number][], radius: 1e6, strength: 1 };
    const view = screenViewOf(camera, size, true);
    const params = { object: ids[0]!, view, ...stroke, color: '#00ff00' };
    session.execute({ name: 'object.paint', params });
    select(ids[2]!);
    taker.take(place);
    expect(colors()).toEqual([['#ff0000', '#0000ff'], [], ['#00ff00']]);
  });

  it('takes the paint off with a place that has none', async () => {
    const { taker, select, colors, ids } = await setUp();
    select(ids[0]!);
    taker.take(at([1.5, 0, 1]));
    expect(colors()).toEqual([[], [], []]);
  });

  it('counts the place where the button is let go', async () => {
    const { taker, select, colors, ids, onTaken } = await setUp();
    select(ids[2]!);
    const drag = taker.start(at([0, 0, 1]));
    drag.move(at([-1.5, 0.2, 1]), none);
    expect(onTaken).not.toHaveBeenCalled();
    drag.finish(none);
    expect(colors()[2]).toEqual(['#0000ff']);
  });

  it('stays ready beside the model, and says when nothing is selected', async () => {
    const { taker, select, onTaken, onProblem } = await setUp();
    select();
    taker.take(at([0, 4, 0]));
    expect(onProblem).not.toHaveBeenCalled();
    taker.take(at([-1.5, 0, 1]));
    expect(onProblem.mock.lastCall?.[0].code).toBe('selection.empty');
    expect(onTaken).not.toHaveBeenCalled();
  });
});
