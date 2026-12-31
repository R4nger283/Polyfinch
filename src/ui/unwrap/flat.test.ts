import { describe, expect, it } from 'vitest';
import type { FlatBox } from '../../session';
import {
  around,
  fits,
  gripAt,
  gripsOf,
  lookAt,
  signedArea,
  toCanvas,
  toPicture,
  transformed,
  zoomed,
} from './flat';

const size = { width: 300, height: 200 };
const box: FlatBox = { min: [1, 2], max: [3, 3] };

describe('which way around a face goes', () => {
  // Two squares, the second one farther to the right and the other way around.
  const corners = [0, 0, 1, 0, 1, 1, 0, 1, 5, 5, 5, 7, 7, 7, 7, 5];

  it('is above zero to the left and below zero to the right', () => {
    expect(signedArea(corners, 0, 4)).toBe(2);
    expect(signedArea(corners, 4, 4)).toBe(-8);
  });
});

describe('what is in sight', () => {
  it('shows a box as large as it fits, with room for the grips', () => {
    const look = lookAt(box, size);
    expect(look.middle).toEqual([2, 2.5]);
    const [left, bottom] = toCanvas(look, size, box.min);
    const [right, top] = toCanvas(look, size, box.max);
    expect(left).toBeCloseTo(40);
    expect(right).toBeCloseTo(260);
    // Up is up.
    expect(top).toBeLessThan(bottom);
    for (const { at } of gripsOf(box, look, size)) {
      expect(at[0]).toBeGreaterThan(0);
      expect(at[1]).toBeGreaterThan(0);
    }
  });

  it('knows whether something is in sight already', () => {
    const look = lookAt(box, size);
    expect(fits(box, look, size)).toBe(true);
    // One corner has been pulled a little to the side, and then far away.
    expect(fits({ min: [1, 2], max: [3.2, 3] }, look, size)).toBe(true);
    expect(fits({ min: [1, 2], max: [9, 3] }, look, size)).toBe(false);
    expect(fits(box, { ...look, scale: look.scale / 5 }, size)).toBe(false);
  });

  it('has a scale for something without any size', () => {
    const look = lookAt({ min: [5, 5], max: [5, 5] }, size);
    expect(look).toEqual({ middle: [5, 5], scale: 100 });
    expect(lookAt({ min: [0, 0], max: [2, 0] }, size).scale).toBeCloseTo(110);
  });

  it('goes back and forth between the canvas and the picture', () => {
    const look = lookAt(box, size);
    const [x, y] = toPicture(look, size, toCanvas(look, size, [1.25, 2.75]));
    expect(x).toBeCloseTo(1.25);
    expect(y).toBeCloseTo(2.75);
  });

  it('keeps what is under the mouse there while it zooms', () => {
    const look = lookAt(box, size);
    const at = [70, 30] as const;
    const before = toPicture(look, size, at);
    const closer = zoomed(look, size, at, 2.5);
    expect(closer.scale).toBeCloseTo(look.scale * 2.5);
    const after = toPicture(closer, size, at);
    expect(after[0]).toBeCloseTo(before[0]);
    expect(after[1]).toBeCloseTo(before[1]);
  });

  it('includes the whole picture where that is one square', () => {
    expect(around(box, false)).toBe(box);
    expect(around(box, true)).toEqual({ min: [0, 0], max: [3, 3] });
  });
});

describe('a drag', () => {
  it('takes the nearest grip, and none that is far away', () => {
    const look = lookAt(box, size);
    const grips = gripsOf(box, look, size);
    const turn = grips.find(({ kind }) => kind === 'turn')?.at ?? [0, 0];
    expect(gripAt(grips, [turn[0] + 5, turn[1] - 5])).toBe('turn');
    const corner = toCanvas(look, size, box.max);
    expect(gripAt(grips, [corner[0] + 10, corner[1] - 6])).toBe('size');
    expect(gripAt(grips, toCanvas(look, size, look.middle))).toBeNull();
  });

  it('moves, straight if it is told to', () => {
    expect(transformed('move', box, [1, 1], [1.5, 0.75], false)?.offset).toEqual([0.5, -0.25]);
    expect(transformed('move', box, [1, 1], [1.5, 0.75], true)?.offset).toEqual([0.5, 0]);
    expect(transformed('move', box, [1, 1], [1, 1], false)).toBeNull();
  });

  it('turns to the left around the middle, the short way', () => {
    expect(transformed('turn', box, [3, 2.5], [2, 3.5], false)?.angle).toBeCloseTo(Math.PI / 2);
    const across = transformed('turn', box, [1, 2.4], [1, 2.6], false)?.angle ?? 0;
    expect(across).toBeLessThan(0);
    expect(across).toBeGreaterThan(-0.3);
    expect(transformed('turn', box, [3, 2.5], [3, 2.8], true)?.angle).toBeCloseTo(Math.PI / 12);
    expect(transformed('turn', box, [3, 2.5], [3, 2.51], true)).toBeNull();
  });

  it('sizes by how far it is from the middle', () => {
    expect(transformed('size', box, [3, 2.5], [4, 2.5], false)?.factor).toEqual([2, 2]);
    expect(transformed('size', box, [3, 2.5], [2, 2.5], false)?.factor).toEqual([0.001, 0.001]);
    expect(transformed('size', box, [2, 2.5], [4, 2.5], false)).toBeNull();
  });
});
