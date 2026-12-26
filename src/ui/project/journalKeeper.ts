import type { FileRef, Recovery } from '../../platform';
import type { CoreSession } from '../../session';

type KeeperSession = Pick<
  CoreSession,
  'takeJournal' | 'needsCopy' | 'isModified' | 'save' | 'saveCopy' | 'markSaved'
>;
type KeeperStore = Pick<Recovery, 'start' | 'appendJournal' | 'writeAutosave'>;

export interface OpenDocument {
  name: string;
  file: FileRef | null;
}

/**
 * Carries the journal of the core into the recovery data, so that at every moment the user's
 * file (or the last automatic copy) plus the kept lines give what is on the screen. The format is
 * described in `crates/core/src/journal.rs`.
 */
export interface JournalKeeper {
  /** After every change of the document. */
  follow(): void;
  /**
   * Another document was opened or begun; what was kept for the last one is given up. `base`: the
   * bytes from which it was opened when they are not those of `document.file`. Without them a
   * journal could not be replayed.
   */
  begin(document: OpenDocument, base?: Uint8Array | null): void;
  /**
   * Gives the bytes to `write` and counts the document as saved when that has worked. What is
   * done in the meantime is not in the file and stays unsaved.
   */
  save(
    document: OpenDocument,
    thumbnail: Uint8Array | null,
    write: (bytes: Uint8Array) => Promise<void>,
  ): Promise<void>;
  /** Shortens the way back after a crash. Does nothing while there is nothing to lose. */
  autosave(): Promise<void>;
}

/** `onProblem` hears about everything that could not be kept; the work itself goes on. */
export function createJournalKeeper(
  session: KeeperSession,
  store: KeeperStore,
  onProblem: (error: unknown) => void,
): JournalKeeper {
  /** Lines that nobody would miss yet: without unsaved changes nothing is written to the disk. */
  let held: string[] = [];
  let isKept = false;
  /** Kept together with the first line that is. */
  let missingBase: Uint8Array | null = null;
  /** While the user's file is being written: everything that the file does not have. */
  let sinceSave: string[] | null = null;
  let newLines = 0;

  function follow() {
    keep();
    // Later, because the window has just had enough to do with whatever was that large.
    if (session.needsCopy()) setTimeout(copyIfNeeded);
  }

  function copyIfNeeded() {
    // While the user's file is being written, `start` comes afterwards and looks again.
    if (isKept && !sinceSave && session.needsCopy()) copy().catch(onProblem);
  }

  function keep() {
    const lines = session.takeJournal().split('\n').filter(Boolean);
    sinceSave?.push(...lines);
    held.push(...lines);
    if (!isKept && !session.isModified()) return;
    isKept = true;
    if (missingBase) store.writeAutosave(missingBase).catch(onProblem);
    missingBase = null;
    newLines += held.length;
    for (const line of held.splice(0)) store.appendJournal(line).catch(onProblem);
  }

  async function copy() {
    keep();
    const bytes = session.saveCopy();
    const written = store.writeAutosave(bytes);
    // These lines begin with the one that names the copy, so they belong behind it.
    keep();
    newLines = 0;
    await written;
  }

  function start(document: OpenDocument, lines: string[], base: Uint8Array | null = null) {
    held = lines;
    missingBase = base;
    isKept = false;
    newLines = 0;
    // Not awaited: the store puts everything that follows behind it.
    store.start(document).catch(onProblem);
    follow();
  }

  return {
    follow,
    begin(document, base) {
      sinceSave = null;
      start(document, [], base);
    },
    async save(document, thumbnail, write) {
      follow();
      const bytes = session.save(thumbnail ?? undefined);
      const later: string[] = [];
      sinceSave = later;
      follow();
      try {
        await write(bytes);
      } finally {
        sinceSave = null;
      }
      session.markSaved();
      start(document, later);
    },
    async autosave() {
      if (newLines === 0 || sinceSave) return;
      await copy();
    },
  };
}
