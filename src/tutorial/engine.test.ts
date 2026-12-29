import { beforeAll, describe, expect, it, vi } from 'vitest';
import type { Command, CoreSession } from '../session';
import { createTutorial } from './engine';
import { HINT_AFTER_MS } from './machine';
import { rawLessons } from './lessons';
import { createBench, fakePrint, loadCore, type Bench } from './testing';
import type { Condition, Lesson, LessonStep, SceneCondition } from './types';

beforeAll(loadCore);

const text = { tr: 'Yap.', en: 'Do it.' };
const lessonOf = (steps: LessonStep[], version = 1): Lesson => ({
  ...{ id: 'x', version, kind: 'tip', title: text, summary: text, minutes: 1, level: 'basic' },
  ...{ requires: [], steps },
});
const step = (id: string, complete: Condition, auto: LessonStep['auto'] = []): LessonStep => ({
  ...{ id, text, complete, auto },
});
const read = step('oku', { type: 'manual' });

const position: [number, number, number] = [3, 0, 0];
const cube = { kind: 'cube', size: 1 } as const;
const addCube: Command = { name: 'object.add', params: { shape: cube, position } };
const add = step(
  'ekle',
  { type: 'command', name: 'object.add', where: { 'shape.kind': { eq: 'cube' } }, bind: 'kutu' },
  [{ name: 'object.add', params: addCube.params }],
);
const flatten = step(
  'yassilt',
  { type: 'scene', check: 'object.size', target: '@kutu', where: { z: { lt: 0.5 } } },
  [{ name: 'object.setSize', params: { object: '@kutu', size: [1, 1, 0.1] } }],
);
const raise = step(
  'kaldir',
  { type: 'scene', check: 'object.place', target: '@kutu', where: { bottom: { gt: 0.5 } } },
  [{ name: 'object.move', params: { objects: ['@kutu'], offset: [0, 0, 1] } }],
);

async function running(...steps: LessonStep[]): Promise<Bench> {
  const bench = await createBench([lessonOf(steps)]);
  await bench.tutorial.start('x');
  return bench;
}
/** The number of the step, or how the lesson stands. */
function at({ tutorial }: Bench): number | string {
  const now = tutorial.getSnapshot();
  return now.phase === 'running' ? now.index : now.phase;
}
const newest = (session: CoreSession) => session.objects().at(-1)?.id ?? NaN;
const resize = (object: number, z: number): Command => ({
  name: 'object.setSize',
  params: { object, size: [1, 1, z] },
});
const move = (id: number, x: number): Command => ({
  name: 'object.move',
  params: { objects: [id], offset: [x, 0, 0] },
});

