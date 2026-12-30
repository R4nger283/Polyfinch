import { Channel, invoke, type InvokeArgs, type InvokeOptions } from '@tauri-apps/api/core';
import { copyText } from './clipboard';
import { createCloseListeners } from './closing';
import { toPlatformError } from './errors';
import { createQueues } from './queue';
import { createRecovery, type RecoveryStore } from './recovery';
import { formatTitle } from './title';
import type {
  FileDropListener,
  FileOpenListener,
  FileRef,
  KeptFiles,
  Platform,
  RecentFile,
  RecoveryEntry,
  UpdateSearch,
  UpdateState,
} from './types';

/** What the shell sends without being asked: `WindowMessage` in src-tauri/src/closing.rs. */
type WindowMessage =
  | { kind: 'closeRequested' | 'dragEntered' | 'dragLeft' }
  | { kind: 'filesDropped'; files: FileRef[]; place: [x: number, y: number] }
  | { kind: 'fileOpened'; file: FileRef }
  | { kind: 'pinched'; x: number; y: number; delta: number };

/**
 * Bytes travel in pieces of this size, in both directions: handing one over blocks the window for
 * about 10 ms per megabyte, and it has to stay usable in between.
 */
const PIECE_BYTES = 2 * 1024 * 1024;

/** Bytes that wait in the shell until the page has fetched them. */
interface Parcel {
  number: number;
  size: number;
}

/** Linux only: elsewhere the web view sends this event by itself. */
function dispatchPinch({ x, y, delta }: { x: number; y: number; delta: number }) {
  const event = new WheelEvent('wheel', {
    clientX: x,
    clientY: y,
    deltaY: delta,
    ctrlKey: true,
    bubbles: true,
    cancelable: true,
  });
  document.elementFromPoint(x, y)?.dispatchEvent(event);
}

