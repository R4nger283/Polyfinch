import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  CoreError,
  JobCancelled,
  type Command,
  type JobControl,
  type PrintCheck,
  type PrintFinding,
  type PrintOptions,
  type SessionEvent,
} from '../../session';
import type { Marks } from '../../viewport';
import { showProblem } from '../errors/showProblem';
import { useUi } from '../state/store';
import { marksOf, showNext, usePrintCheck, watchPrint } from './printCheck';

vi.mock('../errors/showProblem', () => ({ showProblem: vi.fn() }));

const finding: PrintFinding = {
  ...{ flaw: 'hanging', isSerious: false, objects: [1, 2], count: 2, amount: 1 },
  repairs: [],
  places: [
    { object: 1, lines: [0, 1], triangles: [0, 0] },
    { object: 2, lines: [1, 2], triangles: [0, 1] },
  ],
};
const check: PrintCheck = {
  report: { size: [1, 1, 1], thinnest: 1, unmeasured: [], findings: [finding] },
  lines: Float32Array.from({ length: 18 }, (_, index) => index),
  triangles: Float32Array.from({ length: 9 }, (_, index) => 100 + index),
};

interface Asked {
  options: PrintOptions;
  control: JobControl;
  answer(found: PrintCheck): void;
  refuse(error: Error): void;
}

function stage() {
  const asked: Asked[] = [];
  let tell: (event: SessionEvent) => void = () => undefined;
  const session = {
    subscribe(listener: (event: SessionEvent) => void) {
      tell = listener;
      return () => {
        tell = () => undefined;
      };
    },
    snapshot: () => new Uint8Array([7]),
    jobs: {
      checkPrint: (_: Uint8Array, options: PrintOptions, control: JobControl = {}) =>
        new Promise<PrintCheck>((answer, refuse) => {
          asked.push({ options, control, answer, refuse });
          control.signal?.addEventListener('abort', () => {
            refuse(new JobCancelled());
          });
        }),
    },
  };
  const viewport = {
    setMarks: vi.fn<(marks: Marks | null) => void>(),
    focusOnMarks: vi.fn<(marks: Marks, objects: readonly number[]) => void>(),
  };
  const say = (kind: SessionEvent['kind'], command?: Command) => {
    tell({ kind, command: command ?? null } as SessionEvent);
  };
  const last = () => {
    const newest = asked.at(-1);
    if (!newest) throw new Error('nobody has asked');
    return newest;
  };
  return { session, viewport, asked, last, say };
}

const now = () => usePrintCheck.getState();
const move: Command = { name: 'object.move', params: { objects: [1], offset: [1, 0, 0] } };

let stop: () => void = () => undefined;
beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  stop();
  vi.useRealTimers();
  vi.mocked(showProblem).mockClear();
  useUi.getState().changeSettings({ printPlate: [0.22, 0.22, 0.25], printThinnest: 0.001 });
});

