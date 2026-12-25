import { describe, expect, it } from 'vitest';
import type { ViewSide } from '../../viewport';
import { cubeTurn, faceTransform, facing, hiddenSides, viewSides } from './cube';

type Vector = [number, number, number];

/** Applies the rotations of a CSS transform list to a direction, the last one first, as CSS does. */
function applyRotations(transform: string, direction: Vector): Vector {
  const steps = [...transform.matchAll(/rotate([XY])\((-?[\d.e-]+)(deg|rad)\)/g)].reverse();
  return steps.reduce<Vector>(([x, y, z], [, axis, amount, unit]) => {
    const angle = Number(amount) * (unit === 'deg' ? Math.PI / 180 : 1);
    const [cos, sin] = [Math.cos(angle), Math.sin(angle)];
    return axis === 'X'
      ? [x, y * cos - z * sin, y * sin + z * cos]
      : [x * cos + z * sin, y, -x * sin + z * cos];
  }, direction);
}

/** Where a direction on a face points on screen; the face's own text runs along x, with y down. */
function onScreen(side: ViewSide, yaw: number, pitch: number, direction: Vector): Vector {
  const transform = faceTransform(side).replace('var(--cube-turn)', cubeTurn({ yaw, pitch }));
  return applyRotations(transform, direction);
}

const quarter = Math.PI / 2;
/** From the contract: yaw 0 looks from the front (-Y); a quarter turn around Z leads to +X, the right. */
const cameras: Record<ViewSide, [yaw: number, pitch: number]> = {
  front: [0, 0],
  right: [quarter, 0],
  back: [Math.PI, 0],
  left: [-quarter, 0],
  top: [0, quarter],
  bottom: [0, -quarter],
};
const outwards: Vector = [0, 0, 1];
const textDown: Vector = [0, 1, 0];

describe('view cube', () => {
  it.each(viewSides)('shows %s to a camera on that side, with upright text', (side) => {
    const [yaw, pitch] = cameras[side];
    const closeTo = (expected: Vector) =>
      expected.map((value) => expect.closeTo(value, 6) as number);
    expect(onScreen(side, yaw, pitch, outwards)).toEqual(closeTo(outwards));
    expect(onScreen(side, yaw, pitch, textDown)).toEqual(closeTo(textDown));
  });

  it('puts the right face on the right of the front face', () => {
    expect(onScreen('right', 0.6, 0.5, outwards)[0]).toBeGreaterThan(0);
  });

  it('knows how much each face is turned to the camera', () => {
    for (const [yaw, pitch] of [
      [0.6, 0.5],
      [-2, -0.3],
      [3, 1.2],
    ] as const) {
      for (const side of viewSides) {
        expect(facing(side, { yaw, pitch })).toBeCloseTo(onScreen(side, yaw, pitch, outwards)[2]);
      }
    }
  });
});

describe('hiddenSides', () => {
  it('leaves front, right and top on the cube from the starting camera', () => {
    expect(hiddenSides({ yaw: 0.6, pitch: 0.5 })).toEqual(['back', 'left', 'bottom']);
  });

  it('keeps every other side reachable when looking straight at one', () => {
    for (const side of viewSides) {
      const [yaw, pitch] = cameras[side];
      expect(hiddenSides({ yaw, pitch })).toEqual(viewSides.filter((other) => other !== side));
    }
  });

  it('never needs more than the two rows of three', () => {
    for (let yaw = -3; yaw <= 3; yaw += 0.25) {
      for (let pitch = -1.5; pitch <= 1.5; pitch += 0.25) {
        expect(hiddenSides({ yaw, pitch }).length).toBeLessThanOrEqual(5);
      }
    }
  });
});
