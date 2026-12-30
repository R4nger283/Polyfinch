import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  type BrowserEnvironment,
  createBrowserPlatform,
  SETTINGS_KEY,
  UPDATE_KEY,
} from './browser';
import { createMemoryStore } from './browserStore';
import type { FileFilter } from './types';

function fakeStorage(initial: Record<string, string> = {}) {
  const items = new Map(Object.entries(initial));
  return {
    items,
    getItem: (key: string) => items.get(key) ?? null,
    setItem: (key: string, value: string) => void items.set(key, value),
  };
}

afterEach(() => vi.restoreAllMocks());

describe('browser settings', () => {
  it('reads null when nothing was saved', async () => {
    const platform = createBrowserPlatform(() => fakeStorage());
    expect(await platform.readSettings()).toBeNull();
  });

  it('keeps settings under its own key, for the next visit too', async () => {
    const storage = fakeStorage();
    await createBrowserPlatform(() => storage).writeSettings('{"language":"tr"}');
    expect([...storage.items]).toEqual([[SETTINGS_KEY, '{"language":"tr"}']]);
    expect(await createBrowserPlatform(() => storage).readSettings()).toBe('{"language":"tr"}');
  });

  it('works for the length of the visit when storage is blocked', async () => {
    const platform = createBrowserPlatform(() => {
      throw new DOMException('blocked', 'SecurityError');
    });
    expect(await platform.readSettings()).toBeNull();
    await platform.writeSettings('{"theme":"light"}');
    expect(await platform.readSettings()).toBe('{"theme":"light"}');
  });

  it('prefers the newest settings when storage is full', async () => {
    const storage = fakeStorage({ [SETTINGS_KEY]: 'old' });
    const save = storage.setItem;
    storage.setItem = () => {
      throw new DOMException('full', 'QuotaExceededError');
    };
    const platform = createBrowserPlatform(() => storage);
    await platform.writeSettings('new');
    expect(await platform.readSettings()).toBe('new');

    storage.setItem = save;
    await platform.writeSettings('newer');
    expect(storage.items.get(SETTINGS_KEY)).toBe('newer');
    expect(await platform.readSettings()).toBe('newer');
  });
});

it('logs to the console at the matching level', () => {
  const platform = createBrowserPlatform(() => fakeStorage());
  for (const level of ['debug', 'info', 'warn', 'error'] as const) {
    const spy = vi.spyOn(console, level).mockImplementation(() => undefined);
    platform.log(level, `a ${level} line`);
    expect(spy.mock.calls).toEqual([[`a ${level} line`]]);
  }
});

it('keeps the last lines of its log for a report', async () => {
  vi.spyOn(console, 'warn').mockImplementation(() => undefined);
  const platform = createBrowserPlatform(() => fakeStorage());
  expect(await platform.readLog()).toEqual([]);
  platform.log('warn', 'first\nsecond');
  expect(await platform.readLog()).toEqual([
    expect.stringMatching(/^\[\d\d:\d\d:\d\d\]\[WARN\] first$/),
    'second',
  ]);
  for (let line = 0; line < 300; line++) platform.log('warn', `line ${String(line)}`);
  const lines = await platform.readLog();
  expect(lines).toHaveLength(200);
  expect(lines.at(-1)).toContain('line 299');
});