describe('watching', () => {
  it('goes on when the user has done the step, however long the way was', async () => {
    const bench = await running(add, flatten, read);
    const { session, tutorial } = bench;
    const ball = { kind: 'sphere', radius: 1, segments: 8, rings: 4 } as const;
    session.execute({ name: 'object.add', params: { shape: ball, position } });
    expect(at(bench)).toBe(0);
    session.execute(addCube);
    expect(at(bench)).toBe(1);

    const box = newest(session);
    session.preview(resize(box, 0.1));
    expect(at(bench)).toBe(1);
    session.cancel();
    session.preview(resize(box, 0.2));
    session.commit();
    expect(at(bench)).toBe(2);
    // The button of a step that is done by hand does not skip it.
    expect(tutorial.getSnapshot()).toMatchObject({ step: { id: 'oku' } });
    tutorial.next();
    expect(at(bench)).toBe('completed');
  });

  it('keeps a finished step finished when the user undoes it', async () => {
    const bench = await running(add, flatten, read);
    bench.session.execute(addCube);
    bench.session.execute(resize(newest(bench.session), 0.1));
    bench.session.undo();
    expect(at(bench)).toBe(2);
  });

  it('does not wait for what is there already', async () => {
    const bench = await running(add, flatten, raise, read);
    bench.session.execute({ name: 'object.add', params: { shape: cube, position: [3, 0, 2] } });
    expect(at(bench)).toBe(1);
    bench.session.execute(resize(newest(bench.session), 0.1));
    expect(at(bench)).toBe(3);
  });

  it('remembers commands and movements, but not the state of the scene', async () => {
    const both: Condition = {
      type: 'all',
      of: [
        { type: 'ui', check: 'camera.turn', where: { angle: { gt: 0.5 } } },
        { type: 'command', name: 'object.move' },
        { type: 'scene', check: 'scene.selection', where: { count: { eq: 0 } } },
      ],
    };
    const bench = await running(step('hepsi', both), read);
    const { session, camera } = bench;
    const [first] = session.objects();
    const id = first?.id ?? NaN;
    const start = camera.getCamera();
    camera.setCamera({ ...start, yaw: 2 });
    camera.setCamera(start);
    session.execute({ name: 'selection.set', params: { objects: [id] } });
    session.execute(move(id, 1));
    expect(at(bench)).toBe(0);
    session.execute({ name: 'selection.set', params: { objects: [] } });
    expect(at(bench)).toBe(1);
  });

  it('accepts either way of `any`, and binds the object of the one that was taken', async () => {
    const either: Condition = {
      type: 'any',
      of: [
        { type: 'command', name: 'object.add', bind: 'kutu' },
        { type: 'command', name: 'object.duplicate', bind: 'kutu' },
      ],
    };
    const bench = await running(step('bir', either), flatten, read);
    const { session } = bench;
    const objects = session.objects().map(({ id }) => id);
    session.execute({
      name: 'object.duplicate',
      params: { objects, offset: position, linked: false },
    });
    expect(at(bench)).toBe(1);
    session.execute(resize(objects[0] ?? NaN, 0.1));
    expect(at(bench)).toBe(1);
    session.execute(resize(newest(session), 0.1));
    expect(at(bench)).toBe(2);
  });

  it('takes an object that the user makes again for the one that was deleted', async () => {
    const bench = await running(add, flatten, read);
    const { session, tutorial } = bench;
    session.execute(addCube);
    const lost = newest(session);
    session.execute({ name: 'object.delete', params: { objects: [lost] } });
    // Something else that is new is not it.
    const ball = { kind: 'sphere', radius: 1, segments: 8, rings: 4 } as const;
    session.execute({ name: 'object.add', params: { shape: ball, position } });
    expect(tutorial.getSnapshot()).toMatchObject({ index: 1, isStuck: true });
    session.execute(addCube);
    expect(tutorial.getSnapshot()).toMatchObject({ index: 1, isStuck: false });
    // While it is there, another one does not take its place.
    const again = newest(session);
    session.execute(addCube);
    session.execute(resize(newest(session), 0.1));
    expect(at(bench)).toBe(1);
    session.execute(resize(again, 0.1));
    expect(at(bench)).toBe(2);
  });

  it('knows an object again that was undone and made once more', async () => {
    const bench = await running(add, flatten, read);
    const { session, tutorial } = bench;
    session.execute(addCube);
    session.undo();
    expect(tutorial.getSnapshot()).toMatchObject({ isStuck: true });
    session.execute(addCube);
    expect(tutorial.getSnapshot()).toMatchObject({ index: 1, isStuck: false });
    session.execute(resize(newest(session), 0.1));
    expect(at(bench)).toBe(2);
  });

  describe('gives a name back to the object that had it before', () => {
    /** The cube that got the name was deleted, and another one has it now. */
    async function replaced(...steps: LessonStep[]) {
      const bench = await running(...steps);
      const { session, tutorial } = bench;
      session.execute(addCube);
      const first = newest(session);
      session.execute({ name: 'object.delete', params: { objects: [first] } });
      session.execute(addCube);
      expect(newest(session)).not.toBe(first);
      return { ...bench, bench, first, look: tutorial.getSnapshot };
    }

    it('when the step is restarted', async () => {
      const { bench, session, tutorial, first, look } = await replaced(add, flatten, read);
      expect(look()).toMatchObject({ index: 1, isStuck: false });
      expect(tutorial.restartStep()).toBe(true);
      expect([newest(session), look()]).toMatchObject([first, { index: 1, isStuck: false }]);
      expect(tutorial.doStep()).toBe(true);
      expect(at(bench)).toBe(2);
    });

    it('when the user undoes, also in a later step', async () => {
      const { bench, session, first, look } = await replaced(add, flatten, raise, read);
      const second = newest(session);
      session.execute(resize(second, 0.1));
      expect(at(bench)).toBe(2);
      for (let steps = 0; steps < 3; steps += 1) session.undo();
      expect([newest(session), look()]).toMatchObject([first, { index: 2, isStuck: false }]);
      // The core gives the number of the second one to something else now: that is not it.
      const ball = { kind: 'sphere', radius: 1, segments: 8, rings: 4 } as const;
      session.execute({ name: 'object.add', params: { shape: ball, position } });
      expect(newest(session)).toBe(second);
      session.execute({ name: 'object.delete', params: { objects: [first] } });
      expect(look()).toMatchObject({ index: 2, isStuck: true });
    });

    it('when the step that gives the name is not over yet', async () => {
      const both: Condition = {
        type: 'all',
        of: [add.complete, { type: 'command', name: 'object.move' }],
      };
      const { session, first, look } = await replaced(step('ekle-tasi', both), flatten, read);
      session.undo();
      session.undo();
      session.execute(move(first, 1));
      expect(look()).toMatchObject({ index: 1, isStuck: false });
    });
  });

  it('stops when another document is opened', async () => {
    const bench = await running(add, read);
    bench.session.begin();
    expect(at(bench)).toBe('idle');
  });
});

