import { describe, expect, it, vi } from 'vitest';
import { DEFAULT_CAMERA, project, viewFrom } from './camera';
import { createMeasurer } from './measurer';
import type { Measurement } from './types';
import type { Vec3 } from './vectors';

const size = { width: 800, height: 600 };
const camera = viewFrom(DEFAULT_CAMERA, 'top');
const none = { shiftKey: false, ctrlKey: false };
const at = (point: Vec3) => {
  const place = project(camera, size, point);
  if (!place) throw new Error('not visible');
  return { x: place.x, y: place.y };
};

/** A square metre lying one metre above the ground, and nothing else. */
function setUp() {
  const corners: Vec3[] = [
    [0, 0, 1],
    [1, 0, 1],
    [1, 1, 1],
    [0, 1, 1],
  ];
  const onChange = vi.fn<(measurement: Measurement | null) => void>();
  const measurer = createMeasurer({
    session: {
      rayQuery({ origin, direction }) {
        const distance = (1 - origin[2]) / direction[2];
        const point: Vec3 = [
          origin[0] + direction[0] * distance,
          origin[1] + direction[1] * distance,
          1,
        ];
        const inside = [point[0], point[1]].every((value) => value >= 0 && value <= 1);
        return inside ? { object: 1, face: 0, point, distance } : null;
      },
      faceCorners: () => corners,
    },
    camera: () => camera,
    size,
    onChange,
  });
  return { measurer, onChange };
}
const close = (values: readonly number[]) =>
  values.map((value) => expect.closeTo(value, 6) as unknown);

describe('createMeasurer', () => {
  it('takes a corner that is near and the exact place otherwise', () => {
    const { measurer, onChange } = setUp();
    const drag = measurer.start(at([0.03, 0.02, 1]));
    drag?.move(at([0.5, 0.4, 1]), none);
    expect(onChange.mock.lastCall?.[0]?.offset).toEqual(close([0.5, 0.4, 0]));
    drag?.move(at([0.98, 0.99, 1]), none);
    expect(onChange.mock.lastCall?.[0]?.offset).toEqual(close([1, 1, 0]));
    drag?.finish(none);
    expect(onChange.mock.lastCall?.[0]).not.toBeNull();
  });

  it('reaches the ground beside the model', () => {
    const { measurer, onChange } = setUp();
    measurer.start(at([0.99, 0.99, 1]))?.move(at([-1, -1, 0]), none);
    expect(onChange.mock.lastCall?.[0]?.offset).toEqual(close([-2, -2, -1]));
  });

  it('leaves nothing behind when it is cancelled', () => {
    const { measurer, onChange } = setUp();
    const drag = measurer.start(at([0.5, 0.5, 1]));
    drag?.move(at([0.6, 0.5, 1]), none);
    drag?.cancel();
    expect(onChange).toHaveBeenLastCalledWith(null);
    onChange.mockClear();
    measurer.refresh();
    expect(onChange).not.toHaveBeenCalled();
  });
});
