import { describe, expect, it } from 'vitest';
import { DEFAULT_CAMERA, rayThrough } from './camera';
import { screenViewOf } from './sight';

const size = { width: 800, height: 600 };

describe('the view for the core', () => {
  it('has the corners in the order the core expects, in CSS pixels', () => {
    const { corners, size: pixels } = screenViewOf(DEFAULT_CAMERA, size, false);
    const places = [
      { x: 0, y: 0 },
      { x: 800, y: 0 },
      { x: 800, y: 600 },
      { x: 0, y: 600 },
    ];
    expect(corners).toEqual(places.map((place) => rayThrough(DEFAULT_CAMERA, place, size)));
    expect(pixels).toEqual([800, 600]);
  });

  it('says whether one looks through, and from where', () => {
    expect(screenViewOf(DEFAULT_CAMERA, size, true).sight.through).toBe(true);
    const flat = screenViewOf({ ...DEFAULT_CAMERA, flat: true }, size, false).sight;
    expect([flat.eye, flat.through]).toEqual([null, false]);
  });
});
