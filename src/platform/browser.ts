import { browserLocks, createBrowserRecoveryStore, type PageLocks } from './browserRecovery';
import { createIndexedDbStore, type KeyValueStore } from './browserStore';
import { copyText } from './clipboard';
import { createCloseListeners } from './closing';
import { PlatformError } from './errors';
import { createQueues } from './queue';
import { createRecovery } from './recovery';
import { formatTitle } from './title';
import type {
  FileDropListener,
  FileFilter,
  FileRef,
  KeptFiles,
  Platform,
  RecentFile,
  UpdateSearch,
  UpdateState,
} from './types';

export const SETTINGS_KEY = 'polyfinch.settings';
export const PROGRESS_KEY = 'polyfinch.progress';
/** Plays the server with the newer versions: what a search finds, as JSON (`UpdateSearch`). */
export const UPDATE_KEY = 'polyfinch.update';
/** Plays the shell of an installed program, as JSON (`UpdateState`). */
export const UPDATE_STATE_KEY = 'polyfinch.updateState';
const MAX_RECENT_FILES = 20;
const MAX_LOG_LINES = 200;

type SettingsStorage = Pick<Storage, 'getItem' | 'setItem'>;

export interface PickedFile {
  readonly name: string;
  arrayBuffer(): Promise<ArrayBuffer>;
}

/** What the browser gives; the unit tests bring their own. */
export interface BrowserEnvironment {
  /** Plays the disk: `file/<name>` holds what was opened or saved last under that name. */
  items: KeyValueStore;
  locks: PageLocks;
  pickFile(filters: FileFilter[]): Promise<PickedFile | null>;
  download(name: string, bytes: Uint8Array<ArrayBuffer>): void;
}

const realBrowser = (): BrowserEnvironment => ({
  items: createIndexedDbStore('polyfinch'),
  locks: browserLocks,
  pickFile,
  download,
});

/**
 * The app in a plain browser: development, tests and screenshots. Opening is a file input and
 * saving is a download, which Playwright can supply and catch (`filechooser`, `download`).
 * A page never learns where a file is, so here a file is its name.
 *
 * Storage is passed as a function because merely touching `localStorage` throws
 * when the browser blocks it.
 */
