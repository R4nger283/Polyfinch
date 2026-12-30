import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PlatformError } from './errors';
import { createTauriPlatform } from './tauri';
import type { FileRef } from './types';

interface Call {
  command: string;
  args: unknown;
  headers?: Record<string, string>;
}

/** Plays the Rust side. */
interface Shell {
  calls: Call[];
  answers: Record<string, () => unknown>;
  /** Calls the page without being asked. */
  send: (message: unknown) => void;
}

const shell = vi.hoisted((): Shell => ({ calls: [], answers: {}, send: () => undefined }));

vi.mock('@tauri-apps/api/core', () => ({
  Channel: class {
    constructor(onMessage: (message: unknown) => void) {
      shell.send = onMessage;
    }
  },
  invoke: async (command: string, args: unknown, options?: Pick<Call, 'headers'>) => {
    shell.calls.push({ command, args, ...options });
    return (await shell.answers[command]?.()) ?? null;
  },
}));

const chair: FileRef = { id: '4', name: 'chair.polyfinch', path: 'C:\\chair.polyfinch' };
const filters = [{ label: 'Polyfinch', extensions: ['polyfinch'] }];
const sent = (command: string) => shell.calls.filter((call) => call.command === command);
const pause = () => new Promise((resolve) => setTimeout(resolve));