describe('the hint', () => {
  it('comes after a while without anything new for the step', async () => {
    const both: Condition = {
      type: 'all',
      of: [
        { type: 'command', name: 'object.add' },
        { type: 'command', name: 'object.move' },
      ],
    };
    const bench = await running(step('iki', both), read);
    const { tutorial, clock, session } = bench;
    const isShown = () => {
      tutorial.tick();
      const now = tutorial.getSnapshot();
      return now.phase === 'running' && now.hint;
    };
    clock.time = HINT_AFTER_MS - 1;
    expect(isShown()).toBe(false);
    session.execute(addCube);
    clock.time += HINT_AFTER_MS - 1;
    // Something that does not help with the step is no reason to wait longer.
    session.execute({ name: 'selection.set', params: { objects: [] } });
    expect(isShown()).toBe(false);
    clock.time += 1;
    expect(isShown()).toBe(true);
    session.execute(move(newest(session), 1));
    clock.time += HINT_AFTER_MS;
    // The next one is only read.
    expect([at(bench), isShown()]).toEqual([1, false]);
  });

  it('can be asked for', async () => {
    const { tutorial } = await running(add);
    tutorial.showHint();
    expect(tutorial.getSnapshot()).toMatchObject({ phase: 'running', hint: true });
  });
});

