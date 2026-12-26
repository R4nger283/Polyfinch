import { readFileSync } from 'node:fs';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession } from './index';
import type { Answer, Job } from './job';
import { createJobs, JobCancelled, type WorkerLike } from './jobs';

const wasmFile = new URL('../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);
beforeAll(() => {
  initSync({ module: readFileSync(wasmFile) });
});
afterEach(() => {
  vi.useRealTimers();
});

/** Stands for a thread: the test decides when it says what. */
class PlayedWorker implements WorkerLike {
  onmessage: WorkerLike['onmessage'] = null;
  onerror: WorkerLike['onerror'] = null;
  jobs: Job[] = [];
  handedOver: Transferable[] = [];
  isRunning = true;
  postMessage(job: Job, handedOver: Transferable[]) {
    this.jobs.push(job);
    this.handedOver.push(...handedOver);
  }
  terminate() {
    this.isRunning = false;
  }
  say(answer: Answer) {
    this.onmessage?.call(this as unknown as Worker, { data: answer } as MessageEvent);
  }
  fail() {
    const event = { preventDefault: () => undefined, message: 'no' } as unknown as ErrorEvent;
    this.onerror?.call(this as unknown as Worker, event);
  }
}

function stage() {
  const workers: PlayedWorker[] = [];
  const log: string[] = [];
  const jobs = createJobs(
    (message) => log.push(message),
    () => {
      const worker = new PlayedWorker();
      workers.push(worker);
      return worker;
    },
  );
  const worker = (index = 0) => {
    const found = workers[index];
    if (!found) throw new Error(`worker ${String(index)} was not started`);
    return found;
  };
  return { jobs, workers, worker, log };
}

const large = new Uint8Array(600_000);
const result = new Uint8Array([1, 2]);
const memory = 10_000_000;
/** Lets everything that waits for a promise go on. */
const settled = () => new Promise((resolve) => setImmediate(resolve));

describe('jobs', () => {
  it('does small ones at once, without a worker and without a word', async () => {
    const { jobs, workers } = stage();
    const session = await createSession();
    const onProgress = vi.fn();
    const loose = session.snapshot();
    const tight = await jobs.tighten(loose, { onProgress });
    expect(tight.length).toBeLessThan(loose.length);
    expect(await jobs.loosen(tight, { onProgress })).toEqual(loose);
    await expect(jobs.loosen(new Uint8Array([1]))).rejects.toMatchObject({
      code: 'file.notPolyfinch',
    });
    expect([workers.length, onProgress.mock.calls]).toEqual([0, []]);
  });

  it('gives large ones to a worker and passes on what it says', async () => {
    const { jobs, worker, workers } = stage();
    const onProgress = vi.fn();
    const first = jobs.readFile(large, { format: 'stl' }, { onProgress });
    expect(onProgress.mock.calls).toEqual([[null]]);
    expect(worker().jobs).toEqual([]);
    worker().say({ kind: 'ready' });
    await settled();
    expect(worker().jobs).toMatchObject([{ name: 'readFile', options: '{"format":"stl"}' }]);
    worker().say({ kind: 'progress', part: 0.5 });
    worker().say({ kind: 'done', result, memory });
    expect(await first).toBe(result);
    expect(onProgress.mock.calls).toEqual([[null], [0.5]]);

    // The next one finds it warm. What the core refuses is no crash.
    const second = jobs.loosen(large);
    await settled();
    const report = { code: 'file.unreadable', messageKey: 'error.file.unreadable', params: {} };
    worker().say({ kind: 'refused', report, memory });
    await expect(second).rejects.toMatchObject(report);
    expect([workers.length, worker().isRunning]).toEqual([1, true]);
  });

  it('counts triangles as well as bytes when a file is converted', async () => {
    const { jobs, workers } = stage();
    const session = await createSession();
    const snapshot = session.snapshot();
    await jobs.convertFile(snapshot, { format: 'stl' }, 12);
    expect(workers).toHaveLength(0);
    void jobs.convertFile(snapshot, { format: 'stl' }, 500_000);
    expect(workers).toHaveLength(1);
  });

  it('reads drawings beside the window however small they are', () => {
    const { jobs, workers } = stage();
    void jobs.readFile(new Uint8Array(10), { format: 'svg' });
    expect(workers).toHaveLength(1);
  });

  it('runs two at the same time, and their answers do not get mixed up', async () => {
    const { jobs, worker, workers } = stage();
    const answers = [jobs.tighten(large), jobs.loosen(large)];
    worker(0).say({ kind: 'ready' });
    worker(1).say({ kind: 'ready' });
    await settled();
    const other = new Uint8Array([3]);
    worker(1).say({ kind: 'done', result: other, memory });
    worker(0).say({ kind: 'done', result, memory });
    expect(await Promise.all(answers)).toEqual([result, other]);
    // One stays for the next job.
    expect(workers.map(({ isRunning }) => isRunning)).toEqual([false, true]);
  });

  it('stops at once when it is called off, before the start and in the middle', async () => {
    const { jobs, worker, workers } = stage();
    const early = new AbortController();
    const first = jobs.tighten(large, { signal: early.signal });
    early.abort();
    await expect(first).rejects.toBeInstanceOf(JobCancelled);
    worker().say({ kind: 'ready' });
    await settled();
    expect(worker().jobs).toEqual([]);

    const late = new AbortController();
    const second = jobs.tighten(large, { signal: late.signal });
    await settled();
    expect(worker().jobs).toHaveLength(1);
    late.abort();
    await expect(second).rejects.toBeInstanceOf(JobCancelled);
    expect(worker().isRunning).toBe(false);

    // Calling off what is over does no harm to the next one.
    const third = jobs.tighten(large);
    worker(1).say({ kind: 'ready' });
    await settled();
    late.abort();
    worker(1).say({ kind: 'done', result, memory });
    expect(await third).toBe(result);
    expect(workers).toHaveLength(2);
  });

  it('says so when a worker crashes, and begins the next job with a new one', async () => {
    const { jobs, worker, log } = stage();
    const causes = [
      (it: PlayedWorker) => {
        it.say({ kind: 'crashed', detail: 'unreachable' });
      },
      (it: PlayedWorker) => {
        it.fail();
      },
    ];
    for (const [index, crash] of causes.entries()) {
      const job = jobs.tighten(large);
      worker(index).say({ kind: 'ready' });
      await settled();
      crash(worker(index));
      await expect(job).rejects.toMatchObject({ messageKey: 'error.job.crashed' });
      expect(worker(index).isRunning).toBe(false);
    }
    expect(log[0]).toContain('unreachable');
  });

  it('does the work in the window when there can be no worker', async () => {
    const { jobs, worker, workers, log } = stage();
    for (let round = 0; round < 2; round += 1) {
      const job = jobs.loosen(large);
      if (round === 0) worker().fail();
      await expect(job).rejects.toMatchObject({ code: 'file.notPolyfinch' });
    }
    expect([workers.length, log.length, worker().isRunning]).toEqual([1, 1, false]);
  });

  it('gives the memory back when nothing has come for a while', async () => {
    const { jobs, worker } = stage();
    const job = jobs.tighten(large);
    worker().say({ kind: 'ready' });
    await settled();
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    worker().say({ kind: 'done', result, memory });
    await job;
    vi.advanceTimersByTime(19_000);
    expect(worker().isRunning).toBe(true);
    vi.advanceTimersByTime(2_000);
    expect(worker().isRunning).toBe(false);
  });

  it('keeps no question of the core, but every file', async () => {
    const { jobs, worker } = stage();
    const [question, file] = [new Uint8Array(10), new Uint8Array(large)];
    const first = jobs.calculate(question);
    worker().say({ kind: 'ready' });
    await settled();
    worker().say({ kind: 'done', result, memory });
    await first;
    const second = jobs.tighten(file);
    await settled();
    worker().say({ kind: 'done', result, memory });
    await second;
    expect(worker().handedOver).toEqual([question.buffer]);
  });

  it('gives a lot of memory back at once, because the window needs it next', async () => {
    const { jobs, worker, workers } = stage();
    const much = 500_000_000;
    const report = { code: 'file.tooLarge', messageKey: 'error.file.tooLarge', params: {} };
    const first = jobs.calculate(large);
    worker().say({ kind: 'ready' });
    await settled();
    worker().say({ kind: 'done', result, memory: much });
    expect([await first, worker().isRunning]).toEqual([result, false]);

    const second = jobs.readFile(large, { format: 'stl' });
    worker(1).say({ kind: 'ready' });
    await settled();
    worker(1).say({ kind: 'refused', report, memory: much });
    await expect(second).rejects.toMatchObject(report);
    expect(workers.map(({ isRunning }) => isRunning)).toEqual([false, false]);
  });
});
