import { beforeAll, describe, expect, it } from 'vitest';
import {
  createSession,
  type Command,
  type CoreSession,
  type LookChange,
  type ObjectInfo,
} from '../../session';
import commandSource from '../../session/generated/Command.ts?raw';
import { changeOf, readyMaterials } from '../../ui/color/readyMaterials';
import { initI18n } from '../../ui/i18n';
import en from '../../ui/i18n/locales/en.json';
import tr from '../../ui/i18n/locales/tr.json';
import { tools } from '../../ui/tools/registry';
import { rawLessons } from '../lessons';
import { faceOf } from '../refs';
import { isTarget } from '../targets';
import { createBench, loadCore } from '../testing';
import type { Lesson, LessonStep } from '../types';
import { lessonProblems } from '../validate';
import { draftLesson, isNewScene, serializeDraft, type Draft } from './draft';
import { createRecorder, type Recorder } from './log';

beforeAll(async () => {
  loadCore();
  await initI18n('tr');
});

function textsOf(value: unknown): string[] {
  if (typeof value === 'string') return [value];
  return typeof value === 'object' && value !== null ? Object.values(value).flatMap(textsOf) : [];
}
const known = {
  commands: new Set(
    [...commandSource.matchAll(/"name": "([\w.]+)"/g)].map(([, name]) => name ?? ''),
  ),
  targets: (id: string) => isTarget(id, tools),
  names: { tr: new Set(textsOf(tr)), en: new Set(textsOf(en)) },
};

function draftOf(recorder: Recorder): Draft {
  const { recording } = recorder.getSnapshot();
  if (!recording) throw new Error('nothing was recorded');
  return draftLesson(recording);
}
const problemsOf = ({ lesson }: Draft) => lessonProblems(lesson, { ...known, isDraft: true });

/** Presses "do it for me" in every step, like a user who only wants to see the end. */
async function play(lesson: Lesson): Promise<CoreSession> {
  // What an author saves and the program reads again.
  const read = JSON.parse(serializeDraft({ lesson, names: [] })) as Lesson;
  const { tutorial, session } = await createBench([read]);
  await tutorial.start(read.id);
  for (const [index, step] of read.steps.entries()) {
    const now = tutorial.getSnapshot();
    if (now.phase !== 'running') throw new Error(`over before step ${step.id}`);
    expect([now.index, step.id, now.isStuck]).toEqual([index, step.id, false]);
    for (const hint of Object.keys(step.viewport ?? {})) {
      expect([step.id, tutorial.viewportHints()?.[hint as 'ghost']]).not.toContain(null);
    }
    expect([step.id, tutorial.doStep()]).toEqual([step.id, true]);
  }
  expect(tutorial.getSnapshot().phase).toBe('completed');
  return session;
}

const looks = (objects: readonly ObjectInfo[]) =>
  objects.map(({ size, boundsMin, faceCount, visible, degrees }) => [
    ...[...size, ...boundsMin, ...degrees].map((value) => expect.closeTo(value, 3) as number),
    ...[faceCount, visible],
  ]);
const looksOf = (objects: readonly ObjectInfo[]) =>
  objects.map(({ size, boundsMin, faceCount, visible, degrees }) => [
    ...[...size, ...boundsMin, ...degrees, faceCount, visible],
  ]);

interface Desk {
  session: CoreSession;
  recorder: Recorder;
  run: (...commands: Command[]) => void;
  /** Several previews and a commit, as the 3D view does it. */
  drag: (tool: string, ...commands: Command[]) => void;
  /** Checks the draft, plays it, and compares what comes out with what the author has made. */
  finish: () => Promise<LessonStep[]>;
}

async function openDesk(): Promise<Desk> {
  const session = await createSession();
  let tool = 'select';
  const recorder = createRecorder(session, () => tool);
  recorder.start();
  return {
    ...{ session, recorder },
    run(...commands) {
      commands.forEach((command) => session.execute(command));
    },
    drag(next, ...commands) {
      tool = next;
      commands.forEach((command) => session.preview(command));
      session.commit();
    },
    async finish() {
      const draft = draftOf(recorder);
      expect(problemsOf(draft).filter((problem) => !problem.startsWith('steps:'))).toEqual([]);
      const played = await play(draft.lesson);
      expect(looksOf(played.objects())).toEqual(looks(session.objects()));
      return draft.lesson.steps;
    },
  };
}