describe('restarting a step', () => {
  it('brings the scene of its beginning back, also something that was deleted', async () => {
    const bench = await running(add, flatten, read);
    const { session, tutorial } = bench;
    session.execute(addCube);
    const start = session.objects();
    session.execute(move(newest(session), 2));
    session.execute({ name: 'object.delete', params: { objects: [newest(session)] } });
    expect(tutorial.getSnapshot()).toMatchObject({ index: 1, isStuck: true });
    expect(tutorial.restartStep()).toBe(true);
    expect(session.objects()).toEqual(start);
    expect(tutorial.getSnapshot()).toMatchObject({ index: 1, isStuck: false });
  });

  it('notices when something is gone that only the way there needs', async () => {
    const twoThings = step(
      'yan-yana',
      { type: 'scene', check: 'object.place', target: '@start', where: { x: { gt: 1 } } },
      [
        { name: 'object.move', params: { objects: ['@kutu'], offset: [1, 0, 0] } },
        { name: 'object.move', params: { objects: ['@last'], offset: [1, 0, 0] } },
      ],
    );
    const { session, tutorial } = await running(add, twoThings, read);
    session.execute(addCube);
    expect(tutorial.getSnapshot()).toMatchObject({ index: 1, isStuck: false });
    session.execute({ name: 'object.delete', params: { objects: [newest(session)] } });
    expect(tutorial.getSnapshot()).toMatchObject({ index: 1, isStuck: true });
  });

  it('goes forward when the user has undone the step before', async () => {
    const bench = await running(add, flatten, read);
    const { session, tutorial } = bench;
    session.execute(addCube);
    const start = session.objects();
    session.undo();
    expect(tutorial.restartStep()).toBe(true);
    expect(session.objects()).toEqual(start);
  });

  it('refuses, and changes nothing, when the history went another way', async () => {
    const bench = await running(add, flatten, read);
    const { session, tutorial } = bench;
    session.execute(addCube);
    session.undo();
    session.execute(move(newest(session), 7));
    session.execute(move(newest(session), 1));
    const now = session.objects();
    expect(tutorial.restartStep()).toBe(false);
    expect(session.objects()).toEqual(now);
    expect(session.steps()).toEqual({ done: ['object.move', 'object.move'], undone: [] });
  });

  it('brings back what was selected, which the history does not keep', async () => {
    const choose = step('sec', {
      ...{ type: 'scene', check: 'edit.selection', target: '@start' },
      where: { count: { eq: 1 }, up: { gt: 0.9 } },
    });
    const pull = step('cek', { type: 'command', name: 'mesh.extrude' });
    const bench = await running(choose, pull, read);
    const { session, tutorial } = bench;
    const [first] = session.objects();
    session.execute({ name: 'edit.start', params: { object: first?.id ?? NaN, kind: 'faces' } });
    session.execute({ name: 'edit.select', params: { elements: { faces: [1] } } });
    expect(at(bench)).toBe(1);
    const start = session.editInfo();
    session.execute({ name: 'edit.select', params: { elements: { faces: [2, 3] } } });
    session.execute({ name: 'edit.selectKind', params: { kind: 'points' } });
    expect(tutorial.restartStep()).toBe(true);
    expect(session.editInfo()).toEqual(start);
    expect(at(bench)).toBe(1);
  });
});

