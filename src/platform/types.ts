/** Everything the interface may ask from the operating system. */

export type LogLevel = 'debug' | 'info' | 'warn' | 'error';

/** One line in the list of file kinds of a dialog. */
export interface FileFilter {
  /** Translated, for the user. */
  label: string;
  /** Without a dot. The first ending of the first filter is added to a name without one. */
  extensions: string[];
}

/**
 * A file the user gave to the app. `id` is a ticket that only works while the app is running;
 * keep the object, not the path. The same file always has the same id.
 */
export interface FileRef {
  readonly id: string;
  /** With its ending: `chair.polyfinch`. */
  readonly name: string;
  /** For showing it to the user. Empty in a browser, which does not tell. */
  readonly path: string;
}

export interface OpenedFile {
  file: FileRef;
  bytes: Uint8Array;
}

export interface OpenOptions {
  /** Of the dialog. */
  title: string;
  filters: FileFilter[];
  /** A file with more bytes is refused as `file.tooLarge` before it is read. */
  limit?: number;
}

export interface SaveOptions {
  /** Of the dialog. */
  title: string;
  filters: FileFilter[];
  /** Any text; characters that a file name cannot have are replaced. */
  suggestedName: string;
  /** Start the dialog in the folder of this file. */
  near?: FileRef;
}

export interface FileDropListener {
  /** Files are being held over the window (true), or no longer (false, also after a drop). */
  onHover(isOver: boolean): void;
  /**
   * Look at the names first, then call `readFile` for the ones the app can use. `place` is where
   * they were let go, in CSS pixels of the window.
   */
  onDrop(files: FileRef[], place: { x: number; y: number }): void;
}

export interface RecentFile {
  file: FileRef;
  /** Milliseconds since 1970. */
  openedAt: number;
  /** `unknown`: the drive did not answer quickly enough; try to open it. */
  state: 'available' | 'missing' | 'unknown';
}

export interface RecentFiles {
  /** Newest first. Answers within about a third of a second, however slow a drive is. */
  list(): Promise<RecentFile[]>;
  /** Call it when a file was opened or saved successfully. */
  add(file: FileRef): Promise<void>;
  remove(file: FileRef): Promise<void>;
}

/**
 * What the user keeps for all projects, "My Shapes" or "My Materials": each is a `.polyfinch` file
 * in a folder of the app, called what the user calls it. `readFile` reads one.
 */
export interface KeptFiles {
  /** In no particular order. Somebody may have put a file there that cannot be read. */
  list(): Promise<FileRef[]>;
  /** `name` can be any text. Never replaces anything: a second one of that name gets a number. */
  add(name: string, bytes: Uint8Array): Promise<FileRef>;
  /** Gives the file under its new name, with the same rules; the old one is not there any more. */
  rename(file: FileRef, name: string): Promise<FileRef>;
  remove(file: FileRef): Promise<void>;
}

/** Work that was not saved when the app ended, found at the next start. */
export interface RecoveryEntry {
  readonly id: string;
  /** What `start` was given. */
  readonly name: string;
  /** The user's own file that the work belongs to, or null when it was never saved. */
  readonly file: FileRef | null;
  /** When the last change was kept, in milliseconds since 1970. */
  readonly savedAt: number;
  readonly hasAutosave: boolean;
}

export interface RecoveredWork {
  /** Null: the journal continues `file` as it was last saved, or an empty document. */
  autosave: Uint8Array | null;
  /** Everything that happened after the autosave, oldest first. */
  journal: string[];
}

/**
 * Keeps unsaved work in the app's own folder, never in the user's file. Each window has its own
 * place, so several windows or programs do not disturb each other.
 *
 * The order of a session: `start` after new, open and every successful save · `appendJournal`
 * for every change · `writeAutosave` from time to time · `clear` when the user gives the work up.
 */
export interface Recovery {
  /** Begins again with nothing to recover: the document now is what `file` contains. */
  start(document: { name: string; file: FileRef | null }): Promise<void>;
  /** Nothing is left that the user would want back. */
  clear(): Promise<void>;
  /**
   * The whole document as it is now. Lines appended after this call belong after it, also while
   * it is still being written. Do not change the bytes before it has finished.
   */
  writeAutosave(bytes: Uint8Array): Promise<void>;
  /**
   * One line of text without line breaks. A line that could not be written is kept and written
   * before the next one, so the journal never has a gap; the promise still rejects.
   */
  appendJournal(line: string): Promise<void>;

  /** Newest first. Work of windows that are still open is not listed. */
  list(): Promise<RecoveryEntry[]>;
  read(entry: RecoveryEntry): Promise<RecoveredWork>;
  /** After recovering, first give the work a new home (`start`, `writeAutosave`), then remove. */
  remove(entry: RecoveryEntry): Promise<void>;
}

export type FileOpenListener = (file: FileRef) => void;
export type CloseAnswer = 'close' | 'stay';
export type CloseListener = () => CloseAnswer | Promise<CloseAnswer>;

