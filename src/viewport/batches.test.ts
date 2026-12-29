import {
  BufferGeometry,
  InstancedMesh,
  Matrix4,
  MeshBasicMaterial,
  PerspectiveCamera,
  Sphere,
  Vector3,
} from 'three';
import { describe, expect, it, vi } from 'vitest';

import type { Transform } from '../session';
import { createBatches, type SameShape } from './batches';
import { EDGE_LAYER, SELECTED_LAYER } from './layers';
import { PLAIN } from './paints';

const at = (x: number, change: Partial<Transform> = {}): Transform => ({
  ...{ position: [x, 0, 0], rotation: [0, 0, 0, 1], scale: [1, 1, 1] },
  ...change,
});

function ball(): BufferGeometry {
  const geometry = new BufferGeometry();
  geometry.boundingSphere = new Sphere(new Vector3(), 0.5);
  return geometry;
}

const set = (transforms: Transform[], change: Partial<SameShape> = {}): SameShape => ({
  ...{ shape: 7, selected: false, isGlass: false, geometry: ball(), edges: null, transforms },
  paints: transforms.map(() => PLAIN),
  ...change,
});

/** Ten metres in front of the origin; it sees about four metres to each side there. */
function eye(x = 0) {
  const camera = new PerspectiveCamera(45, 1, 0.1, 100);
  camera.position.set(x, 0, 10);
  return camera;
}

function setUp() {
  const materials = { surface: new MeshBasicMaterial(), edges: new MeshBasicMaterial() };
  const batches = createBatches(materials);
  const shapes = () => batches.group.children as InstancedMesh[];
  const places = (shape: InstancedMesh | undefined) =>
    Array.from({ length: shape?.count ?? 0 }, (_, number) => {
      const matrix = new Matrix4();
      shape?.getMatrixAt(number, matrix);
      return new Vector3().setFromMatrixPosition(matrix).add(batches.group.position).x;
    });
  return { batches, materials, shapes, places };
}