describe('do it for me', () => {
  it('begins from the start of the step and ends exactly there', async () => {
    const twice = step('iki-kez', { type: 'command', name: 'object.move' }, [
      { name: 'object.move', params: { objects: ['@start'], offset: [1, 0, 0] } },
      { name: 'object.move', params: { objects: ['@start'], offset: [1, 0, 0] } },
    ]);
    const bench = await running(twice, twice, read);
    const { session, tutorial } = bench;
    const x = () => session.objects()[0]?.transform.position[0];
    session.execute(addCube);
    expect(tutorial.doStep()).toBe(true);
    // Its second command does not count for the next step, which would accept it as well.
    expect([at(bench), x(), session.objects().length]).toEqual([1, 2, 1]);
  });

  it('works even when the object was deleted', async () => {
    const bench = await running(add, flatten, read);
    const { session, tutorial } = bench;
    session.execute(addCube);
    session.execute({ name: 'object.delete', params: { objects: [newest(session)] } });
    expect(tutorial.doStep()).toBe(true);
    expect([at(bench), session.objects().at(-1)?.size[2]]).toEqual([2, expect.closeTo(0.1)]);
  });

  it('gives up without a trace when an object cannot be brought back, and can build anew', async () => {
    const bench = await running(add, flatten, read);
    const { session, tutorial } = bench;
    session.execute(addCube);
    session.undo();
    // From here no redo leads to the cube again.
    const [first] = session.objects();
    session.execute(move(first?.id ?? NaN, 7));
    expect(tutorial.getSnapshot()).toMatchObject({ index: 1, isStuck: true });
    const before = session.objects();
    expect([tutorial.restartStep(), tutorial.doStep()]).toEqual([false, false]);
    expect([at(bench), session.objects()]).toEqual([1, before]);

    expect(await tutorial.start('x', 'whereLeft')).toBe(true);
    expect(tutorial.getSnapshot()).toMatchObject({ index: 1, isStuck: false });
    expect([tutorial.doStep(), at(bench), session.objects().length]).toEqual([true, 2, 2]);
  });

  it('waits for a view that glides', async () => {
    const turn = step('don', { type: 'ui', check: 'camera.side', where: { side: { eq: 'top' } } }, [
      { ui: 'camera.side', params: { side: 'top' } },
    ]);
    const bench = await running(turn, read);
    const { camera, tutorial } = bench;
    const glide = vi.spyOn(camera, 'viewFrom').mockImplementation(() => undefined);
    expect([tutorial.doStep(), at(bench)]).toEqual([true, 0]);
    expect(glide).toHaveBeenCalledWith('top');
    camera.setCamera({ ...camera.getCamera(), pitch: Math.PI / 2 });
    expect(at(bench)).toBe(1);
  });

  it('says when the core refuses, and leaves the lesson where it is', async () => {
    const wrong = step('olmaz', { type: 'command', name: 'mesh.extrude' }, [
      { name: 'mesh.extrude', params: { distance: 1 } },
    ]);
    const bench = await running(wrong, read);
    expect(() => bench.tutorial.doStep()).toThrow();
    expect(at(bench)).toBe(0);
    bench.session.execute(addCube);
    expect(at(bench)).toBe(0);
  });
});

describe('leaving a step out', () => {
  it('changes nothing, unless later steps need the object', async () => {
    const bench = await running(add, flatten, raise, read);
    const { session, tutorial } = bench;
    tutorial.skip();
    expect([at(bench), session.objects().length]).toEqual([1, 2]);
    tutorial.skip();
    expect([at(bench), session.objects().at(-1)?.size[2]]).toEqual([2, 1]);
  });

  it('is made up for when a later step cannot do without', async () => {
    const enter = step(
      'duzenle',
      { type: 'scene', check: 'edit.mode', target: '@start', where: { editing: { eq: true } } },
      [{ name: 'edit.start', params: { object: '@start', kind: 'faces' } }],
    );
    const pull = step('cek', { type: 'command', name: 'mesh.extrude' }, [
      { name: 'edit.select', params: { elements: { faces: [{ face: 'top', of: '@start' }] } } },
      { name: 'mesh.extrude', params: { distance: 0.5 } },
    ]);
    const bench = await running(enter, pull, read);
    bench.tutorial.skip();
    expect([at(bench), bench.session.editInfo()]).toEqual([1, null]);
    expect(bench.tutorial.doStep()).toBe(true);
    expect([at(bench), bench.session.editInfo()?.faces]).toEqual([2, 10]);
  });
});

describe('progress', () => {
  const lesson = lessonOf([add, flatten, raise, read]);

  it('is found again another day, with the scene of that step', async () => {
    const first = await createBench([lesson]);
    await first.tutorial.start('x');
    first.session.execute(addCube);
    first.tutorial.doStep();
    first.tutorial.stop();
    expect(at(first)).toBe('idle');

    const second = await createBench([lesson], first.saved.at(-1) ?? null);
    expect(await second.tutorial.start('x', 'whereLeft')).toBe(true);
    expect(at(second)).toBe(2);
    expect(second.session.objects().at(-1)?.size[2]).toBeCloseTo(0.1);
    expect(second.tutorial.doStep()).toBe(true);
    second.tutorial.next();
    expect(second.tutorial.getSnapshot()).toMatchObject({
      ...{ phase: 'completed', progress: { completed: ['x'], current: null } },
    });
  });

  it('begins again when the lesson was changed in the meantime', async () => {
    const saved = JSON.stringify({ current: { lesson: 'x', version: 1, step: 'kaldir' } });
    const bench = await createBench([lessonOf(lesson.steps, 2)], saved);
    await bench.tutorial.start('x', 'whereLeft');
    expect(at(bench)).toBe(0);
  });
});

