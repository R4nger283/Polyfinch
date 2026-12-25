import { PlatformError } from './errors';
import type { FileRef, Recovery, RecoveryEntry } from './types';

export interface RecoveryDocument {
  name: string;
  file: FileRef | null;
}

/** Where recovery data is kept: the shell (src-tauri/src/recovery.rs) or the browser. */
export interface RecoveryStore {
  start(document: RecoveryDocument | null): Promise<void>;
  writeAutosave(generation: number, bytes: Uint8Array): Promise<void>;
  /** `first`: the number of the first line within its generation. */
  appendJournal(generation: number, first: number, lines: string[]): Promise<void>;
  list(): Promise<RecoveryEntry[]>;
  readAutosave(id: string): Promise<Uint8Array | null>;
  readJournal(id: string): Promise<string[]>;
  remove(id: string): Promise<void>;
}

interface Work {
  /** Settles when the store knows the document. */
  ready: Promise<void>;
  /** Journal N continues autosave N; 0 continues the user's own file. */
  generation: number;
  waiting: { generation: number; line: string }[];
  /** How many lines of a generation the store has. */
  written: { generation: number; lines: number };
  journal: Promise<void>;
  /** The write that will pick up lines added now. */
  nextWrite: Promise<void> | null;
  autosave: Promise<void>;
}

/**
 * Puts everything in the right order, the same way for both stores: lines that arrive during a
 * write travel together in the next one, and an autosave does not hold up the journal.
 */
export function createRecovery(store: RecoveryStore): Recovery {
  let work: Work | null = null;
  let previous: Promise<unknown> = Promise.resolve();

  function begin(document: RecoveryDocument | null): Promise<void> {
    if (work) {
      work.waiting.length = 0;
      previous = Promise.allSettled([work.ready, work.journal, work.autosave]);
    }
    const ready = previous.then(() => store.start(document));
    previous = ready.catch(() => undefined);
    work = document && {
      ready,
      generation: 0,
      waiting: [],
      written: { generation: 0, lines: 0 },
      journal: Promise.resolve(),
      nextWrite: null,
      autosave: Promise.resolve(),
    };
    return ready;
  }

  async function writeWaiting(current: Work): Promise<void> {
    current.nextWrite = null;
    await current.ready;
    for (;;) {
      const generation = current.waiting[0]?.generation;
      if (generation === undefined) return;
      const end = current.waiting.findIndex((entry) => entry.generation !== generation);
      const batch = end < 0 ? [...current.waiting] : current.waiting.slice(0, end);
      if (current.written.generation !== generation) current.written = { generation, lines: 0 };
      const lines = batch.map((entry) => entry.line);
      await store.appendJournal(generation, current.written.lines, lines);
      // Only now: after an error the same lines are sent again, before any newer ones.
      current.waiting.splice(0, batch.length);
      current.written.lines += batch.length;
    }
  }

  return {
    start: begin,
    clear: () => begin(null),

    appendJournal: (line) => {
      if (!work) return Promise.reject(notStarted());
      if (/[\n\0]/.test(line)) {
        return Promise.reject(new PlatformError('file.failed', 'a journal entry is one line'));
      }
      const current = work;
      current.waiting.push({ generation: current.generation, line });
      if (!current.nextWrite) {
        const write = () => writeWaiting(current);
        current.journal = current.journal.then(write, write);
        current.nextWrite = current.journal;
      }
      return current.nextWrite;
    },

    writeAutosave: (bytes) => {
      if (!work) return Promise.reject(notStarted());
      const current = work;
      current.generation += 1;
      const { generation } = current;
      const write = async () => {
        await current.ready;
        await store.writeAutosave(generation, bytes);
      };
      current.autosave = current.autosave.then(write, write);
      return current.autosave;
    },

    list: () => store.list(),
    read: async ({ id, hasAutosave }) => ({
      autosave: hasAutosave ? await store.readAutosave(id) : null,
      journal: await store.readJournal(id),
    }),
    remove: ({ id }) => store.remove(id),
  };
}

const notStarted = () => new PlatformError('file.failed', 'recovery.start was not called');
