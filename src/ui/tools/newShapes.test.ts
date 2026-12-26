import { describe, expect, it } from 'vitest';
import { DEFAULT_CAMERA, newShapeScale } from '../../viewport';
import { useUi } from '../state/store';
import { resized, scaleForNew } from './newShapes';

describe('the size of a new shape', () => {
  it('is the usual one for as long as it can be seen well', () => {
    for (const distance of [2, 6, 40, 3000]) expect(newShapeScale({ distance }, 1)).toBe(1);
    // Back from something small.
    expect(newShapeScale({ distance: 6 }, 0.05)).toBe(1);
  });

  it('is a round number that suits the view where that shows only something small', () => {
    const scales = [1.9, 1, 0.57, 0.3, 0.05, 0.01].map((distance) =>
      newShapeScale({ distance }, 1),
    );
    expect(scales).toEqual([0.2, 0.1, 0.05, 0.02, 0.005, 0.001]);
    // Between a twelfth and a quarter of the height of the view.
    for (let distance = 0.01; distance < 2; distance *= 1.07) {
      const share = newShapeScale({ distance }, 1) / (0.728 * distance);
      expect(share).toBeGreaterThan(0.08);
      expect(share).toBeLessThan(0.23);
    }
  });

  it('stays the same for shapes that are added after each other', () => {
    // The view goes back a little with every one of them.
    for (const distance of [0.57, 0.8, 1.2]) {
      expect(newShapeScale({ distance }, 0.05)).toBe(0.05);
    }
    expect(newShapeScale({ distance: 1.9 }, 0.05)).toBe(0.2);
    expect(newShapeScale({ distance: 0.08 }, 0.05)).toBe(0.01);
  });

  it('is what a lesson counts on, however close the user looks', () => {
    const closeUp = { getCamera: () => ({ ...DEFAULT_CAMERA, distance: 0.5 }) };
    useUi.setState({ fixedShapeScale: 1 });
    expect(scaleForNew(closeUp)).toBe(1);
    useUi.setState({ fixedShapeScale: null });
    expect(scaleForNew(closeUp)).toBe(0.05);
    expect(useUi.getState().shapeScale).toBe(0.05);
  });

  it('changes lengths and not how finely something is divided', () => {
    const counts = { segments: 48, tubeSegments: 16 };
    const torus = { kind: 'torus', radius: 0.375, tubeRadius: 0.125, ...counts } as const;
    expect(resized(torus, 0.1)).toEqual({ ...torus, radius: 0.0375, tubeRadius: 0.0125 });
    expect(resized({ kind: 'cube', size: 1 }, 1)).toEqual({ kind: 'cube', size: 1 });
  });
});
