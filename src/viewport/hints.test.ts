import {
  BufferGeometry,
  Color,
  Material,
  Matrix4,
  OrthographicCamera,
  PerspectiveCamera,
  Scene,
  Vector3,
  type WebGLRenderer,
} from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { CoreSession, ObjectInfo } from '../session';
import {
  DEFAULT_CAMERA,
  FIELD_OF_VIEW,
  cameraBasis,
  eyePosition,
  frameBounds,
  project,
} from './camera';
import type { Eye } from './gizmo';
import { createHintLayer, focusBounds, type Hints, type HintTheme } from './hints';
import {
  HINT_ARROW_LENGTH,
  arrowShape,
  faceShape,
  ghostScale,
  hasArrived,
  isPulsing,
  placeArrow,
  pulseAt,
  type ArrowPlace,
} from './hintShapes';
import { objectInfo } from './testing';
import type { CameraState } from './types';
import type { Vec3 } from './vectors';

const noHints: Hints = { focus: null, ghost: null, arrow: null, pick: null };

/** A cube of one metre that stands on the ground, stretched to `size`. */
function box(id: number, size: Vec3 = [1, 1, 1], position: Vec3 = [0, 0, 0]): ObjectInfo {
  const [x, y, z] = position;
  return objectInfo(id, {
    transform: { position, rotation: [0, 0, 0, 1], scale: size },
    size,
    ...{ localMin: [-0.5, -0.5, 0], localMax: [0.5, 0.5, 1] },
    boundsMin: [x - size[0] / 2, y - size[1] / 2, z],
    boundsMax: [x + size[0] / 2, y + size[1] / 2, z + size[2]],
  });
}

describe('ghostScale', () => {
  it('reaches the wanted size from the mesh, whatever the object measures now', () => {
    expect(ghostScale(box(1, [3, 1, 7]), [2, 1, 0.05])).toEqual([2, 1, 0.05]);
  });

  it('keeps a mirrored side mirrored and leaves a flat one alone', () => {
    const plane = objectInfo(1, {
      transform: { position: [0, 0, 0], rotation: [0, 0, 0, 1], scale: [-1, 1, 3] },
      ...{ localMin: [-1, -1, 0], localMax: [1, 1, 0] },
    });
    expect(ghostScale(plane, [4, 1, 5])).toEqual([-2, 0.5, 3]);
  });
});

describe('hasArrived', () => {
  const wanted = { size: [1.4, 1, 0.05] as Vec3, position: [0, 0, 0.7] as Vec3 };

  it('allows a small error, measured by the longest side', () => {
    expect(hasArrived(box(1, [1.4, 1, 0.05], [0, 0, 0.7]), wanted)).toBe(true);
    expect(hasArrived(box(1, [1.37, 1.02, 0.08], [0.03, -0.03, 0.72]), wanted)).toBe(true);
  });

  it('is false while the size or the place is off', () => {
    expect(hasArrived(box(1, [1.3, 1, 0.05], [0, 0, 0.7]), wanted)).toBe(false);
    expect(hasArrived(box(1, [1.4, 1, 0.05], [0, 0, 0.6]), wanted)).toBe(false);
  });

  it('does not wait for a thickness that a flat object cannot get', () => {
    const plane = objectInfo(1, { size: [1, 1, 0] });
    expect(hasArrived(plane, { size: [1, 1, 0.5], position: [0, 0, 0] })).toBe(true);
  });
});

