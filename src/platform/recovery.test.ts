import { beforeEach, describe, expect, it } from 'vitest';
import { PlatformError } from './errors';
import { createRecovery, type RecoveryStore } from './recovery';

let calls: string[];
/** Calls wait here until the test lets them go on. */
let held: (() => void)[] | null;
let failure: Error | null;

beforeEach(() => {
  calls = [];
  held = null;
  failure = null;
});

async function record(text: string) {
  calls.push(text);
  if (held) await new Promise<void>((resolve) => held?.push(resolve));
  if (failure) throw failure;
}

const store: RecoveryStore = {
  start: (document) => record(`start ${document?.name ?? 'nothing'}`),
  writeAutosave: (generation, bytes) => record(`autosave ${generation}: ${bytes.length} bytes`),
  appendJournal: (generation, first, lines) =>
    record(`journal ${generation} from ${first}: ${lines.join(' ')}`),
  list: () => Promise.resolve([]),
  readAutosave: () => Promise.resolve(new Uint8Array(3)),
  readJournal: () => Promise.resolve(['a']),
  remove: () => Promise.resolve(),
};

/** Lets the waiting calls go on; with `forGood` later ones do not wait either. */
async function letGo({ forGood = false } = {}) {
  const waiting = held?.splice(0) ?? [];
  if (forGood) held = null;
  waiting.forEach((resolve) => {
    resolve();
  });
  await new Promise((resolve) => setTimeout(resolve));
}

describe('recovery', () => {
  it('sends lines that arrive during a write together in the next one', async () => {
    const recovery = createRecovery(store);
    await recovery.start({ name: 'a', file: null });
    held = [];
    const lines = ['1', '2', '3'].map((line) => recovery.appendJournal(line));
    await letGo();
    lines.push(recovery.appendJournal('4'), recovery.appendJournal('5'));
    await letGo({ forGood: true });
    await Promise.all(lines);
    expect(calls).toEqual(['start a', 'journal 0 from 0: 1 2 3', 'journal 0 from 3: 4 5']);
  });

  it('goes on with the journal while an autosave is being written', async () => {
    const recovery = createRecovery(store);
    await recovery.start({ name: 'a', file: null });
    await recovery.appendJournal('before');
    held = [];
    const autosave = recovery.writeAutosave(new Uint8Array(9));
    const line = recovery.appendJournal('after');
    await letGo();
    expect(calls.slice(2)).toEqual(['autosave 1: 9 bytes', 'journal 1 from 0: after']);
    await letGo({ forGood: true });
    await Promise.all([autosave, line]);
  });

  it('sends lines that could not be written again, before newer ones', async () => {
    const recovery = createRecovery(store);
    await recovery.start({ name: 'a', file: null });
    await recovery.appendJournal('1');
    failure = new PlatformError('file.diskFull', 'full');
    await expect(recovery.appendJournal('2')).rejects.toBe(failure);
    failure = null;
    const autosave = recovery.writeAutosave(new Uint8Array(1));
    await Promise.all([recovery.appendJournal('3'), autosave]);
    expect(calls.filter((call) => call.startsWith('journal'))).toEqual([
      'journal 0 from 0: 1',
      'journal 0 from 1: 2',
      'journal 0 from 1: 2',
      'journal 1 from 0: 3',
    ]);
  });

  it('finishes what belongs to the old document before it starts a new one', async () => {
    const recovery = createRecovery(store);
    await recovery.start({ name: 'old', file: null });
    held = [];
    const autosave = recovery.writeAutosave(new Uint8Array(1));
    await letGo();
    const autosaveCalls = [...calls];
    const next = recovery.start({ name: 'new', file: null });
    const line = recovery.appendJournal('1');
    await new Promise((resolve) => setTimeout(resolve));
    await letGo({ forGood: true });
    await Promise.all([autosave, next, line]);
    expect(autosaveCalls).toEqual(['start old', 'autosave 1: 1 bytes']);
    expect(calls.slice(2)).toEqual(['start new', 'journal 0 from 0: 1']);
  });

  it('refuses work without a document and lines that are more than one', async () => {
    const recovery = createRecovery(store);
    await expect(recovery.appendJournal('1')).rejects.toThrow('start');
    await expect(recovery.writeAutosave(new Uint8Array(1))).rejects.toThrow('start');
    await recovery.start({ name: 'a', file: null });
    await expect(recovery.appendJournal('1\n2')).rejects.toThrow('one line');
    await recovery.clear();
    await expect(recovery.appendJournal('1')).rejects.toThrow('start');
    expect(calls).toEqual(['start a', 'start nothing']);
  });

  it('does not ask for an autosave that is not there', async () => {
    const recovery = createRecovery(store);
    const entry = { id: '1', name: 'a', file: null, savedAt: 0, hasAutosave: false };
    expect(await recovery.read(entry)).toEqual({ autosave: null, journal: ['a'] });
    const withAutosave = await recovery.read({ ...entry, hasAutosave: true });
    expect(withAutosave.autosave).toHaveLength(3);
  });
});
