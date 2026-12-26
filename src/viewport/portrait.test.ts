import { PerspectiveCamera, Vector3 } from 'three';
import { expect, it } from 'vitest';
import { DEFAULT_CAMERA } from './camera';
import { placeAt, upright } from './portrait';

it('turns the rows round and takes the transparency out of the colours', () => {
  // Below a half covered red and nothing, above two full greys.
  const pixels = Uint8Array.of(
    ...[100, 0, 0, 128, 0, 0, 0, 0],
    ...[10, 10, 10, 255, 20, 20, 20, 255],
  );
  expect([...upright(pixels, 2)]).toEqual([
    ...[10, 10, 10, 255, 20, 20, 20, 255],
    ...[199, 0, 0, 128, 0, 0, 0, 0],
  ]);
});

it('looks at the target of the camera, with the head up', () => {
  const eye = new PerspectiveCamera();
  placeAt(eye, { ...DEFAULT_CAMERA, target: [1, 2, 3] });
  eye.updateMatrixWorld();
  const middle = new Vector3(1, 2, 3).project(eye);
  expect(middle.x).toBeCloseTo(0);
  expect(middle.y).toBeCloseTo(0);
  expect(new Vector3(1, 2, 3.5).project(eye).y).toBeGreaterThan(0);
});
