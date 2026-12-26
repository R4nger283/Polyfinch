import { readFileSync } from 'node:fs';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { createEffects } from './effects';
import { createSession, JobCancelled, type JobControl, type SessionEvent } from './index';
import { CoreError } from './types';

/** A core that has as many questions as `waiting` says, each one byte long. */
function fakeCore() {
  const core = {
    waiting: 0,
    isAsked: false,
    isOvertaken: false,
    heard: [] as string[],
    letEffectsWait: () => undefined,
    nextErrand() {
      if (core.waiting === 0 || core.isAsked) return undefined;
      core.isAsked = true;
      return Uint8Array.of(core.waiting);
    },
    isErrandOvertaken: () => core.isOvertaken,
    finishErrand(answer: Uint8Array) {
      core.heard.push(`answer ${answer.join()}`);
      core.isAsked = core.isOvertaken = false;
      core.waiting -= 1;
      return '"change"';
    },
    abandonErrand() {
      core.heard.push('abandoned');
      core.isAsked = core.isOvertaken = false;
    },
    failErrand() {
      core.heard.push('failed');
      core.isAsked = false;
      core.waiting -= 1;
      return '"change"';
    },
  };
  return core;
}

function setUp() {
  const core = fakeCore();
  const asked: {
    question: Uint8Array;
    answer: (bytes: number[]) => void;
    refuse: (error: Error) => void;
  }[] = [];
  const calculate = (question: Uint8Array, { signal }: JobControl = {}) =>
    new Promise<Uint8Array>((resolve, reject) => {
      asked.push({
        question,
        answer: (bytes) => {
          resolve(Uint8Array.from(bytes));
        },
        refuse: reject,
      });
      signal?.addEventListener('abort', () => {
        reject(new JobCancelled());
      });
    });
  const announced: string[] = [];
  const effects = createEffects(core, { calculate }, (change) => announced.push(change));
  return { core, asked, announced, effects };
}