const cylinder = { kind: 'cylinder', radius: 0.5, height: 1, segments: 32 } as const;
const firstOf = (session: CoreSession) => session.objects()[0]?.id ?? NaN;
const lastOf = (session: CoreSession) => session.objects().at(-1)?.id ?? NaN;
const move = (object: number, x: number, z = 0): Command => ({
  ...{ name: 'object.move', params: { objects: [object], offset: [x, 0, z] } },
});
const select = (...objects: number[]): Command => ({ name: 'selection.set', params: { objects } });

describe('a lesson that was recorded while another one was played', () => {
  it('has the same table in the end, in fewer steps than there were commands', async () => {
    const table = rawLessons.get('02-masa') as Lesson;
    const { session, tutorial } = await createBench([table]);
    const recorder = createRecorder(session, () => 'move');
    recorder.start();
    // It opens a new document, and the recording begins again with that.
    session.execute(move(firstOf(session), 5));
    await tutorial.start(table.id);
    expect(recorder.getSnapshot().recording?.entries).toEqual([]);
    for (const step of table.steps) {
      if (step.complete.type === 'manual') tutorial.next();
      else expect(tutorial.doStep()).toBe(true);
    }

    const draft = draftOf(recorder);
    expect(problemsOf(draft)).toEqual([]);
    expect(draft.lesson).toMatchObject({ kind: 'guided', level: 'basic' });
    expect(draft.lesson).not.toHaveProperty('startScene');
    expect(draft.lesson.steps.map(({ id }) => id)).toEqual([
      ...['olcu-degistirme', 'yer-degistirme', 'silindir', 'olcu-degistirme-2'],
      ...['yer-degistirme-2', 'cogalt', 'yer-degistirme-3', 'cogalt-2', 'yer-degistirme-4'],
      ...['cogalt-3', 'yer-degistirme-5'],
    ]);
    const [flatten, raise, add, thin, place, duplicate] = draft.lesson.steps;
    // Twice made longer and thinner, one step.
    expect(flatten).toMatchObject({
      highlight: ['viewport.canvas', 'object.size.z', 'object.size.x'],
      complete: { type: 'scene', check: 'object.size', target: '@start' },
      auto: [
        { name: 'selection.set', params: { objects: ['@start'] } },
        { name: 'object.setSize', params: { object: '@start', size: [1.4, 1, 0.05] } },
      ],
    });
    expect(raise?.complete).toMatchObject({
      check: 'object.place',
      where: { bottom: { between: [0.595, 0.805] } },
    });
    expect(add?.complete).toMatchObject({
      ...{ type: 'command', name: 'object.add', bind: 'silindir' },
      where: { 'shape.kind': { eq: 'cylinder' } },
    });
    // The leg ends where the table begins.
    expect(thin?.complete).toMatchObject({
      type: 'all',
      of: [
        { check: 'object.size', target: '@silindir' },
        { check: 'object.gap', target: '@start', other: '@silindir' },
      ],
    });
    expect(place).toMatchObject({
      complete: { check: 'object.support', target: '@start', where: { corners: { gt: 0 } } },
      auto: [{ params: { object: '@silindir', position: { in: '@start', at: [0.07, 0.07] } } }],
    });
    expect(duplicate?.complete).toMatchObject({ name: 'object.duplicate', bind: 'silindir-2' });
    // Any of the legs may be copied.
    expect(JSON.stringify(draft.lesson.steps[7]?.complete)).toContain('"@silindir","@silindir-2"');

    const played = await play(draft.lesson);
    expect(looksOf(played.objects())).toEqual(looks(session.objects()));
    expect(played.objects()).toHaveLength(5);
  });

  it('leaves its texts to the author, and says so until they are written', async () => {
    const { session, recorder, run } = await openDesk();
    run(move(firstOf(session), 2));
    const draft = draftOf(recorder);
    expect(draft.lesson.steps[0]?.text).toEqual({
      ...{ tr: 'YAZILACAK: **Taşı**', en: 'TO WRITE: **Move**' },
    });
    expect(problemsOf(draft)).toEqual([]);
    const left = lessonProblems(draft.lesson, known);
    // Title, summary, text and hint, in two languages.
    expect(left).toHaveLength(8);
    expect(left.every((problem) => problem.includes('yazılmamış'))).toBe(true);
    for (const lesson of rawLessons.values()) expect(lessonProblems(lesson, known)).toEqual([]);
  });
});

