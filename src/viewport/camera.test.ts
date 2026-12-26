import { describe, expect, it } from 'vitest';

import {
  DEFAULT_CAMERA,
  FIELD_OF_VIEW,
  MAX_DISTANCE,
  MIN_DISTANCE,
  blendCameras,
  cameraBasis,
  clipPlanes,
  eyePosition,
  exactSide,
  atLeast,
  facing,
  frameBounds,
  gridSpacing,
  isUncovered,
  normalizeCamera,
  orbit,
  pan,
  project as placeOf,
  rayThrough,
  viewFrom,
  zoom,
  type Bounds,
  type Vec3,
} from './camera';
import type { CameraState, ViewSide } from './types';
import { moved } from './vectors';

const SIDES: ViewSide[] = ['front', 'back', 'left', 'right', 'top', 'bottom'];
const VIEW_HEIGHT = 600;

function expectVector(actual: Vec3, expected: Vec3) {
  actual.forEach((value, axis) => expect(value).toBeCloseTo(expected[axis] ?? NaN, 6));
}

/** Where a point lands on the screen, in pixels from the centre, x to the right and y down. */
function project(camera: CameraState, point: Vec3): { x: number; y: number; depth: number } {
  const { right, up, back } = cameraBasis(camera);
  const eye = eyePosition(camera);
  const along = (axis: Vec3) =>
    axis.reduce((sum, value, i) => sum + value * ((point[i] ?? 0) - (eye[i] ?? 0)), 0);
  const depth = -along(back);
  const scale = VIEW_HEIGHT / 2 / Math.tan(FIELD_OF_VIEW / 2) / depth;
  return { x: along(right) * scale, y: -along(up) * scale, depth };
}

describe('cameraBasis', () => {
  it.each<[ViewSide, Vec3, Vec3, Vec3]>([
    // side, eye direction, screen right, screen up
    ['front', [0, -1, 0], [1, 0, 0], [0, 0, 1]],
    ['back', [0, 1, 0], [-1, 0, 0], [0, 0, 1]],
    ['right', [1, 0, 0], [0, 1, 0], [0, 0, 1]],
    ['left', [-1, 0, 0], [0, -1, 0], [0, 0, 1]],
    ['top', [0, 0, 1], [1, 0, 0], [0, 1, 0]],
    ['bottom', [0, 0, -1], [1, 0, 0], [0, -1, 0]],
  ])('looks from the %s', (side, back, right, up) => {
    const basis = cameraBasis(viewFrom(DEFAULT_CAMERA, side));
    expectVector(basis.back, back);
    expectVector(basis.right, right);
    expectVector(basis.up, up);
  });

  it('is right-handed everywhere, so nothing is mirrored', () => {
    for (const yaw of [-3, -1, 0, 0.6, 2]) {
      for (const pitch of [-1.5, -0.4, 0, 0.5, Math.PI / 2]) {
        const { right: r, up: u, back } = cameraBasis({ yaw, pitch });
        expectVector(
          [r[1] * u[2] - r[2] * u[1], r[2] * u[0] - r[0] * u[2], r[0] * u[1] - r[1] * u[0]],
          back,
        );
      }
    }
  });
});