it('shows what things are made of when a step says so, also on the way back into a lesson', async () => {
  const shiny = step('parlat', { type: 'command', name: 'object.add' }, [
    { name: 'object.add', params: { shape: { kind: 'cube', size: 1 }, position: [3, 0, 0] } },
    { ui: 'view.materials', params: {} },
  ]);
  const bench = await running(shiny, read);
  expect(bench.materialsShown.times).toBe(0);
  expect(bench.tutorial.doStep()).toBe(true);
  expect(bench.materialsShown.times).toBe(1);
  // Metal that was given yesterday would look like paint today.
  const later = await createBench([lessonOf([shiny, read])], bench.saved.at(-1));
  await later.tutorial.start('x', 'whereLeft');
  expect(later.materialsShown.times).toBe(1);
});

it('begins with a look from which the top of things can be seen', async () => {
  const bench = await createBench([lessonOf([add])]);
  bench.camera.viewFrom('front');
  await bench.tutorial.start('x');
  expect(bench.camera.getCamera().pitch).toBeGreaterThan(0.3);
});

describe('a lesson about printing', () => {
  const check = step(
    'denetle',
    { type: 'ui', check: 'print.verdict', where: { verdict: { in: ['ready', 'look'] } } },
    [{ ui: 'print.check', params: {} }],
  );
  async function forPrinting(...steps: LessonStep[]): Promise<Bench> {
    const bench = await createBench([{ ...lessonOf(steps), forPrinting: true }]);
    await bench.tutorial.start('x');
    return bench;
  }

  it('begins with a small cube, and as close to it as other lessons are to theirs', async () => {
    const [small, large] = [await forPrinting(add), await running(add)];
    const [cube] = small.session.objects();
    expect(cube?.size.map((length) => length.toFixed(3))).toEqual(['0.050', '0.050', '0.050']);
    const [near, far] = [small, large].map(({ camera }) => camera.getCamera());
    expect(near?.distance).toBeCloseTo((far?.distance ?? 0) * 0.05);
    expect([near?.yaw, near?.pitch]).toEqual([far?.yaw, far?.pitch]);
  });

  it('hears what the check says as soon as the user opens it, or lets it be opened', async () => {
    const byHand = await forPrinting(check, read);
    expect(at(byHand)).toBe(0);
    byHand.print.open();
    expect(at(byHand)).toBe(1);
    const byItself = await forPrinting(check, read);
    expect(byItself.tutorial.doStep()).toBe(true);
    expect(at(byItself)).toBe(1);
  });
});

it('does not begin when the user keeps the open document', async () => {
  const { session } = await createBench([]);
  const before = session.objects();
  const tutorial = createTutorial({
    ...{ session, lessons: [lessonOf([add])], progress: null, print: fakePrint(session) },
    ...{ saveProgress: () => undefined, showMaterials: () => undefined },
    openScene: () => Promise.resolve(false),
    now: () => 0,
  });
  expect([await tutorial.start('x'), await tutorial.start('unknown')]).toEqual([false, false]);
  expect(tutorial.getSnapshot().phase).toBe('idle');
  expect(session.objects()).toEqual(before);
});

it('tells listeners only when there is something new', async () => {
  const { session, tutorial, camera } = await running(add, read);
  const listener = vi.fn();
  tutorial.subscribe(listener);
  const before = tutorial.getSnapshot();
  camera.setCamera({ ...camera.getCamera(), yaw: 1 });
  session.execute({ name: 'selection.set', params: { objects: [] } });
  tutorial.tick();
  expect(listener).not.toHaveBeenCalled();
  expect(tutorial.getSnapshot()).toBe(before);
  session.execute(addCube);
  expect(listener).toHaveBeenCalledTimes(1);
  tutorial.dispose();
  session.execute(addCube);
  expect(listener).toHaveBeenCalledTimes(1);
});

