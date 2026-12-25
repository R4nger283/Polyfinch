import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { followPointer } from './followPointer';

let waiting = new Map<number, () => void>();
let drawn: number[] = [];
let follower = followPointer((value: number) => drawn.push(value));

/** One frame of the browser: first what the pointer did, then what has asked for the frame. */
function frame(value?: number) {
  const before = drawn.length;
  if (value !== undefined) follower.move(value);
  const callbacks = [...waiting.values()];
  waiting.clear();
  callbacks.forEach((callback) => {
    callback();
  });
  return drawn.slice(before);
}

beforeEach(() => {
  let id = 0;
  waiting = new Map();
  drawn = [];
  follower = followPointer((value: number) => drawn.push(value));
  vi.stubGlobal('requestAnimationFrame', (callback: () => void) => {
    id += 1;
    waiting.set(id, callback);
    return id;
  });
  vi.stubGlobal('cancelAnimationFrame', (old: number) => waiting.delete(old));
});
afterEach(() => {
  vi.unstubAllGlobals();
});

it('draws in the same frame, except in the few that are left out', () => {
  for (let count = 1; count <= 60; count += 1) {
    expect(frame(count), `frame ${String(count)}`).toEqual(
      [3, 10, 25].includes(count) ? [] : [count],
    );
  }
});

it('leaves out frames again when the pointer goes on after a stop', () => {
  for (let count = 1; count <= 40; count += 1) frame(count);
  expect(frame(), 'a frame without a move').toEqual([]);
  expect([41, 42, 43, 44].map((value) => frame(value))).toEqual([[41], [42], [], [44]]);
});

it('draws what it has left out if the pointer stops right there', () => {
  expect([1, 2, 3].map((value) => frame(value))).toEqual([[1], [2], []]);
  expect(frame()).toEqual([3]);
  expect(frame()).toEqual([]);
});

it('asks for no more frames and draws nothing after the end, and can start again', () => {
  [1, 2, 3].forEach((value) => frame(value));
  follower.end();
  expect(waiting.size).toBe(0);
  expect(frame()).toEqual([]);
  expect([4, 5, 6].map((value) => frame(value))).toEqual([[4], [5], []]);
});
