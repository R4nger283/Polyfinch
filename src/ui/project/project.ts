import type {
  CloseAnswer,
  FileFilter,
  FileRef,
  OpenedFile,
  Platform,
  RecoveryEntry,
} from '../../platform';
import type { CoreSession, JobControl } from '../../session';
import { compressed } from '../jobs/compressed';
import { createJournalKeeper, type OpenDocument } from './journalKeeper';

export interface ProjectState extends OpenDocument {
  /** Something is not in the user's file yet. */
  modified: boolean;
}

export type UnsavedAnswer = 'save' | 'discard' | 'cancel';

/** Begun from nothing, or with something in it. */
export type Replaced = 'new' | 'opened';

export interface ProjectOptions {
  session: CoreSession;
  platform: Pick<
    Platform,
    'openFile' | 'readFile' | 'chooseSavePlace' | 'saveFile' | 'recentFiles' | 'recovery' | 'log'
  >;
  /** In the language of the moment. */
  texts(): { untitled: string; open: string; saveAs: string; filters: FileFilter[] };
  /** A small picture for the file; null when there is none. */
  picture(): Promise<Uint8Array | null>;
  askUnsaved(name: string): Promise<UnsavedAnswer>;
  /** Carries out work that may take a while, and shows that. */
  working<T>(
    kind: 'opening' | 'saving',
    name: string,
    work: (control: JobControl) => Promise<T>,
  ): Promise<T>;
  onState(state: ProjectState): void;
  /** Another model is open now, and what suited the last one does not suit it. */
  onReplaced(how: Replaced): void;
  onSaved(name: string): void;
  onProblem(error: unknown): void;
  /** Unsaved work can no longer be kept for the case of a crash. */
  onNotKept(): void;
}

/**
 * The document as a file: new, open, save, and what must not get lost. Only one of the actions
 * runs at a time; another one that is asked for in the meantime does nothing. None of them
 * rejects: problems go to `onProblem`, and the document stays as it was.
 */
export interface Project {
  begin(): Promise<void>;
  /**
   * Begins with a document that the program brings along, such as the scene of a lesson. It is in
   * no file of the user, so the first save asks for a place. False when the user would rather keep
   * the open document, or when the new one cannot be read. Without a `name` it is untitled.
   */
  beginWith(read: () => Promise<Uint8Array>, name?: string): Promise<boolean>;
  open(): Promise<void>;
  /** A recent file or one that was dropped on the window. */
  openFile(file: FileRef): Promise<void>;
  /**
   * A file that was opened outside the window. Nothing on the screen shows that something else is
   * still running, so unlike the others this one waits for its turn instead of doing nothing.
   */
  openFromOutside(file: FileRef): Promise<void>;
  /** False when nothing was saved, for whatever reason. */
  save(): Promise<boolean>;
  saveAs(): Promise<boolean>;
  /** Waits for the action that runs, asks about unsaved changes and forgets the recovery data when the window may close. */
  close(): Promise<CloseAnswer>;
  recover(entry: RecoveryEntry): Promise<boolean>;
  autosave(): Promise<void>;
  dispose(): void;
}

const isProjectFile = (name: string) => /\.polyfinch$/i.test(name);
/** `chair.polyfinch` and its backup `chair.polyfinch.bak` are both called "chair". */
export const documentName = (name: string) => name.replace(/\.polyfinch(\.bak)?$/i, '');