describe('focusBounds', () => {
  const ghost = { object: 1, size: [1, 1, 3] as Vec3, position: [4, 0, 0] as Vec3 };

  it('contains the object and its ghost', () => {
    const bounds = focusBounds([box(1)], { focus: 1, ghost });
    expect(bounds?.min.map((value) => Number(value.toFixed(6)))).toEqual([-0.5, -0.5, 0]);
    expect(bounds?.max.map((value) => Number(value.toFixed(6)))).toEqual([4.5, 0.5, 3]);
  });

  it('leaves out the ghost of another object', () => {
    const bounds = focusBounds([box(1), box(2, [1, 1, 1], [9, 0, 0])], { focus: 2, ghost });
    expect(bounds?.min[0]).toBeLessThan(8.6);
    expect(bounds?.max[0]).toBeLessThan(11);
    expect(bounds?.min[0]).toBeGreaterThan(7);
  });

  it('contains several objects, and has room for an arrow', () => {
    const objects = [box(1), box(2, [1, 1, 1], [9, 0, 0]), box(3, [1, 1, 1], [0, 90, 0])];
    const both = focusBounds(objects.slice(0, 2), { focus: [1, 2, 7], ghost: null });
    expect([both?.min[0], both?.max[0]]).toEqual([-0.5, 9.5]);
    const arrow = { from: [0.5, 0, 0.5] as Vec3, direction: [7, 0, 0] as Vec3 };
    const wide = focusBounds([box(1)], { focus: 1, ghost: null, arrow });
    expect(wide).toEqual({ min: [-0.5, -0.5, 0], max: [1, 0.5, 1] });
    expect(focusBounds(objects, { focus: [], ghost: null, arrow })).toBeNull();
  });

  it('leaves room on both sides for what is going to appear there', () => {
    const table = [box(1, [2, 1, 1])];
    expect(focusBounds(table, { focus: 1, ghost: null, room: 1 })).toEqual({
      ...{ min: [-3, -0.5, 0], max: [3, 0.5, 1] },
    });
  });

  it('keeps some of the scene around a small object', () => {
    const objects = [box(1, [4, 4, 1]), box(2, [0.1, 0.1, 0.1], [2, 0, 0])];
    const bounds = focusBounds(objects, { focus: 2, ghost: null });
    expect((bounds?.max[0] ?? 0) - (bounds?.min[0] ?? 0)).toBeCloseTo(1.0125, 3);
  });

  it('has nothing to say about a hidden or missing object', () => {
    const hidden = { ...box(1), visible: false, seen: false };
    expect(focusBounds([hidden], { focus: 1, ghost: null })).toBeNull();
    expect(focusBounds([box(1)], { focus: 7, ghost: null })).toBeNull();
    expect(focusBounds([box(1)], { focus: null, ghost })).toBeNull();
  });

  it('gives a camera in whose picture all of it lies', () => {
    const bounds = focusBounds([box(1)], { focus: 1, ghost });
    const camera = frameBounds(DEFAULT_CAMERA, bounds, 2);
    for (const corner of [[-0.5, -0.5, 0] as Vec3, [4.5, 0.5, 3] as Vec3]) {
      const place = project(camera, { width: 800, height: 400 }, corner);
      expect(place?.x).toBeGreaterThan(0);
      expect(place?.x).toBeLessThan(800);
      expect(place?.y).toBeGreaterThan(0);
      expect(place?.y).toBeLessThan(400);
    }
  });
});

/** Two faces: a square in two triangles, and a triangle. */
const buffers = {
  positions: new Float32Array([0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0, 5, 0, 0, 6, 0, 0, 5, 1, 0]),
  normals: new Float32Array(21).fill(0.5),
  indices: new Uint32Array([0, 1, 2, 0, 2, 3, 4, 5, 6]),
  triangleFaces: new Uint32Array([0, 0, 1]),
};

describe('faceShape', () => {
  const shapeOf = (face: number) =>
    faceShape(buffers.positions, buffers.indices, buffers.triangleFaces, face);

  it('cuts out one face and counts its points from zero', () => {
    expect(shapeOf(0)?.triangles).toEqual(new Uint32Array([0, 1, 2, 0, 2, 3]));
    expect(shapeOf(0)?.points).toHaveLength(12);
    expect(shapeOf(1)?.triangles).toEqual(new Uint32Array([0, 1, 2]));
    expect(shapeOf(1)?.points).toEqual(new Float32Array([5, 0, 0, 6, 0, 0, 5, 1, 0]));
  });

  it('is null for a face that is gone', () => {
    expect(shapeOf(2)).toBeNull();
  });
});