describe('one step for what belongs together', () => {
  it('several drags of one object, also with a click in between', async () => {
    const { session, drag, run, finish } = await openDesk();
    const cube = firstOf(session);
    drag('move', move(cube, 1), move(cube, 1.5));
    run(select(), select(cube));
    drag('move', move(cube, 0, 1));
    const steps = await finish();
    expect(steps).toHaveLength(1);
    expect(steps[0]).toMatchObject({
      highlight: ['tool.move', 'viewport.canvas'],
      viewport: { ghost: { of: '@start', position: [1.5, 0, 1] } },
      auto: [{ name: 'object.setPosition', params: { object: '@start', position: [1.5, 0, 1] } }],
    });
  });

  it('but not another object, another tool or a drag back to the start', async () => {
    const { session, run, drag, finish } = await openDesk();
    const cube = firstOf(session);
    run({ name: 'object.add', params: { shape: cylinder, position: [3, 0, 0] } });
    const other = lastOf(session);
    run(move(cube, 1), move(other, 1), move(cube, 1));
    drag('rotate', {
      name: 'object.rotate',
      params: { objects: [cube], axis: [0, 0, 1], angle: Math.PI / 2, pivot: [2, 0, 0] },
    });
    run(move(other, 1), move(other, -1));
    const steps = await finish();
    expect(steps.map(({ id }) => id)).toEqual(['silindir', 'tasi', 'tasi-2', 'tasi-3', 'dondur']);
    expect(steps[4]).toMatchObject({
      complete: {
        check: 'object.turn',
        target: '@start',
        where: { angle: { between: [1.1, 2.04] } },
      },
      auto: [{ name: 'object.setRotation', params: { degrees: [0, 0, 90] } }],
    });
  });

  it('several objects at once keep their command', async () => {
    const { session, run, finish } = await openDesk();
    run({ name: 'object.add', params: { shape: cylinder, position: [3, 0, 0] } });
    const objects = [firstOf(session), lastOf(session)];
    run(select(...objects));
    run({ name: 'object.move', params: { objects, offset: [0, 1, 0] } });
    run({ name: 'object.move', params: { objects, offset: [0, 1, 0] } });
    const [, moving] = await finish();
    expect(moving).toMatchObject({
      complete: { type: 'all', of: [{ target: '@start' }, { target: '@silindir' }] },
      auto: [
        { params: { objects: ['@start', '@silindir'] } },
        { name: 'object.move', params: { objects: ['@start', '@silindir'], offset: [0, 2, 0] } },
      ],
    });
  });
});

describe('what was taken back', () => {
  it('disappears, and comes again with redo', async () => {
    const { session, recorder, run } = await openDesk();
    const cube = firstOf(session);
    const names = () => draftOf(recorder).lesson.steps.map(({ id }) => id);
    run(move(cube, 1), { name: 'object.add', params: { shape: cylinder, position: [3, 0, 0] } });
    run({ name: 'object.setSmooth', params: { objects: [cube], smooth: true } });
    const all = names();
    expect(all).toEqual(['tasi', 'silindir', 'puruzsuz']);
    session.undo();
    expect(names()).toEqual(all.slice(0, 2));
    session.undo();
    expect(names()).toEqual(all.slice(0, 1));
    // Clicking around does not take away what can be redone.
    run(select(cube), select());
    session.walk(2);
    expect(names()).toEqual(all);
    session.walk(-3);
    run({ name: 'object.rename', params: { object: cube, text: 'Kutu' } });
    expect(names()).toEqual(['tasi', 'ad-ver']);
    expect(session.redo()).toBe(false);
  });

  it('counts with its last values when it was adjusted', async () => {
    const { session, run, finish } = await openDesk();
    const cube = firstOf(session);
    run(move(cube, 1));
    session.adjustLast(move(cube, 3));
    const steps = await finish();
    expect(steps).toHaveLength(1);
    expect(steps[0]?.auto).toEqual([
      { name: 'object.setPosition', params: { object: '@start', position: [3, 0, 0] } },
    ]);
  });

  it('begins again when it goes back to before the recording', async () => {
    const session = await createSession();
    const cube = firstOf(session);
    session.execute(move(cube, 1));
    const recorder = createRecorder(session, () => 'move');
    recorder.start();
    expect(isNewScene(recorder.getSnapshot().recording!.start)).toBe(false);
    expect(draftOf(recorder).lesson.startScene).toBe('start.polyfinch');
    session.execute(move(cube, 1));
    session.walk(-2);
    const { recording } = recorder.getSnapshot();
    expect(recording?.entries).toEqual([]);
    expect(isNewScene(recording!.start)).toBe(true);
    session.redo();
    expect(isNewScene(recorder.getSnapshot().recording!.start)).toBe(false);

    recorder.stop();
    session.execute(move(cube, 1));
    expect(recorder.getSnapshot()).toMatchObject({ isOn: false, recording: { entries: [] } });
    recorder.clear();
    expect(recorder.getSnapshot().recording).toBeNull();
    recorder.dispose();
  });
});