/** The real desktop app; the commands live in src-tauri/src/commands.rs. */
export function createTauriPlatform(): Platform {
  const inFileOrder = createQueues();
  const closeListeners = createCloseListeners();
  const dropListeners = new Set<FileDropListener>();
  const openListeners = new Set<FileOpenListener>();
  /** Arrived while nobody was listening, because the interface was still starting. */
  let unopened: FileRef | null = null;
  const writing = new Set<Promise<unknown>>();
  let uploads = 0;

  /** Remembers a write until it has ended, because closing the window would cut it off. */
  function untilWritten<T>(write: Promise<T>): Promise<T> {
    const forget = () => writing.delete(write);
    writing.add(write);
    write.then(forget, forget);
    return write;
  }

  async function close() {
    // What a browser does before a page goes away. The web view does it too, but by then the
    // window is gone and nothing that the page still sends arrives (measured: a setting that
    // was changed just before closing got lost).
    window.dispatchEvent(new Event('pagehide'));
    await new Promise((resolve) => setTimeout(resolve));
    while (writing.size > 0) await Promise.allSettled(writing);
    await call('answer_close', { answer: 'close' });
  }

  async function onCloseRequested() {
    // At once, whatever the listeners do: silence would mean that the page hangs.
    void call('answer_close', { answer: 'asking' });
    if ((await closeListeners.ask()) === 'close') await close();
    else await call('answer_close', { answer: 'stay' });
  }

  const messages = new Channel<WindowMessage>((message) => {
    switch (message.kind) {
      case 'closeRequested':
        void onCloseRequested();
        break;
      case 'dragEntered':
      case 'dragLeft':
        for (const listener of dropListeners) listener.onHover(message.kind === 'dragEntered');
        break;
      case 'filesDropped':
        for (const listener of dropListeners) {
          listener.onHover(false);
          const [x, y] = message.place;
          listener.onDrop(message.files, { x, y });
        }
        break;
      case 'fileOpened':
        if (openListeners.size === 0) unopened = message.file;
        for (const listener of openListeners) listener(message.file);
        break;
      case 'pinched':
        dispatchPinch(message);
    }
  });
  void call('watch_window', { channel: messages });

  /** Gives the number under which the shell keeps the bytes until a command takes them. */
  async function send(bytes: Uint8Array): Promise<number> {
    const upload = ++uploads;
    // An empty file is one empty piece.
    for (let offset = 0; offset === 0 || offset < bytes.length; offset += PIECE_BYTES) {
      const piece = bytes.subarray(offset, offset + PIECE_BYTES);
      const headers = { 'polyfinch-upload': `${upload}`, 'polyfinch-offset': `${offset}` };
      await call('send_bytes', piece, { headers });
    }
    return upload;
  }

  /** The folder of the shell for one kind of things that the user keeps. */
  const createKeptFiles = (kind: 'shapes' | 'materials'): KeptFiles => ({
    list: () => call<FileRef[]>('list_kept', { kind }),
    add: (name, bytes) =>
      untilWritten(send(bytes).then((upload) => call<FileRef>('add_kept', { kind, name, upload }))),
    rename: ({ id }, name) => untilWritten(call<FileRef>('rename_kept', { kind, id, name })),
    remove: ({ id }) => untilWritten(call<void>('remove_kept', { kind, id })),
  });

  const store: RecoveryStore = {
    start: (document) =>
      untilWritten(
        call('start_recovery', {
          document: document && { name: document.name, file: document.file?.id ?? null },
        }),
      ),
    writeAutosave: (generation, bytes) =>
      untilWritten(send(bytes).then((upload) => call('write_autosave', { generation, upload }))),
    appendJournal: (generation, first, lines) =>
      untilWritten(call('append_journal', { generation, first, lines })),
    list: () => call<RecoveryEntry[]>('list_recovery'),
    readAutosave: async (id) => {
      const parcel = await call<Parcel | null>('read_autosave', { id });
      return parcel && receive(parcel);
    },
    readJournal: (id) => call<string[]>('read_journal', { id }),
    remove: (id) => call('remove_recovery', { id }),
  };

  const readFile = (file: FileRef, limit?: number) =>
    inFileOrder(file.id, async () => ({
      file,
      bytes: await receive(await call<Parcel>('read_file', { id: file.id, limit })),
    }));

  return {
    kind: 'tauri',
    readSettings: () => invoke<string | null>('read_settings'),
    writeSettings: (contents) => untilWritten(invoke<void>('write_settings', { contents })),
    readProgress: () => invoke<string | null>('read_progress'),
    writeProgress: (contents) => untilWritten(invoke<void>('write_progress', { contents })),
    log: (level, message) => {
      // A failed log line has nowhere to go: reporting it would only fail again.
      invoke('write_log', { level, message }).catch(() => undefined);
    },
    readLog: () => call<string[]>('read_log'),

    openFile: async ({ title, filters, limit }) => {
      const file = await call<FileRef | null>('choose_file_to_open', { title, filters });
      return file && readFile(file, limit);
    },
    readFile,
    chooseSavePlace: ({ title, filters, suggestedName, near }) =>
      call<FileRef | null>('choose_save_place', {
        title,
        filters,
        suggestedName,
        near: near?.id ?? null,
      }),
    saveFile: (file, bytes) =>
      untilWritten(
        inFileOrder(file.id, async () => {
          await call('save_file', { id: file.id, upload: await send(bytes) });
        }),
      ),
    readBeside: async ({ id }, name) => {
      const parcel = await call<Parcel | null>('read_beside', { id, name });
      return parcel && receive(parcel);
    },
    nameBeside: ({ id }, name) => call<string>('name_beside', { id, name }),
    saveBeside: ({ id }, name, bytes) =>
      untilWritten(send(bytes).then((upload) => call('save_beside', { id, name, upload }))),
    onFileDrop: (listener) => {
      dropListeners.add(listener);
      return () => void dropListeners.delete(listener);
    },
    onFileOpen: (listener) => {
      openListeners.add(listener);
      const waiting = unopened;
      unopened = null;
      if (waiting) listener(waiting);
      return () => void openListeners.delete(listener);
    },
    recentFiles: {
      list: () => call<RecentFile[]>('list_recent_files'),
      add: ({ id }) => untilWritten(call<void>('add_recent_file', { id })),
      remove: ({ id }) => untilWritten(call<void>('remove_recent_file', { id })),
    },
    savedShapes: createKeptFiles('shapes'),
    savedMaterials: createKeptFiles('materials'),
    recovery: createRecovery(store),
    copyText,

    setTitle: (state) => {
      const title = formatTitle(state);
      document.title = title;
      void call('set_window_title', { title });
    },
    onCloseRequest: (listener) => closeListeners.add(listener),
    requestClose: async () => {
      const answer = await closeListeners.ask();
      if (answer === 'close') await close();
      return answer;
    },
    updates: {
      state: () =>
        call<UpdateState>('read_update_state').catch(() => ({ byHand: false, missed: null })),
      search: () =>
        call<UpdateSearch>('search_update').catch((): UpdateSearch => ({ kind: 'failed' })),
      plan: (plan) => call('plan_update', { plan }),
      restart: async () => {
        const answer = await closeListeners.ask();
        if (answer === 'close') {
          await call('plan_update', { plan: 'restart' });
          await close();
        }
        return answer;
      },
    },
  };
}

async function call<T = void>(
  command: string,
  args?: InvokeArgs,
  options?: InvokeOptions,
): Promise<T> {
  try {
    return await invoke<T>(command, args, options);
  } catch (error) {
    throw toPlatformError(error);
  }
}

async function receive({ number, size }: Parcel): Promise<Uint8Array> {
  const bytes = new Uint8Array(size);
  for (let offset = 0; offset < size;) {
    // Numbers instead of a buffer arrive when Tauri had to fall back to its slow way of talking.
    const answer = await call<ArrayBuffer | number[]>('receive_bytes', { number, offset });
    const piece = new Uint8Array(answer);
    bytes.set(piece, offset);
    offset += piece.length;
  }
  return bytes;
}
