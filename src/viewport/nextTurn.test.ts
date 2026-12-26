import { expect, it, vi } from 'vitest';
import { createNextTurn } from './nextTurn';

const pause = () => new Promise((resolve) => setTimeout(resolve, 20));

it('calls back once, in a turn of its own', async () => {
  const call = vi.fn();
  const turn = createNextTurn(call);
  turn.ask();
  turn.ask();
  expect([turn.isAsked(), call.mock.calls.length]).toEqual([true, 0]);
  await pause();
  expect([turn.isAsked(), call.mock.calls.length]).toEqual([false, 1]);

  turn.ask();
  turn.cancel();
  expect(turn.isAsked()).toBe(false);
  await pause();
  expect(call).toHaveBeenCalledOnce();
  turn.close();
});

it('can be asked again while it calls back', async () => {
  let left = 3;
  const turn = createNextTurn(() => {
    left -= 1;
    if (left > 0) turn.ask();
  });
  turn.ask();
  await pause();
  expect(left).toBe(0);
  turn.ask();
  turn.close();
  await pause();
  expect(left).toBe(0);
});