export function createBrowserPlatform(
  getStorage: () => SettingsStorage = () => localStorage,
  environment: BrowserEnvironment = realBrowser(),
): Platform {
  const { items } = environment;
  const settings = createTextStore(getStorage, SETTINGS_KEY);
  const progress = createTextStore(getStorage, PROGRESS_KEY);
  const update = createTextStore(getStorage, UPDATE_KEY);
  const updateState = createTextStore(getStorage, UPDATE_STATE_KEY);
  let hasUnsavedWork = false;
  /** Only of this page: a browser has no file that outlives it. */
  const logLines: string[] = [];
  const chosenPlaces = new Set<string>();
  const inFileOrder = createQueues();
  const closeListeners = createCloseListeners();

  async function takeIn(picked: PickedFile): Promise<FileRef> {
    await items.set(`file/${picked.name}`, new Uint8Array(await picked.arrayBuffer()));
    return fileCalled(picked.name);
  }

  const readFile = (file: FileRef, limit = Infinity) =>
    inFileOrder(file.id, async () => {
      const bytes = await items.get(`file/${file.id}`);
      if (!(bytes instanceof Uint8Array)) throw new PlatformError('file.notFound', file.name);
      if (bytes.length > limit) throw new PlatformError('file.tooLarge', file.name);
      return { file, bytes };
    });

  const recentFiles = async () => ((await items.get('recent')) as RecentFile[] | undefined) ?? [];

  async function changeRecentFiles(change: (files: RecentFile[]) => RecentFile[]) {
    await inFileOrder('recent', async () => {
      await items.set('recent', change(await recentFiles()));
    });
  }

  /** Plays the folder for one kind of things that the user keeps; its name ends with a slash. */
  function createKeptFiles(folder: string): KeptFiles {
    const called = (name: string): FileRef => ({ id: `${folder}${name}`, name, path: '' });
    const list = async () => {
      const keys = await items.keys(`file/${folder}`);
      return keys.map((key) => called(key.slice(`file/${folder}`.length)));
    };
    /** `own` is not in its own way. Large and small letters are the same, as on the disk. */
    async function freeFile(name: string, own?: FileRef): Promise<FileRef> {
      const taken = (await list()).filter(({ id }) => id !== own?.id);
      const names = new Set(taken.map((file) => file.name.toLowerCase()));
      const plain = cleanName(name.trim()).slice(0, 80) || '_';
      for (let number = 1; ; number += 1) {
        const next = `${number === 1 ? plain : `${plain} ${String(number)}`}.polyfinch`;
        if (!names.has(next.toLowerCase())) return called(next);
      }
    }
    return {
      list,
      add: (name, bytes) =>
        inFileOrder(folder, async () => {
          const file = await freeFile(name);
          await items.set(`file/${file.id}`, bytes.slice());
          return file;
        }),
      rename: (file, name) =>
        inFileOrder(folder, async () => {
          const renamed = await freeFile(name, file);
          if (renamed.id === file.id) return file;
          const { bytes } = await readFile(file);
          await items.set(`file/${renamed.id}`, bytes);
          await items.deleteAll(`file/${file.id}`);
          return renamed;
        }),
      remove: (file) => inFileOrder(folder, () => items.deleteAll(`file/${file.id}`)),
    };
  }

  function askBeforeLeaving(event: BeforeUnloadEvent) {
    if (hasUnsavedWork) event.preventDefault();
  }

  return {
    kind: 'browser',
    readSettings: settings.read,
    writeSettings: settings.write,
    readProgress: progress.read,
    writeProgress: progress.write,
    log: (level, message) => {
      console[level](message);
      const time = new Date().toLocaleTimeString('sv');
      logLines.push(...`[${time}][${level.toUpperCase()}] ${message}`.split('\n'));
      logLines.splice(0, logLines.length - MAX_LOG_LINES);
    },
    readLog: () => Promise.resolve([...logLines]),

    openFile: async ({ filters, limit }) => {
      const picked = await environment.pickFile(filters);
      return picked && readFile(await takeIn(picked), limit);
    },
    readFile,
    chooseSavePlace: ({ filters, suggestedName }) => {
      const name = withExtension(cleanName(suggestedName), filters);
      chosenPlaces.add(name);
      return Promise.resolve(fileCalled(name));
    },
    saveFile: (file, bytes) =>
      inFileOrder(file.id, async () => {
        if (!chosenPlaces.has(file.id) && !/\.polyfinch$/i.test(file.name)) {
          throw new PlatformError('file.notAllowed', file.name);
        }
        const copy = bytes.slice();
        await items.set(`file/${file.id}`, copy);
        environment.download(file.name, copy);
      }),
    readBeside: async (_file, name) => {
      const bytes = await items.get(`file/${name}`);
      return bytes instanceof Uint8Array ? bytes : null;
    },
    // The browser itself puts a number behind a name that is taken.
    nameBeside: (_file, name) => Promise.resolve(name),
    saveBeside: async (_file, name, bytes) => {
      const copy = bytes.slice();
      await items.set(`file/${name}`, copy);
      environment.download(name, copy);
    },
    onFileDrop: (listener) =>
      listenForDrops({
        onHover: (isOver) => {
          listener.onHover(isOver);
        },
        onDrop: (picked, place) => {
          void Promise.all(picked.map(takeIn)).then((files) => {
            listener.onDrop(files, place);
          });
        },
      }),
    // Nothing outside a page can open a file in it.
    onFileOpen: () => () => undefined,
    recentFiles: {
      list: recentFiles,
      add: (file) =>
        changeRecentFiles((files) => {
          const others = files.filter((recent) => recent.file.id !== file.id);
          const added: RecentFile = { file, openedAt: Date.now(), state: 'available' };
          return [added, ...others].slice(0, MAX_RECENT_FILES);
        }),
      remove: (file) =>
        changeRecentFiles((files) => files.filter((recent) => recent.file.id !== file.id)),
    },
    savedShapes: createKeptFiles('shapes/'),
    savedMaterials: createKeptFiles('materials/'),
    recovery: createRecovery(createBrowserRecoveryStore(items, environment.locks)),
    copyText,

    setTitle: (state) => {
      document.title = formatTitle(state);
      hasUnsavedWork = state?.unsaved ?? false;
      // Adding the same function again changes nothing.
      window.addEventListener('beforeunload', askBeforeLeaving);
    },
    onCloseRequest: (listener) => closeListeners.add(listener),
    // A page cannot close itself, so the answer is all there is.
    requestClose: () => closeListeners.ask(),
    updates: {
      state: async () => {
        const state = await updateState.read();
        return state === null
          ? { byHand: false, missed: null }
          : (JSON.parse(state) as UpdateState);
      },
      search: async () => {
        const found = await update.read();
        return found === null ? { kind: 'notInstalled' } : (JSON.parse(found) as UpdateSearch);
      },
      plan: () => Promise.resolve(),
      restart: () => closeListeners.ask(),
    },
  };
}