describe('facing', () => {
  const seenFrom = (camera: CameraState) => cameraBasis(camera).back;
  const along = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

  it('leaves a camera alone that sees the side already, and one without a side', () => {
    const front = viewFrom(DEFAULT_CAMERA, 'front');
    expect(facing(front, [0, -1, 0])).toBe(front);
    expect(facing(front, [0.5, -Math.sqrt(0.75), 0])).toBe(front);
    expect(facing(front, null)).toBe(front);
  });

  it('turns until the side is seen well, but not straight at it', () => {
    const cameras = [DEFAULT_CAMERA, ...SIDES.map((side) => viewFrom(DEFAULT_CAMERA, side))];
    const directions: Vec3[] = [
      ...([
        [0, 0, -1],
        [0, 0, 1],
        [0, 1, 0],
        [-1, 0, 0],
      ] as Vec3[]),
      ...([
        [0.6, 0.8, 0],
        [-0.48, 0.6, -0.64],
      ] as Vec3[]),
    ];
    for (const camera of cameras) {
      for (const direction of directions) {
        const turned = facing(camera, direction);
        expect(along(seenFrom(turned), direction)).toBeGreaterThan(0.33);
        expect([turned.target, turned.distance]).toEqual([camera.target, camera.distance]);
        if (turned === camera) continue;
        // From an angle one sees where on the model it is.
        expect(along(seenFrom(turned), direction)).toBeCloseTo(Math.cos(Math.PI / 5), 5);
      }
    }
  });

  it('goes the short way', () => {
    const front = viewFrom(DEFAULT_CAMERA, 'front');
    const [x, , z] = seenFrom(facing(front, [1, 0, 0]));
    expect(z).toBeCloseTo(0, 6);
    expect(x).toBeGreaterThan(0);
    // Between where it was and the side, not beyond it.
    expect(seenFrom(facing(front, [1, 0, 0]))[1]).toBeLessThan(0);
  });
});

describe('orbit', () => {
  const nearPoint: Vec3 = [0, -1, 0];
  const front = viewFrom(DEFAULT_CAMERA, 'front');

  it('turns the model with the pointer', () => {
    expect(project(orbit(front, 50, 0), nearPoint).x).toBeGreaterThan(1);
    expect(project(orbit(front, 0, 50), nearPoint).y).toBeGreaterThan(1);
  });

  it('keeps the target and the distance', () => {
    expect(orbit(DEFAULT_CAMERA, 30, -20)).toMatchObject({
      target: DEFAULT_CAMERA.target,
      distance: DEFAULT_CAMERA.distance,
    });
  });

  it('stops short of the poles, also when it starts exactly on one', () => {
    for (const camera of [orbit(front, 0, 1e5), orbit(viewFrom(front, 'top'), 5, 0)]) {
      expect(camera.pitch).toBeLessThan(Math.PI / 2);
      expect(camera.pitch).toBeGreaterThan(Math.PI / 2 - 0.02);
    }
    expect(orbit(front, 0, -1e5).pitch).toBeGreaterThan(-Math.PI / 2);
  });

  it('keeps yaw within one turn', () => {
    let camera = front;
    for (let i = 0; i < 100; i += 1) {
      camera = orbit(camera, 77, 0);
      expect(Math.abs(camera.yaw)).toBeLessThanOrEqual(Math.PI);
    }
  });
});

describe('pan', () => {
  it.each([DEFAULT_CAMERA, { ...DEFAULT_CAMERA, distance: 400 }, viewFrom(DEFAULT_CAMERA, 'top')])(
    'keeps the target under the pointer',
    (camera) => {
      const moved = project(pan(camera, 40, -25, VIEW_HEIGHT), camera.target);
      expect(moved.x).toBeCloseTo(40, 6);
      expect(moved.y).toBeCloseTo(-25, 6);
    },
  );
});

describe('zoom', () => {
  it('moves closer for positive pixels and is undone by the opposite', () => {
    const closer = zoom(DEFAULT_CAMERA, 80);
    expect(closer.distance).toBeLessThan(DEFAULT_CAMERA.distance);
    expect(zoom(closer, -80).distance).toBeCloseTo(DEFAULT_CAMERA.distance, 9);
  });

  it('stops at the limits', () => {
    expect(zoom(DEFAULT_CAMERA, 1e6).distance).toBe(MIN_DISTANCE);
    expect(zoom(DEFAULT_CAMERA, -1e6).distance).toBe(MAX_DISTANCE);
  });
});