describe('arrowShape', () => {
  it('has the same rim on all sides', () => {
    const [plain, rimmed] = [arrowShape().points, arrowShape(3).points];
    // The tail, the side of the shaft and the back of the head move by exactly the rim.
    expect((rimmed[0] ?? 0) - (plain[0] ?? 0)).toBeCloseTo(-3);
    expect((rimmed[1] ?? 0) - (plain[1] ?? 0)).toBeCloseTo(-3);
    expect((rimmed[13] ?? 0) - (plain[13] ?? 0)).toBeCloseTo(-3);
    // The slanted side too: its distance from the old corner of the head.
    const [x, y, tip] = [rimmed[15] ?? 0, rimmed[16] ?? 0, rimmed[19] ?? 0];
    const [cornerX, cornerY] = [plain[15] ?? 0, plain[16] ?? 0];
    const away = Math.abs(x * (cornerY - tip) - (y - tip) * cornerX) / Math.hypot(x, y - tip);
    expect(away).toBeCloseTo(3);
  });
});

const size = { width: 1000, height: 600 };

/** As the view places its cameras. */
function eyeFor(camera: CameraState): Eye {
  const { right, up, back } = cameraBasis(camera);
  const height = 2 * camera.distance * Math.tan(FIELD_OF_VIEW / 2);
  const width = (height * size.width) / size.height;
  const eye = camera.flat
    ? new OrthographicCamera(-width / 2, width / 2, height / 2, -height / 2, -100, 100)
    : new PerspectiveCamera((FIELD_OF_VIEW * 180) / Math.PI, size.width / size.height, 0.05, 100);
  const turned = new Matrix4().makeBasis(
    new Vector3(...right),
    new Vector3(...up),
    new Vector3(...back),
  );
  eye.quaternion.setFromRotationMatrix(turned);
  eye.position.set(...eyePosition(camera));
  eye.updateProjectionMatrix();
  eye.updateMatrixWorld();
  return eye;
}

describe.each([false, true])('placeArrow, flat view: %s', (flat) => {
  const front: CameraState = { target: [0, 0, 0], distance: 5, yaw: 0, pitch: 0, flat };
  const placed = (camera: CameraState, from: Vec3, direction: Vec3) => {
    const place: ArrowPlace = {
      ...{ x: 0, y: 0, alongX: 0, alongY: 0 },
      ...{ length: 0, roundness: 0, isTowards: false },
    };
    return placeArrow(eyeFor(camera), size, from, direction, place) ? place : null;
  };

  it('begins where the picture shows its place, and has its full length from the side', () => {
    const from: Vec3 = [0.7, 0.4, 0.5];
    const place = placed(front, from, [2, 0, 0]);
    const expected = project(front, size, from);
    expect(place?.x).toBeCloseTo((expected?.x ?? 0) - size.width / 2, 3);
    expect(place?.y).toBeCloseTo(size.height / 2 - (expected?.y ?? 0), 3);
    expect([place?.alongX, place?.alongY]).toEqual([expect.closeTo(1), expect.closeTo(0)]);
    expect(place?.length).toBeCloseTo(HINT_ARROW_LENGTH, 3);
    expect(place?.roundness).toBeCloseTo(0, 2);
  });

  it('is equally long near and far', () => {
    const near = placed(front, [0, -3, 0], [0, 0, 1]);
    const far = placed({ ...front, distance: 80 }, [0, 0, 0], [0, 0, 1]);
    expect(near?.length).toBeCloseTo(HINT_ARROW_LENGTH, 3);
    expect(far?.length).toBeCloseTo(HINT_ARROW_LENGTH, 3);
  });

  it('stays long enough when it points almost at the eye', () => {
    const towards = placed(front, [0, 0, 0], [0.2, -1, 0]);
    expect(towards?.isTowards).toBe(true);
    expect(towards?.alongX).toBeCloseTo(1);
    expect(towards?.length).toBeGreaterThan(HINT_ARROW_LENGTH / 2);
    expect(towards?.roundness).toBeGreaterThan(0.9);
    expect(placed(front, [0, 0, 0], [0.2, 1, 0])?.isTowards).toBe(false);
  });

  it('claims no direction when it points exactly at the eye', () => {
    const place = placed(front, [0, 0, 0], [0, -1, 0]);
    expect([place?.alongX, place?.alongY]).toEqual([0, 0]);
    expect(place?.roundness).toBeCloseTo(1);
  });

  it('is gone behind the eye, which only the natural view has', () => {
    expect(placed(front, [0, -9, 0], [1, 0, 0]) === null).toBe(!flat);
  });
});