const fileCalled = (name: string): FileRef => ({ id: name, name, path: '' });

const cleanName = (text: string) => text.replace(/[<>:"/\\|?*]/g, '_');

function withExtension(name: string, filters: FileFilter[]): string {
  const known = filters.flatMap((filter) => filter.extensions);
  const lower = name.toLowerCase();
  const isKnown = known.some((extension) => lower.endsWith(`.${extension.toLowerCase()}`));
  return isKnown || known[0] === undefined ? name : `${name}.${known[0]}`;
}

function pickFile(filters: FileFilter[]): Promise<PickedFile | null> {
  return new Promise((resolve) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = filters
      .flatMap((filter) => filter.extensions.map((extension) => `.${extension}`))
      .join(',');
    input.addEventListener('change', () => {
      resolve(input.files?.[0] ?? null);
    });
    input.addEventListener('cancel', () => {
      resolve(null);
    });
    input.click();
  });
}

function download(name: string, bytes: Uint8Array<ArrayBuffer>): void {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([bytes]));
  link.download = name;
  link.click();
  // Not at once: the browser reads the address only after this function has returned.
  setTimeout(() => {
    URL.revokeObjectURL(link.href);
  }, 10_000);
}

type DropListener = Pick<FileDropListener, 'onHover'> & {
  onDrop(files: PickedFile[], place: { x: number; y: number }): void;
};

/** The desktop app gets drops from the shell instead, because only that one knows the paths. */
function listenForDrops(listener: DropListener): () => void {
  const hasFiles = (event: DragEvent) => event.dataTransfer?.types.includes('Files') ?? false;
  const onDragEnter = (event: DragEvent) => {
    // Without a related element the pointer comes from outside the page.
    if (hasFiles(event) && !event.relatedTarget) listener.onHover(true);
  };
  const onDragLeave = (event: DragEvent) => {
    if (hasFiles(event) && !event.relatedTarget) listener.onHover(false);
  };
  const onDragOver = (event: DragEvent) => {
    // Allows the drop; otherwise the browser would open the file instead of the app.
    if (hasFiles(event)) event.preventDefault();
  };
  const onDropped = (event: DragEvent) => {
    if (!event.dataTransfer || !hasFiles(event)) return;
    event.preventDefault();
    listener.onHover(false);
    listener.onDrop([...event.dataTransfer.files], { x: event.clientX, y: event.clientY });
  };
  window.addEventListener('dragenter', onDragEnter);
  window.addEventListener('dragleave', onDragLeave);
  window.addEventListener('dragover', onDragOver);
  window.addEventListener('drop', onDropped);
  return () => {
    window.removeEventListener('dragenter', onDragEnter);
    window.removeEventListener('dragleave', onDragLeave);
    window.removeEventListener('dragover', onDragOver);
    window.removeEventListener('drop', onDropped);
  };
}

/** A short text under a key of `localStorage`. */
function createTextStore(getStorage: () => SettingsStorage, key: string) {
  // What storage refused to keep; it then lives as long as the page does.
  let unsaved: string | null = null;
  return {
    read: (): Promise<string | null> => {
      if (unsaved !== null) return Promise.resolve(unsaved);
      try {
        return Promise.resolve(getStorage().getItem(key));
      } catch {
        return Promise.resolve(null);
      }
    },
    write: (contents: string): Promise<void> => {
      try {
        getStorage().setItem(key, contents);
        unsaved = null;
      } catch {
        unsaved = contents;
      }
      return Promise.resolve();
    },
  };
}