describe('frameBounds', () => {
  const bounds: Bounds = { min: [1, 2, 0], max: [4, 3, 8] };
  const corners = [1, 4].flatMap((x) => [2, 3].flatMap((y) => [0, 8].map((z): Vec3 => [x, y, z])));

  it.each([0.5, 1, 16 / 9])('shows everything from every side at aspect %f', (aspect) => {
    for (const start of [DEFAULT_CAMERA, ...SIDES.map((side) => viewFrom(DEFAULT_CAMERA, side))]) {
      const camera = frameBounds(start, bounds, aspect);
      expect([camera.yaw, camera.pitch]).toEqual([start.yaw, start.pitch]);
      const seen = corners.map((corner) => project(camera, corner));
      const fill = Math.max(
        ...seen.flatMap(({ x, y }) => [
          Math.abs(x) / ((VIEW_HEIGHT / 2) * aspect),
          Math.abs(y) / (VIEW_HEIGHT / 2),
        ]),
      );
      expect(Math.min(...seen.map(({ depth }) => depth))).toBeGreaterThan(0);
      expect(fill).toBeLessThan(0.95);
      expect(fill).toBeGreaterThan(0.6);
    }
  });

  it('returns to the starting place when the scene is empty', () => {
    const lost: CameraState = {
      ...DEFAULT_CAMERA,
      target: [900, 0, 5],
      distance: 3000,
      yaw: 1,
      pitch: 0.2,
    };
    expect(frameBounds(lost, null, 1)).toEqual({ ...DEFAULT_CAMERA, yaw: 1, pitch: 0.2 });
  });

  it('allows a single point', () => {
    const point: Bounds = { min: [1, 1, 1], max: [1, 1, 1] };
    expect(frameBounds(DEFAULT_CAMERA, point, 1).distance).toBe(MIN_DISTANCE);
  });
});

describe('isUncovered', () => {
  const size = { width: 800, height: 600 };
  const box = { min: [-0.5, -0.5, 0], max: [0.5, 0.5, 1] } satisfies Bounds;
  const isSeen = (left: number, right: number, camera = DEFAULT_CAMERA) =>
    isUncovered(camera, size, box, { left, right });

  it('counts what the controls cover as not seen', () => {
    expect(isSeen(0, 0)).toBe(true);
    expect(isSeen(190, 190)).toBe(true);
    expect(isSeen(0, 350)).toBe(false);
    expect(isSeen(350, 0)).toBe(false);
  });

  it('knows what lies outside of the view or behind the eye', () => {
    expect(isSeen(0, 0, { ...DEFAULT_CAMERA, distance: 1 })).toBe(false);
    expect(isSeen(0, 0, { ...DEFAULT_CAMERA, target: [0, 0, 5] })).toBe(false);
    expect(isSeen(0, 0, { ...DEFAULT_CAMERA, target: [-9, 9, 0] })).toBe(false);
  });
});

describe('blendCameras', () => {
  it('goes the short way round', () => {
    const from = { ...DEFAULT_CAMERA, yaw: 3 };
    const middle = blendCameras(from, { ...DEFAULT_CAMERA, yaw: -3 }, 0.5);
    expect(Math.abs(middle.yaw)).toBeCloseTo(Math.PI, 6);
  });

  it('ends exactly at the destination', () => {
    const to = viewFrom(DEFAULT_CAMERA, 'back');
    expect(blendCameras(DEFAULT_CAMERA, to, 1)).toBe(to);
  });
});

describe('normalizeCamera', () => {
  it('leaves valid values alone and copies the target', () => {
    const camera = viewFrom(DEFAULT_CAMERA, 'back');
    const normalized = normalizeCamera(camera);
    expect(normalized).toEqual(camera);
    expect(normalized.target).not.toBe(camera.target);
  });

  it('limits the rest', () => {
    const wild: CameraState = { ...DEFAULT_CAMERA, distance: 0, yaw: 7, pitch: 9 };
    const { distance, yaw, pitch } = normalizeCamera(wild);
    expect(distance).toBe(MIN_DISTANCE);
    expect(yaw).toBeCloseTo(7 - 2 * Math.PI, 9);
    expect(pitch).toBe(Math.PI / 2);
  });
});

