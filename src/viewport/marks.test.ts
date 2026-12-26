import {
  Color,
  InstancedBufferGeometry,
  PerspectiveCamera,
  type Mesh,
  type Scene,
  type WebGLRenderer,
} from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { DEFAULT_CAMERA, cameraBasis, viewFrom, type Bounds } from './camera';
import { createMarkLayer, lookAtMarks } from './marks';
import type { ViewportTheme } from './theme';
import type { Marks } from './types';
import { dot, type Vec3 } from './vectors';

const size = { width: 800, height: 600 };
const none = new Float32Array();
/** Two triangles next to each other that look down, `side` metres long, at a height. */
function floor(side: number, height: number, at: Vec3 = [0, 0, 0]): Float32Array {
  const [x, y] = at;
  const [a, b, c, d] = [
    [x, y, height],
    [x + side, y, height],
    [x + side, y + side, height],
    [x, y + side, height],
  ] as [Vec3, Vec3, Vec3, Vec3];
  return new Float32Array([a, c, b, a, d, c].flat());
}

function setUp({ isCalm = false } = {}) {
  const drawn: { faces: number; lines: number; origin: number[]; first: number[] }[] = [];
  const render = vi.fn((scene: Scene) => {
    const [group] = scene.children;
    const meshes = (group?.children ?? []) as Mesh[];
    const isLine = ({ geometry }: Mesh) => geometry instanceof InstancedBufferGeometry;
    const [faces] = meshes.filter((mesh) => !isLine(mesh));
    drawn.push({
      ...{ faces: meshes.filter((mesh) => !isLine(mesh)).length },
      ...{ lines: meshes.filter(isLine).length, origin: group?.position.toArray() ?? [] },
      first: [...(faces?.geometry.getAttribute('position').array ?? [])].slice(0, 3),
    });
  });
  const renderer = { autoClear: true, render } as unknown as WebGLRenderer;
  const theme = { mark: new Color('red'), background: new Color('black') };
  const requestDraw = vi.fn();
  const layer = createMarkLayer(theme as unknown as ViewportTheme, requestDraw, () => isCalm);
  const draw = () => {
    drawn.length = 0;
    layer.draw(renderer, new PerspectiveCamera(), size);
    expect(renderer.autoClear).toBe(true);
    return drawn[0] ?? null;
  };
  return { layer, draw, requestDraw };
}

describe('createMarkLayer', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('draws nothing without marks, and nothing for empty ones', () => {
    const { layer, draw } = setUp();
    expect(draw()).toBeNull();
    layer.set({ lines: none, triangles: none });
    expect(draw()).toBeNull();
  });

  it('draws what is seen and what is hidden, and only what there is', () => {
    const { layer, draw } = setUp();
    layer.set({ lines: new Float32Array(6), triangles: none });
    expect(draw()).toMatchObject({ faces: 0, lines: 3 });
    layer.set({ lines: new Float32Array(12), triangles: floor(1, 0) });
    expect(draw()).toMatchObject({ faces: 2, lines: 3 });
    layer.set(null);
    expect(draw()).toBeNull();
  });

  it('keeps its digits far away from the middle of the world', () => {
    const { layer, draw } = setUp();
    const far = floor(0.5, 2, [4096, -4096, 0]);
    layer.set({ lines: none, triangles: far });
    expect(draw()).toMatchObject({ origin: [4096, -4096, 2], first: [0, 0, 0] });
    // What was given stays as it was: the panel cuts further places out of it.
    expect(far[0]).toBe(4096);
  });

  it('comes back after the graphics card has forgotten everything', () => {
    const { layer, draw } = setUp();
    layer.set({ lines: none, triangles: floor(1, 0) });
    draw();
    layer.clear();
    expect(draw()).toMatchObject({ faces: 2 });
  });

  it('beats for a while and then rests; for those who want it calm not at all', () => {
    const { layer, draw, requestDraw } = setUp();
    layer.set({ lines: none, triangles: floor(1, 0) });
    draw();
    vi.advanceTimersByTime(1000);
    expect(requestDraw).toHaveBeenCalled();
    vi.advanceTimersByTime(20_000);
    draw();
    expect(vi.getTimerCount()).toBe(0);

    const calm = setUp({ isCalm: true });
    calm.layer.set({ lines: none, triangles: floor(1, 0) });
    calm.draw();
    expect(vi.getTimerCount()).toBe(0);
    layer.dispose();
    calm.layer.dispose();
  });
});

describe('lookAtMarks', () => {
  const table: Bounds = { min: [-1, -1, 0], max: [1, 1, 1] };
  const seen = (marks: Marks, from = DEFAULT_CAMERA) => {
    const { camera, bounds } = lookAtMarks(from, marks, table);
    return { camera, bounds, back: cameraBasis(camera).back };
  };

  it('goes below what hangs in the air', () => {
    const { back, bounds } = seen({ lines: none, triangles: floor(1, 0.8) });
    expect(back[2]).toBeLessThan(-0.5);
    expect([bounds.min[0], bounds.max[0]]).toEqual([0, 1]);
    // Something flat is not put at the edge of the picture.
    expect((bounds.min[2] + bounds.max[2]) / 2).toBeCloseTo(0.8, 6);
  });

  it('shows what is around a small place', () => {
    const { bounds } = seen({ lines: none, triangles: floor(0.01, 0.8) });
    expect(bounds.max[0] - bounds.min[0]).toBeCloseTo(0.6, 6);
  });

  it('goes to the side of the model on which a hole is', () => {
    const rim = new Float32Array([...[1, 0, 0.4, 1, 0.1, 0.4], ...[1, 0.1, 0.4, 1, 0, 0.5]]);
    const { back } = seen({ lines: rim, triangles: none }, viewFrom(DEFAULT_CAMERA, 'left'));
    expect(dot(back, [1, 0, 0])).toBeGreaterThan(0.3);
  });

  it('stays where it is when no side is better than another', () => {
    const middle = new Float32Array([-0.1, 0, 0.5, 0.1, 0, 0.5]);
    expect(seen({ lines: middle, triangles: none }).camera).toBe(DEFAULT_CAMERA);
    // Both sides of a wall.
    const wall = floor(1, 0.5);
    const other = new Float32Array(wall.length);
    for (let at = 0; at < wall.length; at += 9) {
      other.set(wall.subarray(at, at + 3), at);
      other.set(wall.subarray(at + 3, at + 6), at + 6);
      other.set(wall.subarray(at + 6, at + 9), at + 3);
    }
    const both = new Float32Array(
      [...wall, ...other].map((value, index) => (index % 3 < 2 ? value - 0.5 : value)),
    );
    expect(seen({ lines: none, triangles: both }).camera).toBe(DEFAULT_CAMERA);
  });
});