describe('editing the parts of an object', () => {
  it('makes a cup like the lesson does', async () => {
    const { session, run, drag, finish } = await openDesk();
    run({ name: 'object.delete', params: { objects: [firstOf(session)] } });
    run({ name: 'object.add', params: { shape: cylinder, position: [0, 0, 0] } });
    const cup = lastOf(session);
    run({ name: 'object.rename', params: { object: cup, text: 'Bardak' } });
    run({ name: 'edit.start', params: { object: cup, kind: 'points' } });
    const [object] = session.objects();
    const top = object && faceOf(session, { face: 'top' }, object);
    run({ name: 'edit.selectKind', params: { kind: 'faces' } });
    run({ name: 'edit.select', params: { elements: { faces: [0] } } });
    run({ name: 'edit.select', params: { elements: { faces: [top ?? NaN] } } });
    drag('inset', { name: 'mesh.inset', params: { thickness: 0.08 } });
    drag('extrude', { name: 'mesh.extrude', params: { distance: -0.5 } });
    drag('extrude', { name: 'mesh.extrude', params: { distance: -0.4 } });
    run({ name: 'edit.stop', params: {} });
    run({ name: 'object.setSmooth', params: { objects: [cup], smooth: true } });

    const steps = await finish();
    expect(steps.map(({ id }) => id)).toEqual([
      ...[
        'sil',
        'silindir',
        'ad-ver',
        'duzenle',
        'parca-secimi',
        'ice-yuz',
        'disa-cek',
        'disa-cek-2',
      ],
      ...['nesne', 'puruzsuz'],
    ]);
    const [remove, add, , start, pick, inset, pull] = steps;
    expect(remove?.complete).toMatchObject({ check: 'object.exists', target: '@start' });
    // Named after what the author called it.
    expect(add?.complete).toMatchObject({ bind: 'bardak' });
    expect(start).toMatchObject({
      highlight: ['mode.edit'],
      complete: { check: 'edit.mode', target: '@bardak' },
    });
    const face = { face: 'top', of: '@bardak' };
    expect(pick).toMatchObject({
      highlight: ['tool.editFaces', 'viewport.canvas'],
      viewport: { pick: face },
      complete: { check: 'edit.selection', where: { count: { eq: 1 } } },
      auto: [{ name: 'edit.selectKind' }, { params: { elements: { faces: [face] } } }],
    });
    expect(inset).toMatchObject({
      highlight: ['tool.inset', 'viewport.canvas'],
      complete: { check: 'edit.selection', target: '@bardak' },
      auto: [{ name: 'edit.selectKind' }, { name: 'edit.select' }, { name: 'mesh.inset' }],
    });
    expect(pull?.complete).toMatchObject({ check: 'edit.selection' });
  });

  it('keeps several clicks that add up', async () => {
    const { session, run, finish } = await openDesk();
    run({ name: 'edit.start', params: { object: firstOf(session), kind: 'edges' } });
    run({ name: 'edit.select', params: { elements: { edges: [[0, 1]] } } });
    run({ name: 'edit.selectBy', params: { by: 'loop' } });
    run({ name: 'mesh.move', params: { offset: [0, 0, 0.2] } });
    run({ name: 'mesh.move', params: { offset: [0, 0, 0.1] } });
    const [, , moving] = await finish();
    // Numbers of edges only count until the shape changes, so they are not chosen again.
    expect(moving?.auto).toEqual([{ name: 'mesh.move', params: { offset: [0, 0, 0.3] } }]);
  });
});

