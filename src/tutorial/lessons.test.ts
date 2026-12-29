import { readdirSync } from 'node:fs';
import { beforeAll, describe, expect, it } from 'vitest';
import en from '../ui/i18n/locales/en.json';
import tr from '../ui/i18n/locales/tr.json';
import commandSource from '../session/generated/Command.ts?raw';
import { createSession } from '../session';
import { tools } from '../ui/tools/registry';
import { loadLessons, rawLessons } from './lessons';
import { isTarget } from './targets';
import { createBench, loadCore, readScene } from './testing';
import type { Lesson } from './types';

function textsOf(value: unknown): string[] {
  if (typeof value === 'string') return [value];
  return typeof value === 'object' && value !== null ? Object.values(value).flatMap(textsOf) : [];
}
const shelf = loadLessons({
  commands: new Set(
    [...commandSource.matchAll(/"name": "([\w.]+)"/g)].map(([, name]) => name ?? ''),
  ),
  targets: (id) => isTarget(id, tools),
  names: { tr: new Set(textsOf(tr)), en: new Set(textsOf(en)) },
});

beforeAll(loadCore);

describe('the lessons', () => {
  it('are sound, in every folder and in the order of the index', () => {
    expect(shelf.problems).toEqual([]);
    const folders = readdirSync(new URL('../../lessons', import.meta.url), { withFileTypes: true })
      .filter((entry) => entry.isDirectory())
      .map(({ name }) => name);
    expect([...rawLessons.keys()].sort()).toEqual(folders.sort());
    expect(shelf.lessons.map(({ id }) => id)).toEqual(folders);
  });

  /** Watches from outside: the lesson must end because of its own steps, not because of a skip. */
  async function play(lesson: Lesson) {
    const bench = await createBench(shelf.lessons);
    const { tutorial } = bench;
    await tutorial.start(lesson.id);
    if (lesson.kind === 'challenge') {
      // Nothing of it is there yet, and the example shows that it can be done.
      expect(tutorial.getSnapshot()).toMatchObject({ parts: lesson.steps.map(() => false) });
      expect(tutorial.doStep()).toBe(true);
      expect(tutorial.getSnapshot()).toMatchObject({ phase: 'completed' });
      return bench;
    }
    for (const [index, step] of lesson.steps.entries()) {
      const at = tutorial.getSnapshot();
      if (at.phase !== 'running') throw new Error(`over before step ${step.id}`);
      expect([at.index, at.step.id, at.isStuck]).toEqual([index, step.id, false]);
      expect(at.targets).toHaveLength(step.highlight?.length ?? 0);
      if (step.viewport) {
        const hints = tutorial.viewportHints();
        for (const [name, hint] of Object.entries(step.viewport)) {
          expect([step.id, name, hint && hints?.[name as 'focus']]).not.toContain(null);
        }
      }
      if (step.complete.type === 'manual') tutorial.next();
      else expect([step.id, tutorial.doStep()]).toEqual([step.id, true]);
    }
    expect(tutorial.getSnapshot()).toMatchObject({ phase: 'completed' });
    return bench;
  }

  it.each(shelf.lessons.map((lesson) => [lesson.id, lesson] as const))(
    '%s can be played from start to end',
    async (_, lesson) => {
      const { saved } = await play(lesson);
      expect(JSON.parse(saved.at(-1) ?? '')).toMatchObject({ completed: [lesson.id] });
    },
  );

  it('begin with scenes that open in the file format of today', async () => {
    const scenes = shelf.lessons.flatMap(({ id, startScene }) =>
      startScene === undefined ? [] : [[id, startScene] as const],
    );
    expect(scenes.length).toBeGreaterThan(0);
    for (const [folder, file] of scenes) {
      const session = await createSession();
      session.open(readScene(folder, file));
      expect([folder, session.objects().length > 0]).toEqual([folder, true]);
    }
  });

  function lessonAbout(id: string): Lesson {
    const lesson = shelf.lessons.find((candidate) => candidate.id === id);
    if (!lesson) throw new Error(`lesson ${id} is missing`);
    return lesson;
  }

  it('leave a round plane with two wings and a vase with walls behind', async () => {
    const [plane, ...others] = (await play(lessonAbout('04-ucak'))).session.objects();
    expect(others).toEqual([]);
    expect(plane?.size.map((length) => Number(length.toFixed(2)))).toEqual([2.84, 2.37, 0.98]);
    expect(plane?.boundsMin[0]).toBeCloseTo(-1.42);
    // The mirror comes first, so that the middle of the body becomes round with the rest.
    const onPlane = plane?.modifiers.map(({ modifier, problem }) => [modifier.kind, problem]);
    expect(onPlane).toEqual([
      ['mirror', null],
      ['smoothSurface', null],
    ]);
    const { session } = await play(lessonAbout('05-vazo'));
    const [vase] = session.objects();
    const effects = vase?.modifiers.map(({ modifier, problem }) => [modifier.kind, problem]);
    expect(effects).toEqual([
      ['smoothSurface', null],
      ['thicken', null],
    ]);
    // It stands on its base: that is much more than the point on which a ball lies.
    const width = vase?.size[0] ?? 0;
    const ground = session.rayQuery({ origin: [width / 4, 0, -1], direction: [0, 0, 1] });
    expect(ground?.point[2]).toBeLessThan(0.03);
  });

  it('leave a name tag behind that can be printed as it is', async () => {
    const { session, print } = await play(lessonAbout('06-isimlik'));
    expect(print.getVerdict()).toBe('ready');
    const [tag, letters, drill] = session.objects();
    expect(tag?.size.map((length) => Number(length.toFixed(4)))).toEqual([0.1, 0.03, 0.004]);
    expect([letters?.text?.words, letters?.boundsMin[2]]).toEqual(['Ada', expect.closeTo(0.004)]);
    expect([drill?.role, tag?.uncut]).toEqual(['tool', null]);
  });

  it('leave a lamp behind of which every part is made of something else', async () => {
    const { session, materialsShown } = await play(lessonAbout('07-lamba'));
    const known = session.materials();
    const [shade, foot, stem, bulb] = session
      .objects()
      .map(({ materials }) => materials.map((id) => known.find((it) => it.id === id)?.look));
    expect(shade).toMatchObject([{ color: '#f0a93a', transparency: 0.8 }]);
    expect(foot).toHaveLength(2);
    expect(foot?.map((look) => look?.metallic)).toEqual([1, 1]);
    expect(foot?.map((look) => look?.color).sort()).toEqual(['#2d4a8c', '#c4c9cf']);
    expect(stem).toMatchObject([{ color: '#eb9a72', metallic: 1 }]);
    expect(bulb).toMatchObject([{ glow: 1.2, metallic: 0 }]);
    // In the solid view nobody would see the difference.
    expect(materialsShown.times).toBeGreaterThan(0);
  });

  it('leave a hut behind with a pattern on every part', async () => {
    const { session, materialsShown } = await play(lessonAbout('08-kulube'));
    expect(materialsShown.times).toBeGreaterThan(0);
    const known = session.materials();
    const [walls, roof, door, chimney, ground] = session
      .objects()
      .map(({ materials }) => known.find(({ id }) => id === materials[0]));
    const patterns = [walls, roof, door, chimney, ground].map((it) => it?.pattern);
    expect(patterns).toEqual(['brick', 'tiles', 'planks', 'brick', 'concrete']);
    // Bricks are as large on the chimney as on the wall, so it is one material.
    expect(chimney?.id).toBe(walls?.id);
    expect(roof?.look.color).toBe('#d2433c');
    expect(door?.look.texture?.turn).toBeCloseTo(Math.PI / 2);
    expect(ground?.look.texture?.size[0]).toBeCloseTo(0.8);
  });

  it('leave a table, a cup and a stool beside the table behind', async () => {
    const table = lessonAbout('02-masa');
    const cup = lessonAbout('03-bardak');
    const stool = lessonAbout('03b-tabure');
    const furniture = (await play(table)).session.objects();
    expect(furniture).toHaveLength(5);
    expect(furniture.map(({ boundsMin }) => boundsMin[2])).toEqual([
      expect.closeTo(0.7),
      ...[0, 0, 0, 0].map((ground) => expect.closeTo(ground) as number),
    ]);
    const [body, ...others] = (await play(cup)).session.objects();
    expect(others).toEqual([]);
    expect(body?.size.map((length) => Number(length.toFixed(3)))).toEqual([0.08, 0.08, 0.1]);
    expect((await play(stool)).session.objects()).toHaveLength(5 + 4);
  });

  it('do not take blocks that hang below the seat for the legs of a stool', async () => {
    const { session, tutorial } = await createBench(shelf.lessons);
    await tutorial.start('03b-tabure');
    function put(size: [number, number, number], position: [number, number, number]) {
      const shape = { kind: 'cylinder', radius: 0.5, height: 1, segments: 32 } as const;
      session.execute({ name: 'object.add', params: { shape, position } });
      const object = session.objects().at(-1)?.id ?? NaN;
      session.execute({ name: 'object.setSize', params: { object, size } });
    }
    const legs = [
      ...([
        [1.5, 0.12],
        [1.4, -0.06],
        [1.6, -0.06],
      ] as const),
    ];
    const withoutLegs = { phase: 'running', parts: [true, true, false] };
    put([0.35, 0.35, 0.04], [1.5, 0, 0.42]);
    for (const [x, y] of legs) put([0.05, 0.05, 0.05], [x, y, 0.37]);
    expect(tutorial.getSnapshot()).toMatchObject(withoutLegs);
    // Three legs side by side would tip over.
    for (const aside of [0, 0.02, 0.04]) put([0.02, 0.02, 0.42], [1.53 + aside, 0.05, 0]);
    expect(tutorial.getSnapshot()).toMatchObject(withoutLegs);
    for (const [x, y] of legs) put([0.04, 0.04, 0.42], [x, y, 0]);
    expect(tutorial.getSnapshot()).toMatchObject({ phase: 'completed' });
  });
});