describe('watchPrint', () => {
  it('looks at once with the printer of the user, and forgets everything at the end', async () => {
    const { session, viewport, asked, last } = stage();
    useUi.getState().changeSettings({ printPlate: [0.1, 0.2, 0.3], printThinnest: 0.002 });
    stop = watchPrint(session, viewport);
    expect(asked).toHaveLength(1);
    expect(last().options).toEqual({ plate: [0.1, 0.2, 0.3], thinnest: 0.002 });
    expect(now()).toMatchObject({ found: null, isStale: true });
    last().answer(check);
    await vi.advanceTimersByTimeAsync(0);
    expect(now()).toMatchObject({ found: check, isStale: false, progress: null });
    stop();
    expect(now()).toEqual({ found: null, isStale: true, progress: null, shown: null });
  });

  it('looks again once the changes are over, and keeps the old answer until then', async () => {
    const { session, viewport, asked, last, say } = stage();
    stop = watchPrint(session, viewport);
    last().answer(check);
    await vi.advanceTimersByTimeAsync(0);
    say('execute', move);
    expect(now()).toMatchObject({ found: check, isStale: true });
    await vi.advanceTimersByTimeAsync(200);
    say('execute', move);
    await vi.advanceTimersByTimeAsync(200);
    expect(asked).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(100);
    expect(asked).toHaveLength(2);
    // Another change before the answer: this one is worth nothing any more.
    say('execute', move);
    expect(last().control.signal?.aborted).toBe(true);
    await vi.advanceTimersByTimeAsync(300);
    expect(asked).toHaveLength(3);
    const newer = { ...check };
    last().answer(newer);
    await vi.advanceTimersByTimeAsync(0);
    expect(now().found).toBe(newer);
    expect(showProblem).not.toHaveBeenCalled();
  });

  it('does not look again after what changes nothing about the print', async () => {
    const { session, viewport, asked, last, say } = stage();
    stop = watchPrint(session, viewport);
    last().answer(check);
    await vi.advanceTimersByTimeAsync(0);
    say('execute', { name: 'selection.set', params: { objects: [1] } });
    say('execute', { name: 'edit.stop', params: {} });
    say('execute', { name: 'object.rename', params: { object: 1, text: 'a' } });
    say('results');
    await vi.advanceTimersByTimeAsync(1000);
    expect([asked.length, now().isStale]).toEqual([1, false]);
  });

  it('waits while something is being dragged', async () => {
    const { session, viewport, asked, last, say } = stage();
    stop = watchPrint(session, viewport);
    last().answer(check);
    await vi.advanceTimersByTimeAsync(0);
    say('preview');
    await vi.advanceTimersByTimeAsync(2000);
    expect([asked.length, now().isStale]).toEqual([1, true]);
    say('execute', move);
    await vi.advanceTimersByTimeAsync(300);
    expect(asked).toHaveLength(2);
  });

  it('says nothing about a file that was just opened until it has looked', async () => {
    const { session, viewport, last, say } = stage();
    stop = watchPrint(session, viewport);
    last().answer(check);
    await vi.advanceTimersByTimeAsync(0);
    say('reset');
    expect(now().found).toBeNull();
  });

  it('looks again when the printer changes, but not for another setting', async () => {
    const { session, viewport, asked, last } = stage();
    stop = watchPrint(session, viewport);
    last().answer(check);
    await vi.advanceTimersByTimeAsync(0);
    useUi.getState().changeSettings({ brushSize: 61 });
    await vi.advanceTimersByTimeAsync(300);
    expect(asked).toHaveLength(1);
    useUi.getState().changeSettings({ printPlate: [1, 1, 1] });
    await vi.advanceTimersByTimeAsync(300);
    expect(last().options.plate).toEqual([1, 1, 1]);
    expect(asked).toHaveLength(2);
  });

  it('shows how far it is only when it takes a while', async () => {
    const { session, viewport, last } = stage();
    stop = watchPrint(session, viewport);
    last().control.onProgress?.(0.2);
    expect(now().progress).toBeNull();
    await vi.advanceTimersByTimeAsync(400);
    expect(now().progress).toEqual({ part: 0.2 });
    last().control.onProgress?.(0.7);
    expect(now().progress).toEqual({ part: 0.7 });
    last().answer(check);
    await vi.advanceTimersByTimeAsync(0);
    expect(now().progress).toBeNull();
  });

  it('tells an empty scene from a check that failed', async () => {
    const { session, viewport, last, say } = stage();
    stop = watchPrint(session, viewport);
    last().refuse(new CoreError('export.empty', 'error.export.empty'));
    await vi.advanceTimersByTimeAsync(0);
    expect(now()).toMatchObject({ found: 'empty', isStale: false });
    expect(showProblem).not.toHaveBeenCalled();
    say('execute', move);
    await vi.advanceTimersByTimeAsync(300);
    last().refuse(new Error('out of memory'));
    await vi.advanceTimersByTimeAsync(0);
    expect(now().found).toBe('failed');
    expect(showProblem).toHaveBeenCalledOnce();
  });
});

describe('marksOf', () => {
  it('cuts out what belongs to places that follow one another', () => {
    const [first, second] = finding.places;
    if (!first || !second) throw new Error('two places');
    expect([...marksOf(check, [first]).lines]).toEqual([0, 1, 2, 3, 4, 5]);
    expect(marksOf(check, [first]).triangles).toHaveLength(0);
    expect(marksOf(check, [second]).lines[0]).toBe(6);
    expect(marksOf(check, [second]).lines).toHaveLength(12);
    expect(marksOf(check, finding.places)).toEqual({
      lines: check.lines,
      triangles: check.triangles,
    });
    expect(marksOf(check, []).lines).toHaveLength(0);
  });
});

describe('showNext', () => {
  it('goes from place to place while all of them glow, and then stops', async () => {
    const { session, viewport, last, say } = stage();
    stop = watchPrint(session, viewport);
    showNext(viewport, finding);
    expect(viewport.focusOnMarks).not.toHaveBeenCalled();
    last().answer(check);
    await vi.advanceTimersByTimeAsync(0);

    const seen = () => [now().shown?.place, viewport.focusOnMarks.mock.lastCall?.[1]];
    showNext(viewport, finding);
    expect(seen()).toEqual([0, [1]]);
    expect(viewport.setMarks.mock.lastCall?.[0]?.lines).toHaveLength(18);
    showNext(viewport, finding);
    expect(seen()).toEqual([1, [2]]);
    // Another finding begins with its first place.
    showNext(viewport, { ...finding, flaw: 'thin' });
    expect(now().shown).toEqual({ flaw: 'thin', place: 0 });
    showNext(viewport, finding);
    showNext(viewport, finding);
    showNext(viewport, finding);
    expect(now().shown).toBeNull();
    expect(viewport.setMarks).toHaveBeenLastCalledWith(null);

    // What glows must not stay where something has moved away.
    showNext(viewport, finding);
    say('preview');
    expect(now().shown).toBeNull();
    expect(viewport.setMarks).toHaveBeenLastCalledWith(null);
  });
});