export function createProject(options: ProjectOptions): Project {
  const { session, platform } = options;
  let current: OpenDocument = { name: options.texts().untitled, file: null };
  let running: Promise<unknown> | null = null;
  let isReplacing = false;
  let keepsFailing = false;

  const keeper = createJournalKeeper(session, platform.recovery, (error) => {
    platform.log('error', `Recovery data could not be written: ${String(error)}`);
    // Once is enough: the next change would only bring the same message again.
    if (!keepsFailing) options.onNotKept();
    keepsFailing = true;
  });

  function tellState() {
    options.onState({ ...current, modified: session.isModified() });
  }
  function enter(document: OpenDocument, base: Uint8Array | null = null) {
    current = document;
    keepsFailing = false;
    keeper.begin(document, base);
    tellState();
  }
  /** Lines of the new document must not land behind those of the old one. */
  function replace(how: Replaced, action: () => void) {
    isReplacing = true;
    try {
      action();
    } finally {
      isReplacing = false;
    }
    options.onReplaced(how);
  }

  async function run<T>(action: () => Promise<T>, otherwise: T): Promise<T> {
    if (running) return otherwise;
    const work = action()
      .catch((error: unknown) => {
        options.onProblem(error);
        return otherwise;
      })
      .finally(() => {
        running = null;
      });
    running = work;
    return work;
  }

  async function mayLeave(): Promise<boolean> {
    if (!session.isModified()) return true;
    const answer = await options.askUnsaved(current.name);
    return answer === 'save' ? save(current.file) : answer === 'discard';
  }

  async function load({ bytes: packed, file }: OpenedFile) {
    const bytes = await options.working('opening', file.name, (control) =>
      session.jobs.loosen(packed, control),
    );
    replace('opened', () => {
      session.open(bytes);
      // Saving must not write into a backup, so the document has no file until "save as".
      if (!isProjectFile(file.name)) session.markUnsaved();
    });
    const isOwnFile = isProjectFile(file.name);
    const document = { name: documentName(file.name), file: isOwnFile ? file : null };
    enter(document, isOwnFile ? null : bytes);
    if (current.file) remember(file);
  }

  /** The list is a convenience; trouble with it must not look like trouble with the file. */
  function remember(file: FileRef) {
    platform.recentFiles.add(file).catch((error: unknown) => {
      platform.log('warn', `Recent files could not be written: ${String(error)}`);
    });
  }

  async function save(place: FileRef | null): Promise<boolean> {
    const { saveAs: title, filters } = options.texts();
    const near = current.file ? { near: current.file } : {};
    const suggestedName = current.name;
    const file =
      place ?? (await platform.chooseSavePlace({ title, filters, suggestedName, ...near }));
    if (!file) return false;
    const document = { name: documentName(file.name), file };
    // A picture must never be the reason why somebody cannot save.
    const thumbnail = await options.picture().catch(() => null);
    await keeper.save(document, thumbnail, async (bytes) => {
      await platform.saveFile(file, await compressed(options, file.name, bytes));
    });
    current = document;
    tellState();
    remember(file);
    options.onSaved(document.name);
    return true;
  }

  const unsubscribe = session.subscribe(({ kind }) => {
    if (kind === 'preview' || isReplacing) return;
    keeper.follow();
    tellState();
  });
  enter(current);

  return {
    begin: () =>
      run(async () => {
        if (!(await mayLeave())) return;
        replace('new', () => {
          session.begin();
        });
        enter({ name: options.texts().untitled, file: null });
      }, undefined),
    beginWith: (read, name = options.texts().untitled) =>
      run(async () => {
        // Read first: nobody should answer a question for something that then does not come.
        const bytes = await read();
        if (!(await mayLeave())) return false;
        replace('opened', () => {
          session.open(bytes);
        });
        enter({ name, file: null }, bytes);
        return true;
      }, false),
    open: () =>
      run(async () => {
        // Asked first: choosing a file and then losing it to a "cancel" would be annoying.
        if (!(await mayLeave())) return;
        const { open: title, filters } = options.texts();
        const opened = await platform.openFile({ title, filters });
        if (opened) await load(opened);
      }, undefined),
    openFile: (file) =>
      run(async () => {
        if (await mayLeave()) await load(await platform.readFile(file));
      }, undefined),
    async openFromOutside(file) {
      while (running) await running;
      // The window is in front now, and that is all there is to do.
      if (current.file?.id === file.id) return;
      await run(async () => {
        if (await mayLeave()) await load(await platform.readFile(file));
      }, undefined);
    },
    save: () => run(() => save(current.file), false),
    saveAs: () => run(() => save(null), false),
    async close() {
      // "Stay" without a word would look like a broken window. While this waits, the window can
      // still be closed by force: the platform allows that when an answer takes too long.
      while (running) await running;
      return run(async (): Promise<CloseAnswer> => {
        if (!(await mayLeave())) return 'stay';
        await platform.recovery.clear().catch((error: unknown) => {
          platform.log('warn', `Recovery data stays: ${String(error)}`);
        });
        return 'close';
      }, 'stay');
    },
    recover: (entry) =>
      run(async () => {
        if (!(await mayLeave())) return false;
        const { autosave, journal } = await platform.recovery.read(entry);
        const start = autosave ?? (entry.file && (await platform.readFile(entry.file)).bytes);
        replace('opened', () => {
          const { restored, lost } = session.recover(start, journal.join('\n'));
          platform.log('info', `Recovered ${String(restored)} steps, lost ${String(lost)}`);
          if (autosave) session.markUnsaved();
        });
        enter({ name: entry.name, file: entry.file });
        // The work needs a new home before the old one goes.
        await keeper.autosave();
        await platform.recovery.remove(entry);
        return true;
      }, false),
    autosave: () => keeper.autosave().catch(onAutosaveProblem),
    dispose: unsubscribe,
  };

  function onAutosaveProblem(error: unknown) {
    platform.log('warn', `Automatic copy failed, the journal goes on: ${String(error)}`);
  }
}
