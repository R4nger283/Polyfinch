import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  createSettingsWriter,
  defaultSettings,
  parseSettings,
  serializeSettings,
  softSelection,
} from './settings';

const stored = {
  language: 'en',
  theme: 'light',
  level: 'advanced',
  navigation: 'touchpad',
  snapping: true,
  snapTo: 'corner',
  soft: true,
  softRadius: 0.25,
  softFalloff: 'sharp',
  softConnected: true,
  showGrid: false,
  showAxes: false,
  showDirections: true,
  showStatistics: true,
  brushSize: 90,
  moveAxes: 'own',
  rotateAround: 'origins',
  rotateAxes: 'own',
  resizeAround: 'middle',
  resizeAxes: 'world',
  lengthUnit: 'cm',
  printPlate: [0.18, 0.18, 0.18],
  printThinnest: 0.0008,
  exportKind: 'game.obj',
  shortcuts: { move: { code: 'KeyM', shift: true } },
  quietTips: ['drag', 'huge'],
  introduced: true,
  showWelcome: false,
  automaticUpdates: false,
} as const;

describe('parseSettings', () => {
  it('uses the defaults and the system language when there is no file', () => {
    expect(parseSettings(null, 'tr')).toEqual({
      language: 'tr',
      theme: 'dark',
      level: 'basic',
      navigation: 'mouse',
      snapping: false,
      snapTo: 'grid',
      soft: false,
      softRadius: 0.5,
      softFalloff: 'smooth',
      softConnected: false,
      showGrid: true,
      showAxes: true,
      showDirections: false,
      showStatistics: false,
      brushSize: 60,
      moveAxes: 'world',
      rotateAround: 'middle',
      rotateAxes: 'world',
      resizeAround: 'base',
      resizeAxes: 'own',
      lengthUnit: 'auto',
      printPlate: [0.22, 0.22, 0.25],
      printThinnest: 0.001,
      exportKind: 'print.3mf',
      shortcuts: {},
      quietTips: [],
      introduced: false,
      showWelcome: true,
      automaticUpdates: true,
    });
    expect(parseSettings('', 'en').language).toBe('en');
  });

  it('reads back exactly what was written', () => {
    expect(parseSettings(serializeSettings(stored), 'tr')).toEqual(stored);
  });

  it('accepts a byte order mark', () => {
    expect(parseSettings(`\uFEFF${serializeSettings(stored)}`, 'tr')).toEqual(stored);
  });

  it.each(['{ broken', '[]', 'null', '42', '"text"'])('falls back entirely for %s', (contents) => {
    expect(parseSettings(contents, 'tr')).toEqual(defaultSettings('tr'));
  });

  it('opens a file from before the view could be set', () => {
    const { softFalloff, softConnected, showGrid, showAxes, ...older } = stored;
    expect([softFalloff, softConnected, showGrid, showAxes]).toEqual(['sharp', true, false, false]);
    const expected = {
      softFalloff: 'smooth',
      softConnected: false,
      showGrid: true,
      showAxes: true,
    };
    expect(parseSettings(JSON.stringify(older), 'tr')).toEqual({ ...stored, ...expected });
    const broken = { ...stored, softFalloff: 'steep', showGrid: 'no', showStatistics: 1 };
    expect(parseSettings(JSON.stringify(broken), 'tr')).toEqual({
      ...stored,
      ...{ softFalloff: 'smooth', showGrid: true, showStatistics: false },
    });
  });

  it('falls back only for the unknown or broken field', () => {
    const contents = JSON.stringify({ ...stored, version: 7, theme: 'purple', level: 3, extra: 1 });
    expect(parseSettings(contents, 'tr')).toEqual({ ...stored, theme: 'dark', level: 'basic' });
    for (const softRadius of [0, -1, '1', null]) {
      const broken = JSON.stringify({ ...stored, softRadius });
      expect(parseSettings(broken, 'tr')).toEqual({ ...stored, softRadius: 0.5 });
    }
    for (const printPlate of [0.2, [0.2, 0.2], [0.2, 0.2, 0], [0.2, 0.2, '1'], null]) {
      const broken = JSON.stringify({ ...stored, printPlate, printThinnest: printPlate });
      const usual = { printPlate: [0.22, 0.22, 0.25], printThinnest: 0.001 };
      expect(parseSettings(broken, 'tr')).toEqual({ ...stored, ...usual });
    }
    for (const brushSize of [0, 9999, 20.5, '30', null]) {
      const broken = JSON.stringify({ ...stored, brushSize });
      expect(parseSettings(broken, 'tr')).toEqual({ ...stored, brushSize: 60 });
    }
  });
});