it('points from an object to a place, and turns to several objects', async () => {
  const seen = {
    ...step('bak', { type: 'command', name: 'object.move' }),
    viewport: {
      focus: ['@start', '@kutu'],
      arrow: { from: { in: '@kutu', at: [0.5, 0.5] }, direction: { in: '@start', at: [0.5, 0.5] } },
    },
  } satisfies LessonStep;
  const { session, tutorial } = await running(add, seen, read);
  const [first] = session.objects();
  session.execute(addCube);
  expect(tutorial.viewportHints()).toMatchObject({
    focus: [first?.id, newest(session)],
    arrow: { from: [3, 0, 0], direction: [-3, 0, 0] },
  });
  // What is gone cannot be looked at, and an arrow without any length points nowhere.
  session.execute({ name: 'object.delete', params: { objects: [newest(session)] } });
  expect(tutorial.viewportHints()).toMatchObject({ focus: [first?.id], arrow: null });
});

it('gives the hints of the 3D view as places and numbers', async () => {
  const lesson = rawLessons.get('02-masa') as Lesson;
  const bench = await createBench([lesson]);
  const { session, tutorial } = bench;
  await tutorial.start('02-masa');
  const [top] = session.objects();
  expect(tutorial.viewportHints()).toEqual({
    focus: top?.id,
    ghost: null,
    arrow: null,
    pick: null,
  });
  while (at(bench) !== 7) tutorial.doStep();
  const hints = tutorial.viewportHints();
  expect(hints?.ghost).toMatchObject({ object: newest(session) });
  // The table is 1.4 m by 1 m, the corner 7 % away from its edges.
  expect(hints?.ghost?.position.map((value) => Number(value.toFixed(3)))).toEqual([
    -0.602, -0.43, 0,
  ]);
});

