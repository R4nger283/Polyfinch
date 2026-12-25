import { expect, it } from 'vitest';
import { warmUpCore } from './warmUp';

function stage() {
  const log: string[] = [];
  const helper = {
    isRunning: true,
    /** The error does not reach the window, which would offer to start again. */
    isContained: false,
    onmessage: null as Worker['onmessage'],
    onerror: null as Worker['onerror'],
    terminate() {
      helper.isRunning = false;
    },
  };
  const as = helper as unknown as Worker;
  return {
    ...{ log, helper, start: () => as },
    say: (data: string | null) => {
      helper.onmessage?.call(as, { data } as MessageEvent);
    },
    fail: (message: string) => {
      const preventDefault = () => (helper.isContained = true);
      helper.onerror?.call(as, { message, preventDefault } as unknown as ErrorEvent);
    },
  };
}

it('ends the thread as soon as it is ready, and has nothing to say', () => {
  const { log, helper, start, say } = stage();
  warmUpCore((message) => log.push(message), start);
  expect(helper.isRunning).toBe(true);
  say(null);
  expect(helper.isRunning).toBe(false);
  expect(log).toEqual([]);
});

it('only logs what goes wrong', () => {
  for (const goWrong of ['say', 'fail'] as const) {
    const it = stage();
    warmUpCore((message) => it.log.push(message), it.start);
    it[goWrong]('out of memory');
    expect(it.helper.isRunning).toBe(false);
    expect(it.log).toEqual([expect.stringContaining('out of memory')]);
    expect(it.helper.isContained).toBe(goWrong === 'fail');
  }
  const log: string[] = [];
  warmUpCore(
    (message) => log.push(message),
    () => {
      throw new Error('no threads here');
    },
  );
  expect(log).toEqual([expect.stringContaining('no threads here')]);
  warmUpCore((message) => log.push(message), null);
  expect(log).toHaveLength(1);
});
