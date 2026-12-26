import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import type { CoreSession, ObjectInfo } from '../session';
import { createLosses } from './losses';
import type { Loss } from './types';

const MILLION = 1_000_000;

/** A session that shows these shapes, and one that finds nothing to leave out unless told so. */
function setUp(...counts: number[]) {
  let triangles = counts;
  const showLess = vi.fn(() => false);
  const objects = () =>
    triangles.map((triangleCount, shapeId) => ({ shapeId, triangleCount }) as ObjectInfo);
  const told: (Loss | null)[] = [];
  const losses = createLosses({ objects, showLess } as unknown as CoreSession, (loss) => {
    told.push(loss);
  });
  const show = (...next: number[]) => {
    triangles = next;
  };
  return { losses, showLess, told, show };
}

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

it('says nothing while the graphics card may still come back', () => {
  const { losses, told, showLess } = setUp(12);
  losses.lost(performance.now());
  vi.advanceTimersByTime(1500);
  losses.restored();
  vi.advanceTimersByTime(60_000);
  expect(told).toEqual([]);
  expect(showLess).not.toHaveBeenCalled();
  expect(losses.isThereRoom()).toBe(true);
});

it('says so when it does not come back, and until it does', () => {
  const { losses, told } = setUp(12);
  losses.lost(performance.now());
  vi.advanceTimersByTime(3500);
  expect(told).toEqual(['gone']);
  losses.restored();
  expect(told).toEqual(['gone', null]);
});

it('says nothing more once nobody looks', () => {
  const { losses, told } = setUp(12);
  losses.lost(performance.now());
  losses.dispose();
  vi.advanceTimersByTime(60_000);
  expect(told).toEqual([]);
});

it('has effects make less when a large shape was on its way', () => {
  const { losses, showLess, told } = setUp(4 * MILLION, 12);
  showLess.mockReturnValue(true);
  for (let time = 0; time < 3; time += 1) {
    losses.lost(performance.now());
    losses.restored();
    expect(losses.isThereRoom()).toBe(true);
  }
  expect(showLess).toHaveBeenCalledTimes(3);
  expect(told).toEqual([]);
});

it('blames no shape that was there long before', () => {
  const { losses, showLess } = setUp(4 * MILLION);
  const sentAt = performance.now();
  vi.advanceTimersByTime(20_000);
  losses.lost(sentAt);
  expect(showLess).not.toHaveBeenCalled();
});

it('does not draw what was too large twice, until there is less of it', () => {
  const { losses, told, show } = setUp(4 * MILLION);
  losses.lost(performance.now());
  losses.restored();
  // Once may have been a coincidence.
  expect(losses.isThereRoom()).toBe(true);
  vi.advanceTimersByTime(2000);
  losses.lost(performance.now());
  losses.restored();
  expect(losses.isThereRoom()).toBe(false);
  expect(told).toEqual(['tooLarge']);
  show(4 * MILLION, 12);
  expect(losses.isThereRoom()).toBe(false);
  expect(told).toEqual(['tooLarge']);
  show(MILLION);
  expect(losses.isThereRoom()).toBe(true);
  expect(told).toEqual(['tooLarge', null]);
});