describe('a challenge', () => {
  const flat: SceneCondition = {
    ...{ type: 'scene', check: 'object.size', target: '@tabla' },
    where: { z: { lt: 0.5 } },
  };
  const high: SceneCondition = {
    ...{ type: 'scene', check: 'object.place', target: '@tabla' },
    where: { bottom: { gt: 0.5 } },
  };
  const part = (id: string, of: SceneCondition[], auto: LessonStep['auto']) => ({
    ...step(id, { type: 'some', as: 'tabla', of }, auto),
    hint: text,
  });
  const alone: Lesson = {
    ...lessonOf([
      part(
        'yassi',
        [flat],
        [{ name: 'object.setSize', params: { object: '@start', size: [1, 1, 0.1] } }],
      ),
      part(
        'yuksek',
        [flat, high],
        [{ name: 'object.move', params: { objects: ['@start'], offset: [0, 0, 2] } }],
      ),
    ]),
    ...{ id: 'tek-basina', kind: 'challenge' },
  };
  async function challenged(progress: string | null = null): Promise<Bench> {
    const bench = await createBench([lessonOf([add, flatten, read]), alone], progress);
    await bench.tutorial.start('tek-basina');
    return bench;
  }

  it('shows what is there now, in any order, and ends when all of it is', async () => {
    const bench = await challenged();
    const { session, tutorial, clock } = bench;
    expect(tutorial.getSnapshot()).toMatchObject({ parts: [false, false], targets: [] });
    const [first] = session.objects();
    expect(tutorial.viewportHints()).toEqual({
      ...{ focus: [first?.id], ghost: null, arrow: null, pick: null, room: 1 },
    });
    session.execute(addCube);
    const box = newest(session);
    session.execute(resize(box, 0.1));
    expect(tutorial.getSnapshot()).toMatchObject({ parts: [true, false], index: 1 });
    session.undo();
    expect(tutorial.getSnapshot()).toMatchObject({ parts: [false, false], index: 0 });
    // It never helps on its own.
    clock.time += 100 * HINT_AFTER_MS;
    tutorial.tick();
    expect(tutorial.getSnapshot()).toMatchObject({ hint: false });
    tutorial.showHint();
    expect(tutorial.getSnapshot()).toMatchObject({ hint: true, step: { id: 'yassi' } });
    // Two objects that each do half of it are not one that does both.
    const offset: [number, number, number] = [0, 0, 2];
    session.execute({ name: 'object.move', params: { objects: [box], offset } });
    session.execute(resize(session.objects()[0]?.id ?? NaN, 0.1));
    expect(tutorial.getSnapshot()).toMatchObject({ parts: [true, false], hint: false });
    session.execute(resize(box, 0.1));
    expect(at(bench)).toBe('completed');
  });

  it('shows an example beside what the user has made', async () => {
    const bench = await challenged();
    bench.session.execute(addCube);
    expect(bench.tutorial.doStep()).toBe(true);
    expect(at(bench)).toBe('completed');
    expect(bench.session.objects()).toHaveLength(2);
  });

  it('leaves the work of the user alone when the example cannot stand beside it', async () => {
    const bench = await challenged();
    const { session, tutorial } = bench;
    const [first] = session.objects();
    session.execute(addCube);
    const own = newest(session);
    session.execute(resize(own, 0.1));
    session.execute({ name: 'object.delete', params: { objects: [first?.id ?? NaN] } });
    session.execute({ name: 'selection.set', params: { objects: [own] } });
    const [before, steps] = [session.objects(), session.steps()];
    expect(tutorial.doStep()).toBe(false);
    expect([session.objects(), session.steps()]).toEqual([before, steps]);
    expect(tutorial.getSnapshot()).toMatchObject({ phase: 'running', parts: [true, false] });
    // Whoever wants the example goes back, and knows it.
    expect([tutorial.restartStep(), tutorial.doStep(), at(bench)]).toEqual([
      ...[true, true, 'completed'],
    ]);
  });

  it('takes a half example away again', async () => {
    const [first] = alone.steps;
    if (!first) throw new Error('no steps');
    const move: LessonStep['auto'] = [
      { name: 'object.add', params: addCube.params },
      ...(alone.steps[1]?.auto ?? []),
    ];
    const lesson = { ...alone, steps: [{ ...first, auto: move }] };
    const { session, tutorial } = await createBench([lesson]);
    await tutorial.start('tek-basina');
    session.execute(addCube);
    const own = newest(session);
    const [table] = session.objects();
    session.execute({ name: 'object.delete', params: { objects: [table?.id ?? NaN] } });
    expect(tutorial.doStep()).toBe(false);
    expect(session.objects().map(({ id }) => id)).toEqual([own]);
  });

  it('starts over as a whole, and nothing of it can be left out', async () => {
    const bench = await challenged();
    const { session, tutorial } = bench;
    session.execute(addCube);
    session.execute(resize(newest(session), 0.1));
    tutorial.skip();
    expect(tutorial.getSnapshot()).toMatchObject({ parts: [true, false] });
    expect(tutorial.restartStep()).toBe(true);
    expect(session.objects()).toHaveLength(1);
    expect(tutorial.getSnapshot()).toMatchObject({ parts: [false, false] });
  });

  it('leaves the lesson alone that was left half way', async () => {
    const current = { lesson: 'x', version: 1, step: 'yassilt' };
    const bench = await challenged(JSON.stringify({ completed: [], current }));
    expect(bench.tutorial.getSnapshot()).toMatchObject({ progress: { current } });
    bench.tutorial.doStep();
    expect(JSON.parse(bench.saved.at(-1) ?? '')).toMatchObject({
      ...{ completed: ['tek-basina'], current },
    });
  });
});