it('finds a button for whatever has one, and only what is on the screen', async () => {
  const { session, recorder, run } = await openDesk();
  const cube = firstOf(session);
  run({ name: 'object.duplicate', params: { objects: [cube], offset: [2, 0, 0], linked: true } });
  const copy = lastOf(session);
  run(
    { name: 'group.create', params: { objects: [cube, copy], text: 'Çift' } },
    { name: 'group.dissolve', params: { objects: [cube, copy] } },
    { name: 'object.attach', params: { objects: [copy], to: cube } },
    move(cube, 1),
    { name: 'object.detach', params: { objects: [copy] } },
    { name: 'object.setOrigin', params: { objects: [copy], at: 'center' } },
    { name: 'object.setVisible', params: { objects: [copy], visible: false } },
    { name: 'object.setVisible', params: { objects: [copy], visible: true } },
    { name: 'object.join', params: { objects: [cube, copy], into: cube } },
  );
  const { lesson } = draftOf(recorder);
  expect(lesson.steps.map(({ highlight }) => highlight?.at(-1))).toEqual([
    ...['tool.duplicate', 'tool.group', 'tool.ungroup', 'tool.attach', 'tool.move', 'tool.detach'],
    ...['tool.originToCenter', 'tool.hide', 'tool.showHidden', 'tool.join'],
  ]);
  expect(lesson.level).toBe('advanced');
  expect(problemsOf({ lesson, names: [] })).toEqual([]);
  const played = await play(lesson);
  expect(looksOf(played.objects())).toEqual(looks(session.objects()));
});

it('calls the objects of a prepared scene by their name, or by their place in it', async () => {
  const { session, recorder, run } = await openDesk();
  run({ name: 'object.add', params: { shape: cylinder, position: [3, 0, 0] } });
  const nameless = lastOf(session);
  run({ name: 'object.add', params: { shape: cylinder, position: [6, 0, 0] } });
  const lamp = lastOf(session);
  run({ name: 'object.rename', params: { object: lamp, text: 'Lamba' } });
  recorder.stop();
  recorder.start();
  run(move(lamp, 1), move(nameless, 1));
  const draft = draftOf(recorder);
  expect(draft.lesson.steps[0]?.complete).toMatchObject({ target: 'name:Lamba' });
  expect(draft.lesson.steps[1]?.complete).toMatchObject({ target: '@start-2' });
  expect(problemsOf(draft)).toEqual([]);
});

it('knows how something was painted', async () => {
  const { session, run, drag, finish } = await openDesk();
  const cube = firstOf(session);
  const paint = (change: LookChange): Command => ({
    ...{ name: 'object.setMaterial', params: { objects: [cube], paint: { change } } },
  });
  const gold = readyMaterials.find(({ key }) => key === 'gold')!;
  run(select(cube), paint({ color: '#d2433c' }));
  run({ name: 'object.add', params: { shape: cylinder, position: [3, 0, 0] } });
  // From the panel onto the model, while the tool for moving is on.
  drag('move', paint(changeOf(gold)));
  run(move(lastOf(session), 1));
  drag('move', paint({ color: '#123456' }));
  drag('move', {
    ...{ name: 'object.setMaterial', params: { objects: [cube], paint: { pattern: 'brick' } } },
  });
  const steps = await finish();
  const about = steps.filter(({ highlight }) =>
    highlight?.some((id) => /^(color|material)\./.test(id)),
  );
  expect(about.map(({ highlight }) => highlight?.filter((id) => id !== 'viewport.canvas'))).toEqual(
    [['color.ready.red'], ['material.gold'], ['tool.mixColor', 'color.mix'], ['material.brick']],
  );
  expect(about.map(({ complete }) => complete)).toMatchObject([
    { check: 'object.look', target: '@start', where: { changed: { eq: true } } },
    { check: 'object.look', target: '@start', where: { metallic: { gt: 0.5 } } },
    { check: 'object.look', target: '@start', where: { changed: { eq: true } } },
    { check: 'object.look', target: '@start', where: { pictured: { eq: true } } },
  ]);
});