describe('pulseAt', () => {
  it('begins and ends at full strength, then rests', () => {
    expect(pulseAt(0)).toBe(1);
    let end = 0;
    while (isPulsing(end)) end += 10;
    expect(pulseAt(end - 10)).toBeGreaterThan(0.99);
    expect(pulseAt(end)).toBe(1);
    expect(end).toBeLessThan(10_000);
  });

  it('is slow: a whole beat takes more than a second', () => {
    const lowest = Array.from({ length: 100 }, (_, step) => pulseAt(step * 10));
    expect(lowest.indexOf(Math.min(...lowest))).toBeGreaterThan(50);
    expect(Math.min(...lowest)).toBeGreaterThan(0.3);
  });
});

describe('createHintLayer', () => {
  const theme = Object.fromEntries(
    [
      ...['background', 'grid', 'gridMajor', 'axisX', 'axisY', 'axisZ', 'surface', 'backface'],
      ...['edge', 'meshLine', 'sharp', 'selection', 'handle', 'highlight', 'guide', 'mark'],
    ].map((name) => [name, new Color()]),
  ) as HintTheme;
  const eye = eyeFor(DEFAULT_CAMERA);
  const ghost = { object: 1, size: [2, 1, 1] as Vec3, position: [0, 0, 0] as Vec3 };
  const pick = { object: 1, face: 0 };
  const arrow = { from: [0, 0, 0] as Vec3, direction: [1, 0, 0] as Vec3 };

  function setUp({ isCalm = false } = {}) {
    const reads: number[] = [];
    const session = {
      withRenderBuffers(meshId: number, read: (views: typeof buffers) => unknown) {
        reads.push(meshId);
        return read(buffers);
      },
    } as unknown as CoreSession;
    // Enough of a renderer for the outline of the ghost as well.
    const render = vi.fn<(scene: Scene) => void>();
    const nothing = () => undefined;
    const renderer = {
      ...{ autoClear: true, render, getClearAlpha: () => 1, setClearColor: nothing },
      ...{ getClearColor: nothing, setRenderTarget: nothing },
      getDrawingBufferSize: (into: { set(x: number, y: number): void }) => {
        into.set(1000, 600);
      },
    } as unknown as WebGLRenderer;
    const requestDraw = vi.fn();
    const layer = createHintLayer(theme, requestDraw, () => isCalm);
    const draw = () => {
      render.mockClear();
      layer.draw(renderer, eye, size, 1);
      return render.mock.calls.length;
    };
    const show = (hints: Partial<Hints> | null, objects = [box(1)], changed: number[] = []) => {
      layer.set(hints && { ...noHints, ...hints });
      layer.sync(session, objects, new Set(changed));
      return draw();
    };
    return { layer, reads, renderer, requestDraw, draw, show };
  }

  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it('draws nothing and asks for nothing without a hint', () => {
    const { show, requestDraw } = setUp();
    expect(show(null)).toBe(0);
    expect(show({ focus: 1 })).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
    expect(requestDraw).not.toHaveBeenCalled();
  });

  it('leaves the renderer as it was', () => {
    const { show, renderer } = setUp();
    expect(show({ ghost, pick, arrow })).toBeGreaterThan(3);
    expect(renderer.autoClear).toBe(true);
  });

  it('hides the ghost once the object has arrived, and shows it again', () => {
    const { show, reads } = setUp();
    expect(show({ ghost })).toBeGreaterThan(0);
    expect(show({ ghost }, [box(1, [2, 1, 1])])).toBe(0);
    expect(show({ ghost }, [box(1, [1.5, 1, 1])])).toBeGreaterThan(0);
    expect(show({ ghost }, [{ ...box(1), visible: false }])).toBe(0);
    expect(show({ ghost }, [])).toBe(0);
    expect(reads).toEqual([101]);
  });

  it('reads buffers again only when the mesh or the face is another one', () => {
    const { show, reads } = setUp();
    show({ ghost, pick });
    show({ ghost: { ...ghost, size: [3, 1, 1] }, pick }, [box(1, [1, 1, 2], [1, 0, 0])]);
    expect(reads).toEqual([101, 101]);
    show({ ghost, pick }, [box(1)], [101]);
    expect(reads).toHaveLength(4);
    show({ ghost, pick: { object: 1, face: 1 } });
    expect(reads).toHaveLength(5);
    expect(show({ pick: { object: 1, face: 9 } })).toBe(0);
  });

  it('frees every geometry and material, once each', () => {
    const geometries = new Map<BufferGeometry, number>();
    const materials = new Map<Material, number>();
    const count = <T>(freed: Map<T, number>) =>
      function (this: T) {
        freed.set(this, (freed.get(this) ?? 0) + 1);
      };
    vi.spyOn(BufferGeometry.prototype, 'dispose').mockImplementation(count(geometries));
    vi.spyOn(Material.prototype, 'dispose').mockImplementation(count(materials));
    const { layer, show } = setUp();
    show({ ghost, pick, arrow });
    show({ ghost, pick, arrow }, [box(1)], [101]);
    // One ghost, the face and its outline were replaced.
    expect(geometries.size).toBe(3);
    show(null);
    // Those three again, and the picture of the outline around the ghost.
    expect(geometries.size).toBe(7);
    layer.dispose();
    // The arrow, its plate and the dot, each with a rim.
    expect(geometries.size).toBe(13);
    // Two of the outline, three of the ghost, three of the face, four of the arrow.
    expect(materials.size).toBe(12);
    expect(new Set([...geometries.values(), ...materials.values()])).toEqual(new Set([1]));
  });

  it('comes back after a lost context', () => {
    const { layer, draw, show, reads } = setUp();
    show({ ghost, pick });
    layer.clear();
    expect(vi.getTimerCount()).toBe(0);
    expect(draw()).toBe(0);
    expect(show({ ghost, pick })).toBeGreaterThan(0);
    expect(reads).toHaveLength(4);
  });

  it('pulses for a few seconds with one timer at a time, then rests', () => {
    const { layer, draw, show, requestDraw } = setUp();
    show({ ghost });
    draw();
    expect(vi.getTimerCount()).toBe(1);
    requestDraw.mockImplementation(draw);
    vi.advanceTimersByTime(60_000);
    expect(requestDraw.mock.calls.length).toBeGreaterThan(50);
    expect(requestDraw.mock.calls.length).toBeLessThan(200);
    expect(vi.getTimerCount()).toBe(0);
    // The same goal seen from another place is no new hint.
    show({ ghost: { ...ghost, position: [1, 0, 0] } });
    expect(vi.getTimerCount()).toBe(0);
    show({ pick });
    expect(vi.getTimerCount()).toBe(1);
    layer.set(null);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('stands still when the system asks for it, and for an arrow alone', () => {
    const calm = setUp({ isCalm: true });
    calm.show({ ghost, pick, arrow });
    setUp().show({ arrow });
    expect(vi.getTimerCount()).toBe(0);
  });

  it('stops its timer when it is disposed', () => {
    const { layer, show } = setUp();
    show({ pick });
    layer.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });
});
