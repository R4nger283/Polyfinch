import { readFileSync } from 'node:fs';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { initSync } from '../../../crates/core-wasm/pkg/polyfinch_core.js';
import { createBrowserPlatform } from '../../platform/browser';
import type { Platform } from '../../platform';
import { createSession, type CoreSession } from '../../session';
import {
  createProject,
  documentName,
  type ProjectState,
  type Replaced,
  type UnsavedAnswer,
} from './project';

// The real core and the real recovery code; only the disk and the dialogs are played.
const wasmFile = new URL('../../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);
beforeAll(() => {
  initSync({ module: readFileSync(wasmFile) });
});

/** Outlives the pages, like a disk. */
let disk: Map<string, unknown>;
beforeEach(() => {
  disk = new Map();
});

interface Page {
  session: CoreSession;
  platform: Platform;
  project: ReturnType<typeof createProject>;
  state: () => ProjectState;
  problems: unknown[];
  replaced: Replaced[];
  /** The program stops without warning. */
  crash(): void;
}

async function openPage(answer: UnsavedAnswer = 'cancel'): Promise<Page> {
  const items = {
    get: (key: string) => Promise.resolve(disk.get(key)),
    set: (key: string, value: unknown) => {
      if (isRunning) disk.set(key, structuredClone(value));
      return Promise.resolve();
    },
    keys: (prefix: string) =>
      Promise.resolve([...disk.keys()].filter((key) => key.startsWith(prefix)).sort()),
    deleteAll: (prefix: string) => {
      for (const key of disk.keys()) if (isRunning && key.startsWith(prefix)) disk.delete(key);
      return Promise.resolve();
    },
  };
  let isRunning = true;
  const held = new Set<string>();
  const locks = {
    hold: (name: string) => Promise.resolve(void held.add(name)),
    isHeld: (name: string) => Promise.resolve(held.has(name)),
  };
  const storage = { getItem: () => null, setItem: () => undefined };
  const platform = createBrowserPlatform(() => storage, {
    ...{ items, locks, download: () => undefined },
    pickFile: () => {
      const bytes = disk.get('file/picked.polyfinch') as Uint8Array<ArrayBuffer>;
      return Promise.resolve({
        name: 'picked.polyfinch',
        arrayBuffer: () => Promise.resolve(bytes.slice().buffer),
      });
    },
  });
  vi.spyOn(platform, 'log').mockReturnValue(undefined);
  const session = await createSession();
  let state: ProjectState | undefined;
  const problems: unknown[] = [];
  const replaced: Replaced[] = [];
  const project = createProject({
    session,
    platform,
    texts: () => ({
      untitled: 'Adsız',
      open: 'Aç',
      saveAs: 'Farklı Kaydet',
      filters: [{ label: '', extensions: ['polyfinch'] }],
    }),
    picture: () => Promise.reject(new Error('no picture')),
    askUnsaved: () => Promise.resolve(answer),
    working: (_kind, _name, work) => work({}),
    onState: (next) => (state = next),
    onReplaced: (how) => replaced.push(how),
    onSaved: () => undefined,
    onProblem: (error) => problems.push(error),
    onNotKept: () => problems.push('notKept'),
  });
  const known = () => {
    if (!state) throw new Error('no state');
    return state;
  };
  const crash = () => (isRunning = false);
  return { session, platform, project, state: known, problems, replaced, crash };
}

const move = ({ session }: Page, x: number) => {
  const objects = session.objects().map(({ id }) => id);
  session.execute({ name: 'object.move', params: { objects, offset: [x, 0, 0] } });
};
const place = ({ session }: Page) => session.objects()[0]?.transform.position[0];
/** What reading a file with 80 000 triangles gives. */
async function largeParcel(): Promise<Uint8Array> {
  const session = await createSession();
  session.loadTestGrid?.(200);
  const file = await session.jobs.convertFile(session.snapshot(), { format: 'gltf' }, 0);
  return session.jobs.readFile(file, { format: 'gltf', name: 'grid' });
}
/** The recovery data is written in the background. */
const written = () => new Promise((resolve) => setTimeout(resolve, 20));

async function recoverAll(page: Page) {
  const entries = await page.platform.recovery.list();
  for (const entry of entries) expect(await page.project.recover(entry)).toBe(true);
  return entries;
}

describe('createProject', () => {
  it('saves under a name, and again without asking', async () => {
    const page = await openPage();
    expect(page.state()).toEqual({ name: 'Adsız', file: null, modified: false });
    move(page, 1);
    expect(page.state().modified).toBe(true);
    expect(await page.project.save()).toBe(true);
    expect(page.state()).toMatchObject({ name: 'Adsız', modified: false });
    expect(page.state().file?.name).toBe('Adsız.polyfinch');

    const ask = vi.spyOn(page.platform, 'chooseSavePlace');
    move(page, 1);
    await page.project.save();
    expect(ask).not.toHaveBeenCalled();
    expect((await page.platform.recentFiles.list()).map(({ file }) => file.name)).toEqual([
      'Adsız.polyfinch',
    ]);
    expect(page.problems).toEqual([]);
  });

  it('opens a file and begins a new document', async () => {
    const page = await openPage('discard');
    move(page, 3);
    await page.project.save();
    disk.set('file/picked.polyfinch', disk.get('file/Adsız.polyfinch'));
    await page.project.begin();
    expect([place(page), page.state().file]).toEqual([0, null]);
    await page.project.open();
    expect([place(page), page.state().name, page.state().modified]).toEqual([3, 'picked', false]);
    // The view has to turn to it each time.
    expect(page.replaced).toEqual(['new', 'opened']);
  });

  it('keeps the document when the user cancels or the file is broken', async () => {
    const page = await openPage('cancel');
    move(page, 1);
    await page.project.begin();
    expect(place(page)).toBe(1);
    expect(page.replaced).toEqual([]);
    expect(await page.project.close()).toBe('stay');

    const other = await openPage('discard');
    move(other, 2);
    disk.set('file/picked.polyfinch', new Uint8Array([1, 2, 3]));
    await other.project.open();
    expect(place(other)).toBe(2);
    expect(other.state()).toMatchObject({ name: 'Adsız', modified: true });
    expect(other.problems).toHaveLength(1);
  });

  it('opens a backup as a document without a file', async () => {
    const page = await openPage();
    move(page, 1);
    await page.project.save();
    disk.set('file/chair.polyfinch.bak', disk.get('file/Adsız.polyfinch'));
    await page.project.openFile({
      id: 'chair.polyfinch.bak',
      name: 'chair.polyfinch.bak',
      path: '',
    });
    expect(page.state()).toEqual({ name: 'chair', file: null, modified: true });
  });

  it('begins with a scene of the program, which belongs to no file', async () => {
    const page = await openPage('discard');
    move(page, 5);
    await page.project.save();
    const saved = structuredClone(disk.get('file/Adsız.polyfinch'));
    const scene = page.session.saveCopy();
    move(page, 1);
    expect(await page.project.beginWith(() => Promise.resolve(scene))).toBe(true);
    expect(place(page)).toBe(5);
    // Nothing is lost by leaving it untouched, so nobody will be asked about it.
    expect(page.state()).toEqual({ name: 'Adsız', file: null, modified: false });

    // The file that was open before must not get the new document.
    const ask = vi.spyOn(page.platform, 'chooseSavePlace').mockResolvedValue(null);
    move(page, 1);
    expect(await page.project.save()).toBe(false);
    expect(ask).toHaveBeenCalledTimes(1);
    expect(disk.get('file/Adsız.polyfinch')).toEqual(saved);
    expect(page.problems).toEqual([]);
  });

  it('gives such a document the name that comes with it', async () => {
    const page = await openPage();
    const example = page.session.saveCopy();
    expect(await page.project.beginWith(() => Promise.resolve(example), 'Roket')).toBe(true);
    expect(page.state()).toEqual({ name: 'Roket', file: null, modified: false });
    expect(await page.project.save()).toBe(true);
    expect(page.state().file?.name).toBe('Roket.polyfinch');
    expect(page.problems).toEqual([]);
  });

  it('keeps the document when a scene of the program is refused or cannot be read', async () => {
    const page = await openPage('cancel');
    move(page, 1);
    const scene = page.session.saveCopy();
    move(page, 1);
    const ways = [
      () => Promise.resolve(scene),
      () => Promise.resolve(new Uint8Array([1, 2, 3])),
      () => Promise.reject(new Error('not there')),
    ];
    for (const way of ways) expect(await page.project.beginWith(way)).toBe(false);
    expect([place(page), page.state().modified]).toEqual([2, true]);
    // Only what cannot be read is a problem; "cancel" is an answer.
    expect(page.problems).toHaveLength(1);

    const other = await openPage('discard');
    move(other, 3);
    expect(await other.project.beginWith(() => Promise.resolve(new Uint8Array([1])))).toBe(false);
    expect([place(other), other.problems.length]).toEqual([3, 1]);
  });

  it('opens a file from outside after the action that is running', async () => {
    const page = await openPage('discard');
    move(page, 1);
    await page.project.save();
    const first = page.state().file;
    if (!first) throw new Error('no file');
    disk.set('file/chair.polyfinch', disk.get('file/Adsız.polyfinch'));
    const chair = { id: 'chair.polyfinch', name: 'chair.polyfinch', path: '' };

    let answer: () => void = () => undefined;
    page.platform.saveFile = () => new Promise((resolve) => (answer = resolve));
    const saving = page.project.save();
    const opening = page.project.openFromOutside(chair);
    await written();
    expect(page.state().name).toBe('Adsız');
    answer();
    expect(await saving).toBe(true);
    await opening;
    expect(page.state()).toMatchObject({ name: 'chair', modified: false });

    // The file that is open already: nothing is asked and nothing is lost.
    move(page, 1);
    await page.project.openFromOutside({ ...chair });
    expect([place(page), page.state().modified]).toEqual([2, true]);
    await page.project.openFromOutside(first);
    expect([place(page), page.state().name]).toEqual([1, 'Adsız']);
    expect(page.problems).toEqual([]);
  });

  it('counts what was done while the file was being written as unsaved', async () => {
    const page = await openPage();
    move(page, 1);
    const saveFile = page.platform.saveFile.bind(page.platform);
    page.platform.saveFile = async (file, bytes) => {
      move(page, 1);
      await saveFile(file, bytes);
    };
    await page.project.save();
    expect(page.state().modified).toBe(true);
    await written();
    page.crash();
    const after = await openPage();
    await recoverAll(after);
    expect(place(after)).toBe(2);
  });
});

describe('after a crash', () => {
  it('leaves nothing behind when nothing was changed', async () => {
    const page = await openPage();
    page.session.execute({ name: 'selection.set', params: { objects: [] } });
    await written();
    expect([...disk.keys()]).toEqual([]);
  });

  it.each([
    ['a document that was never saved', false, false],
    ['a saved one', true, false],
    ['one with an automatic copy', false, true],
    ['a saved one with an automatic copy', true, true],
  ])('brings back %s', async (_, isSaved, hasCopy) => {
    const page = await openPage();
    move(page, 1);
    if (isSaved) await page.project.save();
    move(page, 2);
    if (hasCopy) await page.project.autosave();
    move(page, 4);
    page.session.undo();
    move(page, 8);
    await written();
    page.crash();

    const after = await openPage();
    const [entry] = await recoverAll(after);
    expect(entry?.hasAutosave).toBe(hasCopy);
    expect([place(after), after.state().modified]).toEqual([11, true]);
    expect(after.state().file?.name).toBe(isSaved ? 'Adsız.polyfinch' : undefined);
    expect(await after.platform.recovery.list()).toEqual([]);

    // The recovered work is safe again: another crash right away loses nothing.
    after.crash();
    const later = await openPage();
    await recoverAll(later);
    expect([place(later), later.problems]).toEqual([11, []]);
  });

  it.each([false, true])(
    'brings back what began without a file (from a backup: %s)',
    async (isBackup) => {
      const page = await openPage('discard');
      move(page, 1);
      const scene = page.session.saveCopy();
      if (isBackup) {
        disk.set('file/chair.polyfinch.bak', scene);
        const id = 'chair.polyfinch.bak';
        await page.project.openFile({ id, name: id, path: '' });
      } else await page.project.beginWith(() => Promise.resolve(scene));
      await written();
      // A scene that was only looked at leaves nothing behind.
      if (!isBackup) expect(await page.platform.recovery.list()).toEqual([]);
      expect([...disk.keys()].some((key) => key.startsWith('recovery/'))).toBe(isBackup);
      move(page, 2);
      page.session.undo();
      move(page, 4);
      await written();
      page.crash();

      const after = await openPage();
      await recoverAll(after);
      expect([place(after), after.state().modified, after.state().file]).toEqual([5, true, null]);
      expect(after.problems).toEqual([]);
    },
  );

  it.each([
    ['at once', false],
    ['while the file is being written', true],
  ])('brings back an import that is too large for the journal, %s', async (_, isWriting) => {
    const parcel = await largeParcel();
    const page = await openPage();
    move(page, 1);
    if (isWriting) {
      const saveFile = page.platform.saveFile.bind(page.platform);
      page.platform.saveFile = async (file, bytes) => {
        page.session.addParcel(parcel);
        await saveFile(file, bytes);
      };
      await page.project.save();
    } else page.session.addParcel(parcel);
    move(page, 2);
    await written();
    move(page, 4);
    await written();
    const longest = [...disk].map(([, value]) => (typeof value === 'string' ? value.length : 0));
    expect(Math.max(...longest)).toBeLessThan(10_000);
    page.crash();

    const after = await openPage();
    const [entry] = await recoverAll(after);
    expect(entry?.hasAutosave).toBe(true);
    expect(after.session.objects()).toEqual(page.session.objects());
    expect([place(after), after.session.objects().length, after.problems]).toEqual([7, 2, []]);
  });

  it('forgets the work when the user closes the window', async () => {
    const page = await openPage('discard');
    move(page, 1);
    await written();
    expect(await page.project.close()).toBe('close');
    page.crash();
    expect(await (await openPage()).platform.recovery.list()).toEqual([]);
  });
});

it('answers a closing window only after the file is written', async () => {
  const page = await openPage();
  move(page, 1);
  let finish: () => void = () => undefined;
  vi.spyOn(page.platform, 'saveFile').mockReturnValue(new Promise((done) => (finish = done)));
  const saved = page.project.save();
  let answer: string | null = null;
  const closed = page.project.close().then((given) => (answer = given));
  await written();
  expect(answer).toBeNull();
  finish();
  expect(await saved).toBe(true);
  // Nothing is unsaved any more, so nobody is asked.
  expect(await closed).toBe('close');
});

it('names a document after its file', () => {
  expect(['a.b.polyfinch', 'Masa.POLYFINCH.bak', 'x'].map(documentName)).toEqual([
    'a.b',
    'Masa',
    'x',
  ]);
});