beforeEach(() => {
  shell.calls = [];
  shell.answers = {};
  vi.stubGlobal('document', { title: '' });
  vi.stubGlobal('window', new EventTarget());
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('a file opened outside the app', () => {
  it('waits until the interface listens, and arrives once', () => {
    const platform = createTauriPlatform();
    shell.send({ kind: 'fileOpened', file: chair });
    const opened: FileRef[] = [];
    const stop = platform.onFileOpen((file) => opened.push(file));
    expect(opened).toEqual([chair]);
    platform.onFileOpen((file) => opened.push(file))();
    expect(opened).toHaveLength(1);
    shell.send({ kind: 'fileOpened', file: chair });
    expect(opened).toHaveLength(2);
    stop();
  });
});

it('reads the end of the log, and says why when that fails', async () => {
  shell.answers = { read_log: () => ['one', 'two'] };
  expect(await createTauriPlatform().readLog()).toEqual(['one', 'two']);
  shell.answers = {
    read_log: () => {
      throw { code: 'file.noPermission', detail: 'why' } as unknown as Error;
    },
  };
  await expect(createTauriPlatform().readLog()).rejects.toMatchObject({
    code: 'file.noPermission',
  });
});

describe('files', () => {
  it('opens with the bytes of the chosen file', async () => {
    shell.answers = {
      choose_file_to_open: () => chair,
      read_file: () => ({ number: 8, size: 5 }),
      receive_bytes: () =>
        Uint8Array.of(...(sent('receive_bytes').length > 1 ? [4, 5] : [1, 2, 3])).buffer,
    };
    const opened = await createTauriPlatform().openFile({ title: 'Aç', filters });
    expect(opened).toEqual({ file: chair, bytes: Uint8Array.of(1, 2, 3, 4, 5) });
    expect(sent('choose_file_to_open')[0]?.args).toEqual({ title: 'Aç', filters });
    expect(sent('read_file')[0]?.args).toEqual({ id: '4' });
    expect(sent('receive_bytes').map((call) => call.args)).toEqual([
      { number: 8, offset: 0 },
      { number: 8, offset: 3 },
    ]);
  });

  it('tells the shell how much the page wants at most, before anything is read', async () => {
    shell.answers = {
      choose_file_to_open: () => chair,
      read_file: () => Promise.reject(new PlatformError('file.tooLarge', 'chair')),
    };
    const platform = createTauriPlatform();
    const tooLarge = { code: 'file.tooLarge' };
    await expect(platform.openFile({ title: '', filters, limit: 20 })).rejects.toMatchObject(
      tooLarge,
    );
    await expect(platform.readFile(chair, 30)).rejects.toMatchObject(tooLarge);
    expect(sent('read_file').map(({ args }) => args)).toEqual([
      { id: '4', limit: 20 },
      { id: '4', limit: 30 },
    ]);
    expect(sent('receive_bytes')).toEqual([]);
  });

  it('gives null and reads nothing when the user cancels', async () => {
    const platform = createTauriPlatform();
    expect(await platform.openFile({ title: '', filters })).toBeNull();
    expect(await platform.chooseSavePlace({ title: '', filters, suggestedName: 'a' })).toBeNull();
    expect(sent('read_file')).toEqual([]);
  });

  it('sends the bytes themselves, not JSON, in pieces, and only the ticket of the file', async () => {
    const bytes = new Uint8Array(5 * 1024 * 1024).fill(7);
    const platform = createTauriPlatform();
    await platform.saveFile(chair, bytes);
    await platform.saveFile(chair, new Uint8Array());
    const pieces = sent('send_bytes');
    expect(pieces.every(({ args }) => args instanceof Uint8Array)).toBe(true);
    expect(pieces.map(({ args, headers }) => [(args as Uint8Array).length, headers])).toEqual([
      [2 * 1024 * 1024, { 'polyfinch-upload': '1', 'polyfinch-offset': '0' }],
      [2 * 1024 * 1024, { 'polyfinch-upload': '1', 'polyfinch-offset': '2097152' }],
      [1024 * 1024, { 'polyfinch-upload': '1', 'polyfinch-offset': '4194304' }],
      [0, { 'polyfinch-upload': '2', 'polyfinch-offset': '0' }],
    ]);
    expect(sent('save_file').map((call) => call.args)).toEqual([
      { id: '4', upload: 1 },
      { id: '4', upload: 2 },
    ]);
  });

  it('saves one after another, so that the newest version stays', async () => {
    const finish: (() => void)[] = [];
    shell.answers.save_file = () => new Promise<void>((resolve) => finish.push(resolve));
    const platform = createTauriPlatform();
    const saves = [platform.saveFile(chair, Uint8Array.of(1))];
    saves.push(platform.saveFile(chair, Uint8Array.of(2)));
    const other = platform.saveFile({ ...chair, id: '5' }, Uint8Array.of(3));
    await pause();
    // Another file does not have to wait: its disk may be the faster one.
    expect(sent('save_file').map((call) => call.args)).toEqual([
      { id: '4', upload: 1 },
      { id: '5', upload: 2 },
    ]);
    for (let round = 0; round < 2; round++) {
      finish.splice(0).forEach((resolve) => {
        resolve();
      });
      await pause();
    }
    await Promise.all([...saves, other]);
    expect(sent('save_file')).toHaveLength(3);
  });

  it('reaches the materials next to a model by its ticket and their name', async () => {
    shell.answers = { name_beside: () => 'chair_2.mtl' };
    const platform = createTauriPlatform();
    expect(await platform.readBeside(chair, 'chair.mtl')).toBeNull();
    expect(sent('receive_bytes')).toEqual([]);
    shell.answers.read_beside = () => ({ number: 1, size: 2 });
    shell.answers.receive_bytes = () => Uint8Array.of(8, 9).buffer;
    expect(await platform.readBeside(chair, 'chair.mtl')).toEqual(Uint8Array.of(8, 9));
    expect(sent('read_beside')[0]?.args).toEqual({ id: '4', name: 'chair.mtl' });

    const name = await platform.nameBeside(chair, 'chair.mtl');
    await platform.saveBeside(chair, name, Uint8Array.of(1));
    expect(sent('save_beside').map((call) => call.args)).toEqual([
      { id: '4', name: 'chair_2.mtl', upload: 1 },
    ]);
  });

  it('keeps shapes and materials by name and changes them by their tickets', async () => {
    shell.answers = {
      list_kept: () => [chair],
      add_kept: () => chair,
      rename_kept: () => ({ ...chair, id: '9' }),
    };
    const { savedShapes, savedMaterials } = createTauriPlatform();
    expect(await savedShapes.list()).toEqual([chair]);
    expect(await savedShapes.add('Sandalye', Uint8Array.of(1))).toEqual(chair);
    expect((await savedShapes.rename(chair, 'Koltuk')).id).toBe('9');
    await savedMaterials.remove(chair);
    expect(sent('send_bytes')).toHaveLength(1);
    expect(shell.calls.filter(({ command }) => command.endsWith('_kept'))).toEqual([
      { command: 'list_kept', args: { kind: 'shapes' } },
      { command: 'add_kept', args: { kind: 'shapes', name: 'Sandalye', upload: 1 } },
      { command: 'rename_kept', args: { kind: 'shapes', id: '4', name: 'Koltuk' } },
      { command: 'remove_kept', args: { kind: 'materials', id: '4' } },
    ]);
  });

  it('turns an answer of the shell into an error with its code', async () => {
    shell.answers.save_file = () => {
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- what Tauri really does
      throw { code: 'file.inUse', detail: 'os error 32' };
    };
    const error: unknown = await createTauriPlatform()
      .saveFile(chair, new Uint8Array())
      .catch((reason: unknown) => reason);
    expect(error).toBeInstanceOf(PlatformError);
    expect(error).toMatchObject({ code: 'file.inUse', message: 'os error 32' });
  });

  it('reports dropped files and hovering until it is told to stop', () => {
    const platform = createTauriPlatform();
    const seen: unknown[] = [];
    const stop = platform.onFileDrop({
      onHover: (isOver) => void seen.push(isOver),
      onDrop: (files, place) => void seen.push(files, place),
    });
    shell.send({ kind: 'dragEntered' });
    shell.send({ kind: 'filesDropped', files: [chair], place: [30, 40] });
    stop();
    shell.send({ kind: 'dragEntered' });
    expect(seen).toEqual([true, false, [chair], { x: 30, y: 40 }]);
  });
});

describe('a pinch that only the shell notices', () => {
  it('reaches what lies under the pointer like the wheel event of a browser', () => {
    vi.stubGlobal(
      'WheelEvent',
      class extends Event {
        constructor(
          name: string,
          readonly about: WheelEventInit,
        ) {
          super(name, about);
        }
      },
    );
    const canvas = new EventTarget();
    const seen: unknown[] = [];
    canvas.addEventListener('wheel', (event) => {
      event.preventDefault();
      seen.push((event as Event & { about: WheelEventInit }).about, event.defaultPrevented);
    });
    vi.stubGlobal('document', { elementFromPoint: (x: number) => (x > 100 ? canvas : null) });
    createTauriPlatform();
    shell.send({ kind: 'pinched', x: 50, y: 30, delta: -4 });
    shell.send({ kind: 'pinched', x: 200, y: 30, delta: -4 });
    expect(seen).toEqual([
      expect.objectContaining({ clientX: 200, clientY: 30, deltaY: -4, ctrlKey: true }),
      true,
    ]);
  });
});

describe('closing', () => {
  const answers = () =>
    sent('answer_close').map((call) => (call.args as { answer: string }).answer);

  it('closes when nobody objects, and shows at once that the page is alive', async () => {
    createTauriPlatform();
    shell.send({ kind: 'closeRequested' });
    expect(answers()).toEqual(['asking']);
    await pause();
    await pause();
    expect(answers()).toEqual(['asking', 'close']);
  });

  it('stays when a listener says so, and asks again the next time', async () => {
    const platform = createTauriPlatform();
    const asked: string[] = [];
    platform.onCloseRequest(() => {
      asked.push('settings');
      return 'close';
    });
    const stop = platform.onCloseRequest(() => {
      asked.push('changes');
      return pause().then(() => 'stay');
    });
    // The second press comes while the user is still deciding.
    shell.send({ kind: 'closeRequested' });
    shell.send({ kind: 'closeRequested' });
    await pause();
    await pause();
    expect(asked).toEqual(['settings', 'changes']);
    expect(answers()).toEqual(['asking', 'asking', 'stay', 'stay']);

    stop();
    expect(await platform.requestClose()).toBe('close');
    expect(answers().at(-1)).toBe('close');
  });

  it('closes although a listener is broken', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const platform = createTauriPlatform();
    platform.onCloseRequest(() => {
      throw new Error('no dialog');
    });
    expect(await platform.requestClose()).toBe('close');
  });

  it('lets the page put its things away and waits until they are written', async () => {
    let finish = () => {};
    shell.answers.write_settings = () => new Promise<void>((resolve) => (finish = resolve));
    const platform = createTauriPlatform();
    // The settings are saved like this (src/ui/start.tsx).
    window.addEventListener('pagehide', () => {
      void Promise.resolve().then(() => platform.writeSettings('{}'));
    });
    shell.send({ kind: 'closeRequested' });
    await pause();
    await pause();
    expect(sent('write_settings')).toHaveLength(1);
    expect(answers()).toEqual(['asking']);
    finish();
    await pause();
    expect(answers()).toEqual(['asking', 'close']);
  });
});

it('shows the file and a mark for unsaved changes in the title', () => {
  const platform = createTauriPlatform();
  platform.setTitle({ name: 'chair', unsaved: true });
  platform.setTitle({ name: 'chair', unsaved: false });
  platform.setTitle(null);
  expect(sent('set_window_title').map((call) => call.args)).toEqual([
    { title: '*chair - Polyfinch' },
    { title: 'chair - Polyfinch' },
    { title: 'Polyfinch' },
  ]);
});

it('names the document and the ticket of its file for the recovery data', async () => {
  const { recovery } = createTauriPlatform();
  await recovery.start({ name: 'chair', file: chair });
  await recovery.writeAutosave(Uint8Array.of(1));
  await recovery.appendJournal('{}');
  await recovery.clear();
  expect(shell.calls.slice(1)).toEqual([
    { command: 'start_recovery', args: { document: { name: 'chair', file: '4' } } },
    {
      command: 'send_bytes',
      args: Uint8Array.of(1),
      headers: { 'polyfinch-upload': '1', 'polyfinch-offset': '0' },
    },
    { command: 'write_autosave', args: { generation: 1, upload: 1 } },
    { command: 'append_journal', args: { generation: 1, first: 0, lines: ['{}'] } },
    { command: 'start_recovery', args: { document: null } },
  ]);
});

describe('a newer version', () => {
  const plans = () => sent('plan_update').map((call) => (call.args as { plan: string }).plan);

  it('passes on what the shell has found, and never throws', async () => {
    const { updates } = createTauriPlatform();
    shell.answers.search_update = () => ({ kind: 'ready', version: '0.2.0' });
    expect(await updates.search()).toEqual({ kind: 'ready', version: '0.2.0' });
    shell.answers.search_update = () => {
      throw new Error('no such command');
    };
    expect(await updates.search()).toEqual({ kind: 'failed' });
  });

  it('knows what became of the last one, and does without when the shell does not say', async () => {
    const { updates } = createTauriPlatform();
    const state = { byHand: true, missed: { version: '0.2.0', noPassword: false } };
    shell.answers.read_update_state = () => state;
    expect(await updates.state()).toEqual(state);
    shell.answers.read_update_state = () => {
      throw new Error('no such command');
    };
    expect(await updates.state()).toEqual({ byHand: false, missed: null });
  });

  it('starts the program again only when it may close', async () => {
    const platform = createTauriPlatform();
    const stop = platform.onCloseRequest(() => 'stay');
    expect(await platform.updates.restart()).toBe('stay');
    // Otherwise a later close would open the program again.
    expect(plans()).toEqual([]);
    expect(sent('answer_close')).toEqual([]);

    stop();
    expect(await platform.updates.restart()).toBe('close');
    expect(plans()).toEqual(['restart']);
    expect(shell.calls.at(-1)).toMatchObject({
      command: 'answer_close',
      args: { answer: 'close' },
    });
  });
});