describe('tips that were switched off', () => {
  it('stay off, except for those that this version does not know', () => {
    const read = (quietTips: unknown) =>
      parseSettings(JSON.stringify({ ...stored, quietTips }), 'tr').quietTips;
    expect(read(['huge', 'fromTheFuture', 'drag', 'drag', 7])).toEqual(['drag', 'huge']);
    expect(read('drag')).toEqual([]);
  });
});

describe('stored shortcuts', () => {
  it('are taken over one by one, without those that make no sense', () => {
    const shortcuts = {
      ...{ move: { code: 'KeyM' }, rotate: { code: 'Quote' }, resize: 'R', select: null },
      delete: { code: 'KeyX', ctrl: true, shift: 'yes' },
    };
    expect(parseSettings(JSON.stringify({ shortcuts }), 'tr').shortcuts).toEqual({
      move: { code: 'KeyM' },
      delete: { code: 'KeyX', ctrl: true },
    });
    expect(parseSettings('{"shortcuts": 5}', 'tr').shortcuts).toEqual({});
  });
});

describe('serializeSettings', () => {
  it('writes the agreed fields and nothing else', () => {
    const withExtra = { ...stored, activeToolId: 'move' };
    expect(JSON.parse(serializeSettings(withExtra))).toEqual({ version: 1, ...stored });
  });
});

describe('softSelection', () => {
  it('says all that was chosen, and nothing while it is off', () => {
    const chosen = { radius: 0.25, falloff: 'sharp', connected: true };
    expect(softSelection(stored)).toEqual(chosen);
    expect(softSelection({ ...stored, soft: false })).toBeNull();
  });
});

describe('createSettingsWriter', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('writes once, with the last value, after quick changes', async () => {
    const write = vi.fn(() => Promise.resolve());
    const writer = createSettingsWriter(write, vi.fn(), 300);
    writer.schedule({ ...stored, theme: 'dark' });
    await vi.advanceTimersByTimeAsync(200);
    writer.schedule(stored);
    await vi.advanceTimersByTimeAsync(299);
    expect(write).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(write).toHaveBeenCalledExactlyOnceWith(serializeSettings(stored));
  });

  it('flush writes a waiting change once and does nothing otherwise', async () => {
    const write = vi.fn(() => Promise.resolve());
    const writer = createSettingsWriter(write, vi.fn(), 300);
    writer.flush();
    writer.schedule(stored);
    writer.flush();
    await vi.advanceTimersByTimeAsync(1000);
    expect(write).toHaveBeenCalledTimes(1);
  });

  it('starts a write only after the previous one ended', async () => {
    const started: string[] = [];
    let finishFirst = () => {};
    const writer = createSettingsWriter(
      (contents) => {
        started.push(contents);
        return started.length === 1
          ? new Promise<void>((resolve) => (finishFirst = resolve))
          : Promise.resolve();
      },
      vi.fn(),
      0,
    );
    writer.schedule({ ...stored, theme: 'dark' });
    await vi.advanceTimersByTimeAsync(1);
    writer.schedule(stored);
    await vi.advanceTimersByTimeAsync(1);
    expect(started).toHaveLength(1);
    finishFirst();
    await vi.advanceTimersByTimeAsync(1);
    expect(started).toHaveLength(2);
  });

  it('reports a failed write and keeps working', async () => {
    const onError = vi.fn();
    const write = vi
      .fn()
      .mockRejectedValueOnce(new Error('disk full'))
      .mockResolvedValue(undefined);
    const writer = createSettingsWriter(write, onError, 0);
    writer.schedule(stored);
    await vi.advanceTimersByTimeAsync(1);
    expect(onError).toHaveBeenCalledTimes(1);
    writer.schedule(stored);
    await vi.advanceTimersByTimeAsync(1);
    expect(write).toHaveBeenCalledTimes(2);
  });
});
