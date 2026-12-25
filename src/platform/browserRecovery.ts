import type { KeyValueStore } from './browserStore';
import { PlatformError } from './errors';
import type { RecoveryDocument, RecoveryStore } from './recovery';
import type { RecoveryEntry } from './types';

/** Tells which pages are still open; the browser frees a page's locks however it ends. */
export interface PageLocks {
  hold(name: string): Promise<void>;
  isHeld(name: string): Promise<boolean>;
}

export const browserLocks: PageLocks = {
  hold: (name) =>
    new Promise((resolve) => {
      void navigator.locks.request(name, () => {
        resolve();
        // Never released: it ends with the page.
        return new Promise(() => undefined);
      });
    }),
  isHeld: async (name) => {
    const { held } = await navigator.locks.query();
    return held?.some((lock) => lock.name === name) ?? false;
  },
};

interface Autosave {
  bytes: Uint8Array;
  savedAt: number;
}
interface JournalPart {
  lines: string[];
  savedAt: number;
}

/** Sorts like a number. */
const padded = (number: number) => String(number).padStart(12, '0');

/**
 * The same layout as src-tauri/src/recovery.rs, with keys instead of files:
 * `recovery/<id>/about`, `…/autosave/<generation>` and `…/journal/<generation>/<first line>`.
 */
export function createBrowserRecoveryStore(items: KeyValueStore, locks: PageLocks): RecoveryStore {
  let document: RecoveryDocument | null = null;
  let own: string | null = null;

  /** Made with the first thing there is to keep, so that opening and closing leaves nothing. */
  async function ownFolder(): Promise<string> {
    if (!document) throw new PlatformError('file.notAllowed', 'recovery was not started');
    if (own === null) {
      own = `recovery/${crypto.randomUUID()}`;
      await locks.hold(own);
      await items.set(`${own}/about`, document);
    }
    return own;
  }

  async function newestAutosave(folder: string) {
    const key = (await items.keys(`${folder}/autosave/`)).at(-1);
    if (key === undefined) return null;
    return { generation: key.split('/')[3] ?? '', ...((await items.get(key)) as Autosave) };
  }

  /** The parts that follow the newest autosave, oldest first. */
  async function journalParts(folder: string): Promise<JournalPart[]> {
    const base = (await newestAutosave(folder))?.generation ?? '';
    const keys = await items.keys(`${folder}/journal/`);
    const wanted = keys.filter((key) => (key.split('/')[3] ?? '') >= base);
    return Promise.all(wanted.map(async (key) => (await items.get(key)) as JournalPart));
  }

  async function describe(folder: string): Promise<RecoveryEntry | null> {
    const about = (await items.get(`${folder}/about`)) as RecoveryDocument | undefined;
    const autosave = await newestAutosave(folder);
    const times = (await journalParts(folder)).map((part) => part.savedAt);
    if (autosave) times.push(autosave.savedAt);
    if (!about || times.length === 0) {
      await items.deleteAll(`${folder}/`);
      return null;
    }
    const id = folder.slice('recovery/'.length);
    return { id, ...about, savedAt: Math.max(...times), hasAutosave: autosave !== null };
  }

  return {
    start: async (next) => {
      const before = own;
      document = next;
      own = null;
      if (before !== null) await items.deleteAll(`${before}/`);
    },
    writeAutosave: async (generation, bytes) => {
      const folder = await ownFolder();
      const autosave: Autosave = { bytes, savedAt: Date.now() };
      const older = await items.keys(`${folder}/`);
      await items.set(`${folder}/autosave/${padded(generation)}`, autosave);
      for (const key of older) {
        const itsGeneration = key.split('/')[3];
        if (itsGeneration !== undefined && itsGeneration < padded(generation)) {
          await items.deleteAll(key);
        }
      }
    },
    appendJournal: async (generation, first, lines) => {
      const part: JournalPart = { lines, savedAt: Date.now() };
      const folder = await ownFolder();
      await items.set(`${folder}/journal/${padded(generation)}/${padded(first)}`, part);
    },

    list: async () => {
      const keys = await items.keys('recovery/');
      const folders = new Set(keys.map((key) => key.split('/').slice(0, 2).join('/')));
      const entries: RecoveryEntry[] = [];
      for (const folder of folders) {
        if (await locks.isHeld(folder)) continue;
        const entry = await describe(folder);
        if (entry) entries.push(entry);
      }
      return entries.sort((a, b) => b.savedAt - a.savedAt);
    },
    readAutosave: async (id) => (await newestAutosave(`recovery/${id}`))?.bytes ?? null,
    readJournal: async (id) => (await journalParts(`recovery/${id}`)).flatMap((part) => part.lines),
    remove: (id) => items.deleteAll(`recovery/${id}/`),
  };
}
