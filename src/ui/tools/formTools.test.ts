import { readFileSync } from 'node:fs';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { initSync } from '../../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type Command, type CoreSession } from '../../session';
import en from '../i18n/locales/en.json';
import tr from '../i18n/locales/tr.json';
import { adjustableChoices, adjustableValues } from '../scene/adjustable';
import { useUi } from '../state/store';
import { startEditing } from './editTools';
import { anySeed, formTools } from './formTools';
import type { ToolContext } from './registry';
import { runTool } from './runTool';

const wasmFile = '../../../crates/core-wasm/pkg/polyfinch_core_bg.wasm';
const settings = { language: 'tr', lengthUnit: 'auto' } as const;
let session: CoreSession;

beforeAll(() => {
  initSync({ module: readFileSync(new URL(wasmFile, import.meta.url)) });
});
beforeEach(async () => {
  session = await createSession();
  useUi.getState().clearNotice();
  useUi.getState().changeSettings({ soft: false, softRadius: 0.5 });
});

/** As a click on its button does. */
function use(id: string) {
  const tool = formTools.find((it) => it.id === id);
  if (!tool) throw new Error(`no tool ${id}`);
  runTool(tool, { session } as ToolContext);
}
const last = () => {
  const command = session.history().adjustable;
  if (!command) throw new Error('nothing was done');
  return command;
};
const shown = (command: Command) =>
  adjustableValues(command, settings).map(({ id, quantity, value }) =>
    `${id} ${quantity.format(value)} ${quantity.unit}`.trim(),
  );

/** Everything of the only object is selected. */
function editCube(size: number) {
  const [cube] = session.objects();
  if (!cube) throw new Error('no cube');
  const factor: [number, number, number] = [size, size, size];
  if (size !== 1) {
    session.execute({
      name: 'object.resize',
      params: { objects: [cube.id], factor, pivot: [0, 0, 0] },
    });
  }
  startEditing(session, 'faces');
  session.execute({ name: 'edit.selectBy', params: { by: 'all' } });
}

describe('tools for the form', () => {
  it('begin with a length that can be seen on the object, whatever its size', () => {
    editCube(1);
    use('inflate');
    expect(shown(last())).toEqual(['distance 5 cm']);
    session.undo();
    use('scatter');
    expect(shown(last())[0]).toBe('distance 2 cm');
  });

  it('measure the object as it is in the world', () => {
    editCube(0.03);
    use('inflate');
    expect(shown(last())).toEqual(['distance 2 mm']);
    expect(session.objects()[0]?.size[0]).toBeCloseTo(0.034, 5);
  });

  it('say what is missing instead of "nothing changes" when a cube shall become a ball', () => {
    editCube(1);
    use('toSphere');
    expect(useUi.getState().notice).toMatchObject({ error: { code: 'edit.alreadyRound' } });
    session.execute({ name: 'mesh.subdivide', params: { cuts: 1 } });
    use('toSphere');
    expect(useUi.getState().notice).toBeNull();
    expect(shown(last())).toEqual(['share 100 %']);
  });

  it('take the surroundings along while the soft selection is on', () => {
    editCube(1);
    session.execute({ name: 'edit.select', params: { elements: { faces: [1] } } });
    useUi.getState().changeSettings({ soft: true, softRadius: 1.5 });
    for (const id of ['inflate', 'relax', 'scatter']) {
      use(id);
      expect(last().params, id).toMatchObject({ soft: { radius: 1.5 } });
      expect(shown(last()), id).toContain('reach 1,5 m');
      expect(adjustableChoices(last(), 1).map((it) => it.id)).toEqual(
        expect.arrayContaining(['falloff', 'connected']),
      );
      session.undo();
    }
    useUi.getState().changeSettings({ soft: false });
    use('inflate');
    expect(last().params).not.toHaveProperty('soft');
  });
});

describe('the seed', () => {
  it('is a small whole number and never the same twice in a row', () => {
    for (const before of [0, 1, 998, 999, 123_456]) {
      for (let time = 0; time < 200; time += 1) {
        const seed = anySeed(before);
        expect(Number.isInteger(seed) && seed >= 0 && seed < 1000).toBe(true);
        expect(seed).not.toBe(before);
      }
    }
  });

  it('is the only number for which another one can be drawn', () => {
    const scatter: Command = { name: 'mesh.scatter', params: { distance: 0.02, seed: 7 } };
    const values = adjustableValues(scatter, settings);
    expect(values.filter(({ isChance }) => isChance).map(({ id }) => id)).toEqual(['seed']);
    expect(values[1]?.with(8)).toEqual({
      name: 'mesh.scatter',
      params: { distance: 0.02, seed: 8 },
    });
    // The core knows no negative ones and would not even read the command.
    expect(values[1]?.with(-1).params).toMatchObject({ seed: 0 });
  });
});

describe('what can be adjusted afterwards', () => {
  it('are all numbers of the command, each in its unit', () => {
    const relax: Command = { name: 'mesh.relax', params: { strength: 0.5 } };
    expect(shown(relax)).toEqual(['strength 50 %', 'repeats 1']);
    expect(adjustableValues(relax, settings)[1]?.with(4)).toEqual({
      name: 'mesh.relax',
      params: { strength: 0.5, repeats: 4 },
    });
    // As the core fills it in.
    editCube(1);
    use('triangulate');
    use('joinTriangles');
    expect(shown(last())).toEqual(['bend 40 °', 'slant 40 °']);
    expect(shown({ name: 'mesh.joinTriangles', params: {} })).toEqual(['bend 40 °', 'slant 40 °']);
  });

  it('shows the height only for triangles around a middle', () => {
    const corners: Command = { name: 'mesh.triangulate', params: {} };
    expect(shown(corners)).toEqual([]);
    const center = adjustableChoices(corners, 1)[0]?.with('center');
    expect(center).toEqual({ name: 'mesh.triangulate', params: { way: 'center' } });
    expect(center && shown(center)).toEqual(['height 0 cm']);
  });

  it('has a text in both languages for every choice', () => {
    const relax: Command = { name: 'mesh.relax', params: { strength: 0.5, soft: { radius: 1 } } };
    const choices = [relax, { name: 'mesh.triangulate', params: {} } as const].flatMap((command) =>
      adjustableChoices(command, 1),
    );
    expect(choices.map(({ id }) => id)).toEqual(['rim', 'falloff', 'connected', 'triangles']);
    for (const { text } of choices.flatMap((it) => it.choices)) {
      for (const language of [tr, en]) {
        const found = text
          .split('.')
          .reduce<unknown>((node, key) => (node as Record<string, unknown>)[key], language);
        expect(found, text).toBeTypeOf('string');
      }
    }
  });
});