export interface Platform {
  readonly kind: 'tauri' | 'browser';
  /** Raw contents of the settings file, or null when there is none yet. */
  readSettings(): Promise<string | null>;
  writeSettings(contents: string): Promise<void>;
  /** The same for how far the user is with the lessons. */
  readProgress(): Promise<string | null>;
  writeProgress(contents: string): Promise<void>;
  log(level: LogLevel, message: string): void;
  /**
   * The last lines of the log, oldest first. They may contain the names of files and people: clean
   * them before anybody else can read them.
   */
  readLog(): Promise<string[]>;

  // Files. Everything here rejects with a `PlatformError`, whose code is also an i18n key.

  /** Shows the "Open" dialog. Null when the user cancelled. */
  openFile(options: OpenOptions): Promise<OpenedFile | null>;
  /**
   * Reads a file again: a recent one, a dropped one, or one that was opened before. One with more
   * than `limit` bytes is refused as `file.tooLarge` before it is read.
   */
  readFile(file: FileRef, limit?: number): Promise<OpenedFile>;
  /** Shows the "Save as" dialog and writes nothing yet. Null when the user cancelled. */
  chooseSavePlace(options: SaveOptions): Promise<FileRef | null>;
  /**
   * Replaces the file in one step; after an error the old one is still whole. Allowed for places
   * from `chooseSavePlace` and for `.polyfinch` files, which also keep their previous version
   * as `.polyfinch.bak`. Do not change the bytes before it has finished.
   */
  saveFile(file: FileRef, bytes: Uint8Array): Promise<void>;
  /**
   * A file that a model mentions, out of the same folder: the `.mtl` with the materials of an
   * `.obj`; no other kind is allowed. Null when there is none. A browser only knows it when the user
   * gave it to the page as well.
   */
  readBeside(file: FileRef, name: string): Promise<Uint8Array | null>;
  /**
   * What such a file can be called next to the model at this place from `chooseSavePlace`: `name`,
   * or the same with a number when somebody else's file is there.
   */
  nameBeside(file: FileRef, name: string): Promise<string>;
  /** Writes it under the name from `nameBeside`. */
  saveBeside(file: FileRef, name: string, bytes: Uint8Array): Promise<void>;
  /** Files dragged from the desktop onto the window. Returns a function that stops listening. */
  onFileDrop(listener: FileDropListener): () => void;
  /**
   * A `.polyfinch` file that was opened outside, for example with a double click in the Explorer:
   * the one the app was started with, and later ones while it is running. Returns a function that
   * stops listening.
   */
  onFileOpen(listener: FileOpenListener): () => void;
  readonly recentFiles: RecentFiles;
  readonly savedShapes: KeptFiles;
  readonly savedMaterials: KeptFiles;
  readonly recovery: Recovery;

  // Clipboard

  /**
   * Puts a text there for other programs, in place of what was there. Only possible right after a
   * click or a key.
   */
  copyText(text: string): Promise<void>;

  // Window

  /** `null` shows only the name of the app. `unsaved` also makes a browser ask before leaving. */
  setTitle(document: { name: string; unsaved: boolean } | null): void;
  /**
   * Asked when the user wants to close the window, for example to show "unsaved changes". All
   * listeners are asked one after another until one says "stay". Answering "close" does not
   * delete recovery data; call `recovery.clear()` first when the user gives the changes up.
   * Returns a function that stops listening.
   *
   * Browsers do not wait for an answer: there the listeners are only asked by `requestClose`.
   */
  onCloseRequest(listener: CloseListener): () => void;
  /** Does what the window's close button does. Gives "stay" when a listener objected. */
  requestClose(): Promise<CloseAnswer>;

  readonly updates: Updates;
}

/** What came out of the search; the names are a contract with `src-tauri/src/updates.rs`. */
export type UpdateSearch =
  /**
   * Downloaded. It is installed when the program closes; with `byHand` only by `restart`, because
   * the system asks for a password then (a `.deb` in Linux).
   */
  | { kind: 'ready'; version: string; byHand?: boolean }
  | {
      kind:
        | 'upToDate'
        /** The server could not be reached. */
        | 'offline'
        | 'failed'
        /** This copy cannot be replaced: a browser, or a program without the setup file. */
        | 'notInstalled';
    };

/** What is known before a search; the names are a contract with `src-tauri/src/updates.rs`. */
export interface UpdateState {
  /** Nothing is installed when the program closes: the system would ask for a password then. */
  byHand: boolean;
  /** Was to be installed when the program ended, and is not there. */
  missed: MissedUpdate | null;
}

export interface MissedUpdate {
  version: string;
  /** Nothing is broken: the user has closed the window that asks for the password. */
  noPassword: boolean;
}

/** Newer versions of the program. The only thing that ever uses the network. */
export interface Updates {
  /** Ask once, at the start: a missed version is told only once. Never rejects. */
  state(): Promise<UpdateState>;
  /** Looks for a newer version and downloads it, which may take minutes. Never rejects. */
  search(): Promise<UpdateSearch>;
  /** What happens to a version that is ready; `whenClosed` until something else is said. */
  plan(plan: 'whenClosed' | 'never'): Promise<void>;
  /**
   * Closes the program like `requestClose`, installs the version that is ready, and starts it.
   * Gives "stay" when a listener objected; the version then waits as before.
   */
  restart(): Promise<CloseAnswer>;
}
