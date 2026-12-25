import { describe, expect, it } from 'vitest';

import type { ObjectInfo } from '../session';
import { DEFAULT_CAMERA, nearestSide, viewFrom } from './camera';
import { placeForPicture } from './picture-place';
import { objectInfo } from './testing';
import type { ViewSide } from './types';

const SIZE = { width: 800, height: 600 };
const front = viewFrom(DEFAULT_CAMERA, 'front');

const box = (id: number, boundsMin: number[], boundsMax: number[], change = {}): ObjectInfo =>
  objectInfo(id, { ...change, boundsMin, boundsMax } as Partial<ObjectInfo>);
const cube = box(1, [-0.5, -0.5, 0], [0.5, 0.5, 1]);
const look = { opacity: 1, depth: 'scene', mirrored: false, locked: false } as const;
const asCard = { pointCount: 0, image: { image: 1, look } };

describe('nearestSide', () => {
  it.each<ViewSide>(['front', 'back', 'left', 'right', 'top', 'bottom'])('finds %s', (side) => {
    const { yaw, pitch } = viewFrom(DEFAULT_CAMERA, side);
    expect(nearestSide({ yaw, pitch })).toBe(side);
    // A little beside it is still that side.
    expect(nearestSide({ yaw: yaw + 0.3, pitch: pitch * 0.8 })).toBe(side);
  });
});

describe('placeForPicture', () => {
  it('stands on the ground behind the model, with a round width', () => {
    const { position, width, facing } = placeForPicture(front, SIZE, [600, 400], [cube]);
    expect(facing).toBe('front');
    expect([1, 2, 5]).toContain(Number(String(width).replace(/[0.]/g, '')));
    expect(position[1]).toBeGreaterThan(0.5);
    expect(position[2] - (width * 400) / 600 / 2).toBeGreaterThanOrEqual(-1e-9);
  });

  it('goes to the far side, whichever side the user looks from', () => {
    const place = (side: ViewSide) =>
      placeForPicture(viewFrom(DEFAULT_CAMERA, side), SIZE, [1, 1], [cube]).position;
    expect(place('back')[1]).toBeLessThan(-0.5);
    expect(place('right')[0]).toBeLessThan(-0.5);
    expect(place('left')[0]).toBeGreaterThan(0.5);
    expect(place('bottom')[2]).toBeGreaterThan(1);
  });

  it('lies just under the ground when seen from above', () => {
    const top = viewFrom(DEFAULT_CAMERA, 'top');
    const { position, facing } = placeForPicture(top, SIZE, [1, 1], [cube]);
    expect(facing).toBe('top');
    expect(position[2]).toBeLessThan(0);
    expect(position[2]).toBeGreaterThan(-0.05);
  });

  it('is in the middle of an empty scene, and hidden objects do not count', () => {
    const hidden = { ...cube, visible: false };
    expect(placeForPicture(front, SIZE, [1, 1], []).position[1]).toBe(0);
    expect(placeForPicture(front, SIZE, [1, 1], [hidden]).position[1]).toBe(0);
  });

  it('puts the next picture beside the one that is there', () => {
    const first = placeForPicture(front, SIZE, [1, 1], [cube]);
    const [x, y, z] = first.position;
    const half = first.width / 2;
    const card = box(2, [x - half, y, z - half], [x + half, y, z + half], asCard);
    const second = placeForPicture(front, SIZE, [1, 1], [cube, card]);
    expect(second.position[0] - half).toBeGreaterThan(x + half);
    expect(second.position[1]).toBe(y);
  });

  it('knows whether all of it can be seen', () => {
    expect(placeForPicture(front, SIZE, [1, 1], [cube]).isInView).toBe(true);
    const up = { ...front, target: [0, 0, -50] as [number, number, number] };
    expect(placeForPicture(up, SIZE, [1, 1], [cube]).isInView).toBe(false);
  });
});
