import { expect, it, vi } from 'vitest';
import { canShow, giveBack, isTooMuchToKeep } from './memory';

const MB = 1024 * 1024;

it('asks for the memory that something large needs, and gives it back at once', () => {
  const taken: ArrayBuffer[] = [];
  const asked = vi.fn((bytes: number) => {
    const some = new ArrayBuffer(bytes / MB);
    taken.push(some);
    return some;
  });
  expect(canShow(350 * MB, 220 * MB, asked)).toBe(true);
  expect(asked.mock.calls).toEqual([[258 * MB]]);
  expect(taken[0]?.byteLength).toBe(0);
});

it('says no where there is no more', () => {
  const none = () => {
    throw new RangeError('Array buffer allocation failed');
  };
  expect(canShow(350 * MB, 220 * MB, none)).toBe(false);
  // What is small is shown in any case, and so is what takes less than is given back.
  expect(canShow(100 * MB, 0, none)).toBe(true);
  expect(canShow(350 * MB, 500 * MB, none)).toBe(true);
});

it('keeps small workers only', () => {
  expect([isTooMuchToKeep(20 * MB), isTooMuchToKeep(200 * MB)]).toEqual([false, true]);
});

it('gives back what nobody needs any more', () => {
  const bytes = new Uint8Array(1000);
  giveBack(bytes.buffer);
  expect(bytes.length).toBe(0);
});
