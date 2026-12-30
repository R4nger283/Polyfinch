import { create } from 'zustand';
import { platform, PlatformError, type FileRef } from '../../platform';
import { CoreError, type CoreSession } from '../../session';
import { isCoreCrash } from '../errors/classify';
import { showProblem } from '../errors/showProblem';
import { compressed } from '../jobs/compressed';
import { withJob } from '../jobs/withJob';
import { documentName } from '../project/project';

/** Something that the user keeps to use it in any project: a shape or a material. */
export interface Kept {
  readonly file: FileRef;
  /** What the user calls it. */
  readonly name: string;
  /** The address of its picture; null without one, missing until its file was read. */
  readonly picture?: string | null;
  /** Its file is damaged, or from a newer version. */
  readonly isUnreadable?: boolean;
}

interface KeptState {
  /** In no particular order. Null until the folder was read for the first time. */
  all: readonly Kept[] | null;
  /** The ticket of the one whose name is being typed. */
  naming: string | null;
}

/** Their texts speak of a backup and of choosing another file; for these neither is possible. */
const damaged = new Set(['error.file.damaged', 'error.file.notPolyfinch']);

export const inOrder = (all: readonly Kept[], language: string): Kept[] => {
  const { compare } = new Intl.Collator(language, { numeric: true });
  return [...all].sort((a, b) => compare(a.name, b.name));
};

/** What there is of one kind, and everything that can be done with it. */
export function createKeptFiles(folder: 'savedShapes' | 'savedMaterials') {
  const useKept = create<KeptState>()(() => ({ all: null, naming: null }));
  const known = () => useKept.getState().all ?? [];
  const files = () => platform[folder];

  function change(id: string, next: Partial<Kept>) {
    useKept.setState({ all: known().map((it) => (it.file.id === id ? { ...it, ...next } : it)) });
  }

  let lastTurn: Promise<unknown> = Promise.resolve();
  /**
   * One after the other, together with what it changes here. A look into the folder while one of
   * them gets another name would find it twice.
   */
  function inTurn<T>(work: () => Promise<T>): Promise<T> {
    const turn = lastTurn.then(work);
    lastTurn = turn.catch(() => undefined);
    return turn;
  }

  async function lookOf(session: CoreSession, file: FileRef): Promise<Partial<Kept>> {
    try {
      const { bytes } = await platform.readFile(file);
      const png = session.thumbnailOf(bytes);
      return { picture: png && addressOf(png), isUnreadable: false };
    } catch (error) {
      if (!isRefusal(error)) throw error;
      platform.log('warn', `A kept file cannot be read: ${String(error)}`);
      return { picture: null, isUnreadable: true };
    }
  }

  return {
    useKept,

    /**
     * Looks into the folder again: somebody may have put a file there. Then it reads the pictures
     * that are not known yet, one after another, until `signal` says that nobody is looking any
     * more.
     */
    async read(session: CoreSession, signal: AbortSignal): Promise<void> {
      await inTurn(async () => {
        const found = await files().list();
        // What could not be read may have been replaced by now.
        const old = new Map(known().flatMap((it) => (it.isUnreadable ? [] : [[it.file.id, it]])));
        const all = found.map(
          (file) => old.get(file.id) ?? { file, name: documentName(file.name) },
        );
        useKept.setState({ all });
      });
      while (!signal.aborted) {
        // Looked for each time: one of them may get another name in the meantime.
        const next = known().find(({ picture }) => picture === undefined);
        if (!next) return;
        change(next.file.id, await lookOf(session, next.file));
      }
    },

    /** Its name may get a number, when there is one of that name already. */
    async add(
      session: CoreSession,
      name: string,
      bytes: Uint8Array,
      picture: Uint8Array | null,
    ): Promise<Kept> {
      const packed = await compressed({ session, platform, working: withJob }, name, bytes);
      return inTurn(async () => {
        const file = await files().add(name, packed);
        const added = {
          ...{ file, name: documentName(file.name), isUnreadable: false },
          picture: picture && addressOf(picture),
        };
        // Before the first look into the folder nobody knows what else is in it.
        const others = known().filter(({ file: { id } }) => id !== file.id);
        useKept.setState({ all: [...others, added] });
        return added;
      });
    },

    async rename({ file }: Kept, text: string): Promise<void> {
      const name = text.trim();
      if (!name) return;
      try {
        await inTurn(async () => {
          const renamed = await files().rename(file, name);
          change(file.id, { file: renamed, name: documentName(renamed.name) });
        });
      } catch (error) {
        showProblem(error);
      }
    },

    async remove({ file }: Kept): Promise<void> {
      try {
        await inTurn(async () => {
          await files().remove(file);
          useKept.setState({ all: known().filter((it) => it.file.id !== file.id) });
        });
      } catch (error) {
        showProblem(error);
      }
    },

    /** After a file could not be used: whether that is because it is damaged, which it then says. */
    isDamaged({ file }: Kept, error: unknown): boolean {
      const text = error instanceof CoreError ? error.messageKey : '';
      if (text.startsWith('error.file.')) change(file.id, { isUnreadable: true });
      return damaged.has(text);
    },
  };
}

const isRefusal = (error: unknown) =>
  error instanceof PlatformError || (error instanceof CoreError && !isCoreCrash(error));

/** Other addresses of bytes are not allowed in the app, see `csp` in `tauri.conf.json`. */
function addressOf(png: Uint8Array): string {
  let text = '';
  for (let from = 0; from < png.length; from += 8192) {
    text += String.fromCharCode(...png.subarray(from, from + 8192));
  }
  return `data:image/png;base64,${btoa(text)}`;
}