describe('createBatches', () => {
  it('draws all objects of a set at once, each at its place', () => {
    const { batches, shapes, places } = setUp();
    batches.sync([set([at(-1), at(0), at(2, { scale: [1, 2, 3] })])]);
    batches.follow(eye());
    expect(shapes()).toHaveLength(1);
    expect(places(shapes()[0])).toEqual([-1, 0, 2]);
    const last = new Matrix4();
    shapes()[0]?.getMatrixAt(2, last);
    // Ten metres in front of the eye.
    expect(last).toEqual(new Matrix4().makeTranslation(2, 0, -10).scale(new Vector3(1, 2, 3)));
  });

  it('loses no digits far away from the origin', () => {
    const { batches, shapes, places } = setUp();
    // As numbers of the graphics card these would be 5000 and 5000.0005.
    batches.sync([set([at(5000.0001), at(5000.0003)])]);
    batches.follow(eye(5000));
    expect(places(shapes()[0])).toEqual([
      expect.closeTo(5000.0001, 7),
      expect.closeTo(5000.0003, 7),
    ]);
  });

  it('leaves out what the eye cannot see, and shows it when it turns there', () => {
    const { batches, shapes, places } = setUp();
    // The second one is half outside, the third one just beyond the edge.
    batches.sync([set([at(0), at(4.2), at(4.8), at(50)])]);
    batches.follow(eye());
    expect(places(shapes()[0])).toEqual([0, expect.closeTo(4.2)]);
    batches.follow(eye(50));
    expect(places(shapes()[0])).toEqual([50]);
    batches.follow(eye(-50));
    expect(shapes()[0]?.visible).toBe(false);
    batches.follow(eye());
    expect(shapes()[0]).toMatchObject({ visible: true, count: 2 });
  });

  it('gives each that is seen its own colours', () => {
    const { batches, shapes } = setUp();
    const colors = () => {
      const [shape] = shapes();
      return [...(shape?.instanceColor?.array ?? [])].slice(0, shape?.count);
    };
    const transforms = [at(50), at(0), at(1), at(2)];
    batches.sync([set(transforms, { paints: [4, 5, PLAIN, 6] })]);
    batches.follow(eye());
    expect(colors()).toEqual([5, PLAIN, 6]);
    // Painted again without being moved.
    batches.sync([set(transforms, { paints: [4, 5, 7, 6] })]);
    batches.follow(eye());
    expect(colors()).toEqual([5, 7, 6]);
    batches.follow(eye(50));
    expect(colors()).toEqual([4]);
  });

  it('keeps selected ones apart, where the outline finds them', () => {
    const { batches, shapes } = setUp();
    batches.sync([set([at(0), at(1)]), set([at(2), at(3)], { selected: true })]);
    const selected = shapes().map(({ layers }) => layers.isEnabled(SELECTED_LAYER));
    expect(selected).toEqual([false, true]);
    expect(shapes().every(({ layers }) => layers.isEnabled(0))).toBe(true);
    // Of glass there is nothing to draw here but its outline.
    batches.sync([set([at(0), at(1)], { selected: true, isGlass: true })]);
    const [glass] = shapes();
    expect(shapes()).toHaveLength(1);
    expect([0, SELECTED_LAYER].map((layer) => glass?.layers.isEnabled(layer))).toEqual([
      false,
      true,
    ]);
  });

  it('draws the lines around the faces with the same places, only while they are asked for', () => {
    const { batches, materials, shapes, places } = setUp();
    const edges = ball();
    batches.sync([set([at(0), at(1)], { edges })]);
    batches.follow(eye());
    const [surface, lines] = shapes();
    expect(lines).toMatchObject({ isLineSegments: true, isMesh: false, geometry: edges });
    expect(lines?.material).toBe(materials.edges);
    expect(lines?.layers.isEnabled(EDGE_LAYER)).toBe(true);
    expect(lines?.layers.isEnabled(0)).toBe(false);
    expect(lines?.instanceMatrix).toBe(surface?.instanceMatrix);
    expect(places(lines)).toEqual([0, 1]);
    batches.sync([set([at(0), at(1)])]);
    expect(shapes()).toEqual([surface]);
  });

  it('sends only the places that are new', () => {
    const { batches, shapes } = setUp();
    const geometry = ball();
    batches.sync([set([at(0), at(1), at(2)], { geometry })]);
    batches.follow(eye());
    const matrices = shapes()[0]?.instanceMatrix;
    matrices?.clearUpdateRanges();
    const version = matrices?.version;
    batches.follow(eye());
    expect(matrices?.version).toBe(version);
    batches.sync([set([at(0), at(1.5), at(2)], { geometry })]);
    batches.follow(eye());
    expect(shapes()[0]?.instanceMatrix).toBe(matrices);
    expect(matrices?.version).toBeGreaterThan(version ?? 0);
    expect(matrices?.updateRanges).toEqual([{ start: 16, count: 16 }]);
  });

  it('makes room when there are more, and frees what is not needed any longer', () => {
    const { batches, shapes, places } = setUp();
    const geometry = ball();
    batches.sync([set([at(0), at(1)], { geometry })]);
    const [small] = shapes();
    const freed = vi.fn();
    small?.addEventListener('dispose', freed);
    const many = Array.from({ length: 40 }, (_, number) => at(number / 40));
    batches.sync([set(many, { geometry })]);
    expect(freed).toHaveBeenCalledOnce();
    batches.follow(eye());
    expect(places(shapes()[0])).toHaveLength(40);
    batches.sync([set([at(3), at(2)], { geometry })]);
    batches.follow(eye());
    expect(places(shapes()[0])).toEqual([3, 2]);

    batches.keepOnly(new Set([geometry]));
    expect(shapes()).toHaveLength(1);
    batches.keepOnly(new Set());
    expect(shapes()).toHaveLength(0);
    batches.sync([set([at(0), at(1)])]);
    batches.sync([]);
    expect(shapes()).toHaveLength(0);
  });
});