const wasmFile = new URL('../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);
beforeAll(() => {
  initSync({ module: readFileSync(wasmFile) });
});
beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

const pass = (ms = 0) => vi.advanceTimersByTimeAsync(ms);

it('asks one question after the other until nothing waits', async () => {
  const { core, asked, announced, effects } = setUp();
  const busy: boolean[] = [];
  effects.watch(() => busy.push(effects.isCalculating()));
  effects.look();
  await pass();
  expect([asked.length, effects.isCalculating(), busy]).toEqual([0, false, []]);

  core.waiting = 2;
  effects.look();
  expect([asked.length, effects.isCalculating()]).toEqual([0, true]);
  effects.look();
  await pass();
  effects.look();
  await pass();
  expect(asked.map(({ question }) => [...question])).toEqual([[2]]);
  asked[0]?.answer([20]);
  await pass();
  expect(asked.map(({ question }) => [...question])).toEqual([[2], [1]]);
  asked[1]?.answer([10]);
  await pass();
  expect(core.heard).toEqual(['answer 20', 'answer 10']);
  expect(announced).toEqual(['"change"', '"change"']);
  expect([effects.isCalculating(), busy]).toEqual([false, [true, false]]);
});

it('gives up an answer that nobody needs only when it takes long', async () => {
  const { core, asked, effects } = setUp();
  core.waiting = 1;
  effects.look();
  await pass(100);
  core.isOvertaken = true;
  effects.look();
  await pass(300);
  expect(core.heard).toEqual([]);
  await pass(200);
  expect(core.heard).toEqual(['abandoned']);
  expect(asked).toHaveLength(2);

  // One that comes in time is worth showing.
  core.isOvertaken = true;
  effects.look();
  await pass(100);
  asked[1]?.answer([7]);
  await pass(1000);
  expect(core.heard).toEqual(['abandoned', 'answer 7']);
  // And one that is still needed may take as long as it likes.
  core.waiting = 1;
  effects.look();
  await pass(60_000);
  expect(core.heard).toHaveLength(2);
});

it('sends everything again to a worker that lacks the geometry', async () => {
  const { core, asked, effects } = setUp();
  core.waiting = 1;
  effects.look();
  await pass();
  asked[0]?.answer([]);
  await pass();
  expect([core.heard, asked.length]).toEqual([['abandoned'], 2]);
});

it('does not try again what has crashed', async () => {
  const { core, asked, announced, effects } = setUp();
  core.waiting = 1;
  effects.look();
  await pass();
  asked[0]?.refuse(new CoreError('job.crashed', 'error.job.crashed'));
  await pass(1000);
  expect([core.heard, announced, asked.length]).toEqual([['failed'], ['"change"'], 1]);
  expect(effects.isCalculating()).toBe(false);
});

it('asks once more when the core wants to try with less', async () => {
  const { core, asked, announced, effects } = setUp();
  core.waiting = 1;
  core.failErrand = () => {
    core.heard.push('failed');
    core.isAsked = false;
    return 'null';
  };
  effects.look();
  await pass();
  asked[0]?.refuse(new CoreError('job.crashed', 'error.job.crashed'));
  await pass();
  expect([core.heard, announced, asked.length]).toEqual([['failed'], ['null'], 2]);
  expect(effects.isCalculating()).toBe(true);
  asked[1]?.answer([4]);
  await pass();
  expect([core.heard, effects.isCalculating()]).toEqual([['failed', 'answer 4'], false]);
});

it('keeps no answer in memory that the core has taken', async () => {
  const core = fakeCore();
  const taking = vi.spyOn(core, 'finishErrand');
  const calculate = () => Promise.resolve(new Uint8Array(1000));
  core.waiting = 1;
  createEffects(core, { calculate }, () => undefined).look();
  await pass();
  expect(taking.mock.calls.map(([answer]) => answer.byteLength)).toEqual([0]);
});

it('takes an answer that makes no sense for a failure', async () => {
  const { core, asked, effects } = setUp();
  core.waiting = 1;
  core.finishErrand = () => {
    // eslint-disable-next-line @typescript-eslint/only-throw-error -- as the core does it
    throw { code: 'file.unreadable', messageKey: 'error.file.unreadable', params: {} };
  };
  effects.look();
  await pass();
  asked[0]?.answer([1]);
  await pass(1000);
  expect([core.heard, asked.length]).toEqual([['failed'], 1]);
});

it('brings the results of the real core', async () => {
  vi.useRealTimers();
  const session = await createSession();
  session.loadTestGrid?.(200);
  const [id = 0] = session.objects().map((object) => object.id);
  const events: SessionEvent[] = [];
  session.subscribe((event) => events.push(event));
  const mirror = (offset: number) => ({ kind: 'mirror', offset }) as const;
  session.execute({ name: 'modifier.add', params: { objects: [id], modifier: mirror(6) } });
  const width = () => session.objects()[0]?.size[0] ?? 0;
  const calculated = () =>
    vi.waitFor(() => {
      expect(session.isCalculating()).toBe(false);
    });
  // 10 m and its twin, 2 m away.
  expect([width(), session.isCalculating()]).toEqual([10, true]);
  await calculated();
  expect(width()).toBeCloseTo(22);
  expect(events.map(({ kind }) => kind)).toEqual(['execute', 'results']);
  expect(session.steps().done).toEqual(['modifier.add']);

  for (const offset of [7, 8, 9]) {
    const params = { objects: [id], index: 0, modifier: mirror(offset) };
    session.preview({ name: 'modifier.set', params });
  }
  session.commit();
  expect(width()).toBeCloseTo(22);
  await calculated();
  expect(width()).toBeCloseTo(28);
  // Both are there already.
  session.undo();
  expect(width()).toBeCloseTo(22);
  session.redo();
  expect(width()).toBeCloseTo(28);
  await calculated();
});
