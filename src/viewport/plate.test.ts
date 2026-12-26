import { describe, expect, it } from 'vitest';
import type { Bounds } from './camera';
import { plateUnder, withPlate } from './plate';

const sides = [0.22, 0.2] as const;
const box = (x: number, y: number, size: number): Bounds => ({
  min: [x - size / 2, y - size / 2, 0],
  max: [x + size / 2, y + size / 2, size],
});

describe('the plate of the printer', () => {
  it('lies in the middle of the world for as long as something stands on it', () => {
    const middle = { center: [0, 0], half: [0.11, 0.1] };
    expect(plateUnder(sides, null)).toEqual(middle);
    expect(plateUnder(sides, box(0, 0, 0.05))).toEqual(middle);
    expect(plateUnder(sides, box(0.1, -0.1, 0.05))).toEqual(middle);
    expect(plateUnder(sides, box(1, 1, 3))).toEqual(middle);
  });

  it('comes to a model that stands somewhere else', () => {
    expect(plateUnder(sides, box(3, 0, 1)).center).toEqual([3, 0]);
    expect(plateUnder(sides, box(0, -0.2, 0.05)).center).toEqual([0, -0.2]);
  });

  it('is seen together with the model', () => {
    const plate = plateUnder(sides, null);
    const ground = { min: [-0.11, -0.1, 0], max: [0.11, 0.1, 0] };
    expect(withPlate(null, plate)).toEqual(ground);
    expect(withPlate(box(0, 0, 0.05), plate)).toEqual({ ...ground, max: [0.11, 0.1, 0.05] });
    expect(withPlate(box(0, 0, 0.05), null)).toEqual(box(0, 0, 0.05));
    expect(withPlate(null, null)).toBeNull();
  });
});