describe('browser files', () => {
  const filters: FileFilter[] = [{ label: 'Polyfinch', extensions: ['polyfinch'] }];
  const file = (name: string, ...bytes: number[]) => ({
    name,
    arrayBuffer: () => Promise.resolve(Uint8Array.from(bytes).buffer),
  });

  /** One browser; every `openPage` is a page in it, and `closePage` ends the newest one. */
  function fakeBrowser() {
    const downloads: [string, number[]][] = [];
    const picks: (ReturnType<typeof file> | null)[] = [];
    const items = createMemoryStore();
    const held = new Set<string>();
    let ownLocks: string[] = [];
    const environment: BrowserEnvironment = {
      items,
      locks: {
        hold: (name) => {
          held.add(name);
          ownLocks.push(name);
          return Promise.resolve();
        },
        isHeld: (name) => Promise.resolve(held.has(name)),
      },
      pickFile: () => Promise.resolve(picks.shift() ?? null),
      download: (name, bytes) => void downloads.push([name, [...bytes]]),
    };
    const openPage = () => {
      ownLocks = [];
      return createBrowserPlatform(() => fakeStorage(), environment);
    };
    const closePage = () => {
      ownLocks.forEach((name) => held.delete(name));
    };
    return { downloads, picks, items, openPage, closePage };
  }

  it('opens what was picked and reads it again without asking', async () => {
    const { picks, openPage } = fakeBrowser();
    const platform = openPage();
    expect(await platform.openFile({ title: '', filters })).toBeNull();
    picks.push(file('chair.polyfinch', 1, 2));
    const opened = await platform.openFile({ title: '', filters });
    expect(opened?.file.name).toBe('chair.polyfinch');
    expect(opened?.bytes).toEqual(Uint8Array.of(1, 2));
    if (opened) await platform.recentFiles.add(opened.file);

    const [recent] = await openPage().recentFiles.list();
    expect(recent).toMatchObject({ file: opened?.file, state: 'available' });
    expect(await openPage().readFile(recent!.file)).toEqual(opened);
  });

  it('saves as a download under a usable name, and reads back what was saved', async () => {
    const { downloads, openPage } = fakeBrowser();
    const platform = openPage();
    const place = await platform.chooseSavePlace({ title: '', filters, suggestedName: 'a/b: ş' });
    expect(place?.name).toBe('a_b_ ş.polyfinch');
    await platform.saveFile(place!, Uint8Array.of(1));
    await platform.saveFile(place!, Uint8Array.of(2));
    expect(downloads).toEqual([
      ['a_b_ ş.polyfinch', [1]],
      ['a_b_ ş.polyfinch', [2]],
    ]);
    expect((await platform.readFile(place!)).bytes).toEqual(Uint8Array.of(2));
  });

  it('refuses the same things as the desktop app', async () => {
    const { picks, openPage } = fakeBrowser();
    const platform = openPage();
    picks.push(file('model.stl', 1));
    const opened = await platform.openFile({ title: '', filters: [] });
    await expect(platform.saveFile(opened!.file, Uint8Array.of(2))).rejects.toMatchObject({
      code: 'file.notAllowed',
    });
    const unknown = { id: 'gone.polyfinch', name: 'gone.polyfinch', path: '' };
    await expect(platform.readFile(unknown)).rejects.toMatchObject({ code: 'file.notFound' });
  });

  it('knows the materials of a model only when the user gave them too', async () => {
    const { downloads, picks, openPage } = fakeBrowser();
    const platform = openPage();
    picks.push(file('chair.obj', 1), file('chair.mtl', 2));
    const model = (await platform.openFile({ title: '', filters }))!.file;
    expect(await platform.readBeside(model, 'chair.mtl')).toBeNull();
    await platform.openFile({ title: '', filters });
    expect(await platform.readBeside(model, 'chair.mtl')).toEqual(Uint8Array.of(2));
    await platform.saveBeside(model, 'table.mtl', Uint8Array.of(3));
    expect(downloads).toEqual([['table.mtl', [3]]]);
  });

  it('does not hand over more than the page wants', async () => {
    const { picks, openPage } = fakeBrowser();
    const platform = openPage();
    picks.push(file('photo.png', 1, 2, 3), file('photo.png', 1, 2, 3));
    const opened = await platform.openFile({ title: '', filters, limit: 3 });
    expect(opened?.bytes).toHaveLength(3);
    const tooLarge = { code: 'file.tooLarge' };
    await expect(platform.readFile(opened!.file, 2)).rejects.toMatchObject(tooLarge);
    await expect(platform.openFile({ title: '', filters, limit: 2 })).rejects.toMatchObject(
      tooLarge,
    );
  });

  it('keeps recent files once each, newest first', async () => {
    const { openPage } = fakeBrowser();
    const { recentFiles } = openPage();
    const named = (name: string) => ({ id: name, name, path: '' });
    await Promise.all(['a', 'b', 'a'].map((name) => recentFiles.add(named(name))));
    const names = async () => (await recentFiles.list()).map((recent) => recent.file.name);
    expect(await names()).toEqual(['a', 'b']);
    await recentFiles.remove(named('a'));
    expect(await names()).toEqual(['b']);
  });

  it('keeps shapes under names of their own, for the next visit too', async () => {
    const { openPage } = fakeBrowser();
    const { savedShapes } = openPage();
    expect(await savedShapes.list()).toEqual([]);
    const cup = await savedShapes.add('Bardak', Uint8Array.of(1));
    const second = await savedShapes.add('bardak', Uint8Array.of(2));
    const table = await savedShapes.add(' 1/2: Masa ', Uint8Array.of(3));
    expect([cup, second, table].map(({ name }) => name)).toEqual([
      'Bardak.polyfinch',
      'bardak 2.polyfinch',
      '1_2_ Masa.polyfinch',
    ]);

    // Only the size of its letters: it is not in its own way.
    const renamed = await savedShapes.rename(cup, 'BARDAK');
    expect(renamed.name).toBe('BARDAK.polyfinch');
    expect((await savedShapes.rename(table, 'Bardak')).name).toBe('Bardak 3.polyfinch');
    await savedShapes.remove(second);
    const later = openPage();
    const names = (await later.savedShapes.list()).map(({ name }) => name);
    expect(names.sort()).toEqual(['BARDAK.polyfinch', 'Bardak 3.polyfinch']);
    expect((await later.readFile(renamed)).bytes).toEqual(Uint8Array.of(1));
    await expect(later.readFile(cup)).rejects.toMatchObject({ code: 'file.notFound' });
    // It is no file that was opened or saved.
    expect(await later.recentFiles.list()).toEqual([]);
  });

  it('keeps materials apart from shapes', async () => {
    const { openPage } = fakeBrowser();
    const { savedShapes, savedMaterials } = openPage();
    const shape = await savedShapes.add('Tahta', Uint8Array.of(1));
    const material = await savedMaterials.add('Tahta', Uint8Array.of(2));
    // Neither is in the way of the other.
    expect(material.name).toBe('Tahta.polyfinch');
    await savedShapes.remove(shape);
    const later = openPage();
    expect(await later.savedShapes.list()).toEqual([]);
    expect(await later.savedMaterials.list()).toEqual([material]);
    expect((await later.readFile(material)).bytes).toEqual(Uint8Array.of(2));
  });

  it('does not offer the work of a page that is still open', async () => {
    const { openPage } = fakeBrowser();
    const { recovery } = openPage();
    await recovery.start({ name: 'chair', file: null });
    await recovery.appendJournal('1');
    expect(await openPage().recovery.list()).toEqual([]);
  });

  it('gives back the newest autosave and what followed it', async () => {
    const { items, openPage, closePage } = fakeBrowser();
    const crashed = openPage().recovery;
    await crashed.start({ name: 'chair', file: null });
    await crashed.appendJournal('0');
    await crashed.writeAutosave(Uint8Array.of(7));
    for (const line of ['1', '2']) await crashed.appendJournal(line);
    closePage();

    const { recovery } = openPage();
    const [entry, ...others] = await recovery.list();
    expect(others).toEqual([]);
    expect(entry).toMatchObject({ name: 'chair', file: null, hasAutosave: true });
    expect(await recovery.read(entry!)).toEqual({
      autosave: Uint8Array.of(7),
      journal: ['1', '2'],
    });
    await recovery.remove(entry!);
    expect(await items.keys('recovery/')).toEqual([]);
  });

  it('leaves nothing behind when the work was saved or given up', async () => {
    const { items, openPage } = fakeBrowser();
    const { recovery } = openPage();
    await recovery.start({ name: 'a', file: null });
    expect(await items.keys('')).toEqual([]);
    await recovery.appendJournal('1');
    await recovery.start({ name: 'a', file: null });
    await recovery.writeAutosave(Uint8Array.of(1));
    await recovery.clear();
    expect(await items.keys('')).toEqual([]);
  });
});

it('finds a newer version only when a test has put one there', async () => {
  const search = (initial?: Record<string, string>) =>
    createBrowserPlatform(() => fakeStorage(initial)).updates.search();
  expect(await search()).toEqual({ kind: 'notInstalled' });
  const newer = { kind: 'ready', version: '9.9.9' };
  expect(await search({ [UPDATE_KEY]: JSON.stringify(newer) })).toEqual(newer);
});