describe('clipPlanes', () => {
  it.each([MIN_DISTANCE, 6, MAX_DISTANCE])('contains target, objects and grid at %f m', (d) => {
    const camera = { ...DEFAULT_CAMERA, distance: d };
    const bounds: Bounds = { min: [-50, -50, 0], max: [50, 900, 3] };
    const { near, far } = clipPlanes(camera, bounds, 30);
    const farthest = project(camera, [-50, 900, 0]).depth;
    expect(near).toBeGreaterThan(0);
    expect(near).toBeLessThan(d);
    expect(far).toBeGreaterThan(Math.max(d, farthest, 30));
  });
});

describe('the flat view', () => {
  const flat: CameraState = { ...DEFAULT_CAMERA, target: [1, 2, 0.5], flat: true };
  const size = { width: 800, height: 600 };

  it('shows equal lengths equally long however far away they are', () => {
    const { right, back } = cameraBasis(flat);
    const lengthAt = (depth: number) => {
      const from = moved(flat.target, back, depth);
      const [a, b] = [from, moved(from, right, 1)].map((point) => placeOf(flat, size, point));
      return (b?.x ?? NaN) - (a?.x ?? NaN);
    };
    expect(lengthAt(-20)).toBeCloseTo(lengthAt(0), 9);
    // Behind the eye as well.
    expect(lengthAt(50)).toBeCloseTo(lengthAt(0), 9);
    // The same as in perspective at the middle, so that nothing jumps when it is switched on.
    const natural = placeOf({ ...flat, flat: false }, size, moved(flat.target, right, 1));
    expect((natural?.x ?? NaN) - 400).toBeCloseTo(lengthAt(0), 9);
  });

  it('has lines of sight that lead back to their pixel', () => {
    const pixel = { x: 130, y: 470 };
    const { origin, direction } = rayThrough(flat, pixel, size);
    const place = placeOf(flat, size, moved(origin, direction, 1e6 + 12));
    expect(place?.x).toBeCloseTo(pixel.x, 4);
    expect(place?.y).toBeCloseTo(pixel.y, 4);
  });

  it('fits everything into the picture', () => {
    const bounds: Bounds = { min: [-4, -1, 0], max: [4, 1, 3] };
    const framed = frameBounds(flat, bounds, 800 / 600);
    for (const x of [-4, 4]) {
      for (const y of [-1, 1]) {
        for (const z of [0, 3]) {
          const place = placeOf(framed, size, [x, y, z]);
          expect(Math.abs((place?.x ?? NaN) - 400)).toBeLessThan(400);
          expect(Math.abs((place?.y ?? NaN) - 300)).toBeLessThan(300);
        }
      }
    }
  });

  it('knows when it looks exactly from one side', () => {
    expect(exactSide(viewFrom(flat, 'left'))).toBe('left');
    expect(exactSide(viewFrom(flat, 'back'))).toBe('back');
    expect(exactSide(orbit(viewFrom(flat, 'left'), 1, 0))).toBeNull();
    // What was computed is hardly ever exact, and half a turn is the same either way round.
    expect(exactSide({ yaw: 1e-7, pitch: Math.PI / 2 - 1e-6 })).toBe('top');
    expect(exactSide({ yaw: -Math.PI, pitch: 0 })).toBe('back');
  });
});

it('gives a flat or tiny box some room around its middle', () => {
  const edge = { min: [1, 0, 2], max: [1, 4, 2] } satisfies Bounds;
  expect(atLeast(edge, 1)).toEqual({ min: [0.5, 0, 1.5], max: [1.5, 4, 2.5] });
  expect(atLeast(edge, 0)).toEqual(edge);
});

describe('gridSpacing', () => {
  it('follows the distance in powers of ten and fades before it changes', () => {
    expect(gridSpacing(DEFAULT_CAMERA)).toEqual({ spacing: 1, strength: 1 });
    expect(gridSpacing({ distance: 0.5 }).spacing).toBe(0.1);
    expect(gridSpacing({ distance: 300 }).spacing).toBe(100);
    expect(gridSpacing({ distance: 19.9 }).strength).toBeLessThan(0.01);
    expect(gridSpacing({ distance: 20 })).toEqual({ spacing: 10, strength: 1 });
  });
});
