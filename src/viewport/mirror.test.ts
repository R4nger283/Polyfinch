import {
  InstancedMesh,
  Mesh,
  MeshBasicMaterial,
  PerspectiveCamera,
  type BufferAttribute,
} from 'three';
import { describe, expect, it, vi } from 'vitest';

import type { CoreSession, ObjectInfo } from '../session';
import { asEdited, boundsOf, createSceneMirror } from './mirror';
import {
  CAGE_LAYER,
  EDGE_LAYER,
  RESHAPED_LAYER,
  RESULT_LAYER,
  SELECTED_LAYER,
  SURFACE_LAYER,
} from './layers';
import { objectInfo as object } from './testing';

/**
 * One triangle per mesh; the views are wiped after reading, like detached WASM memory. For the
 * meshes in `parts` only the second corner is new, if the view knows the rest.
 */
function fakeSession(objects: ObjectInfo[]) {
  const reads: number[] = [];
  const parts = new Set<number>();
  const wipe = (buffers: object) => {
    Object.values(buffers).forEach((view: Float32Array | Uint32Array) => view.fill(9));
  };
  const whole = () => ({
    positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]),
    normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
    indices: new Uint32Array([0, 1, 2]),
    triangleFaces: new Uint32Array([0]),
  });
  const session: Pick<CoreSession, 'objects' | 'withRenderBuffers' | 'withMeshDrawing'> = {
    objects: () => objects,
    withRenderBuffers(_, read) {
      const buffers = whole();
      const result = read(buffers);
      wipe(buffers);
      return result;
    },
    withMeshDrawing(meshId, isKnown, read) {
      reads.push(meshId);
      if (!isKnown || !parts.has(meshId)) {
        const buffers = whole();
        read.whole(buffers);
        wipe(buffers);
        return;
      }
      const part = {
        runs: new Uint32Array([1, 1, 0, 3]),
        positions: new Float32Array([5, 6, 7]),
        normals: new Float32Array([1, 0, 0]),
        indices: new Uint32Array([1, 2, 0]),
      };
      read.part(part);
      wipe(part);
    },
  };
  return { session: session as CoreSession, reads, parts };
}

function setUp(objects: ObjectInfo[]) {
  const { session, reads, parts } = fakeSession(objects);
  const material = () => new MeshBasicMaterial();
  const tool = material();
  const mirror = createSceneMirror({
    ...{ surface: material(), edges: material() },
    ...{ batchSurface: material(), batchEdges: material() },
    ...{ result: material(), resultEdges: material(), cage: material(), tool },
  });
  mirror.sync(session, new Set());
  const meshes = () => mirror.group.children.filter((it): it is Mesh => it instanceof Mesh);
  return { objects, session, reads, parts, mirror, meshes, tool };
}

/** Its source, 50, reaches farther than what is left of it. */
const withEffect = object(1, {
  sourceId: 50,
  ...{ sourceMin: [-2, 0, 0], sourceMax: [1, 1, 0] },
  modifiers: [
    {
      ...{ modifier: { kind: 'mirror' }, enabled: true, problem: null },
      ...{ inputMin: [-2, 0, 0], inputMax: [1, 1, 0] },
    },
  ],
});

describe('createSceneMirror', () => {
  it('copies the buffers, because the originals do not survive the read', () => {
    const [mesh] = setUp([object(1)]).meshes();
    expect([...(mesh?.geometry.getAttribute('position').array ?? [])]).toEqual([
      0, 0, 0, 1, 0, 0, 0, 1, 0,
    ]);
    expect([...(mesh?.geometry.getIndex()?.array ?? [])]).toEqual([0, 1, 2]);
  });

  it('drops the copy once it is on the graphics card but keeps the count', () => {
    const [mesh] = setUp([object(1)]).meshes();
    const position = mesh?.geometry.getAttribute('position') as BufferAttribute;
    position.onUploadCallback();
    expect(position.array).toHaveLength(0);
    expect(position.count).toBe(3);
  });

  it('reads only changed meshes again and disposes what they replace', () => {
    const { session, reads, mirror, meshes } = setUp([object(1), object(2)]);
    const [first, second] = meshes();
    const disposed = vi.fn();
    second?.geometry.addEventListener('dispose', disposed);
    reads.length = 0;

    mirror.sync(session, new Set([102]));
    expect(reads).toEqual([102]);
    expect(disposed).toHaveBeenCalledOnce();
    expect(meshes()).toHaveLength(2);
    expect(meshes()).toContain(first);
  });

  it('overwrites only what is new when points have moved', () => {
    const { session, parts, mirror, meshes } = setUp([object(1)]);
    const [mesh] = meshes();
    const geometry = mesh?.geometry;
    const position = geometry?.getAttribute('position') as BufferAttribute;
    const index = geometry?.getIndex() as BufferAttribute;
    // The graphics card has it all.
    for (const attribute of [position, index]) attribute.onUploadCallback();
    const { version } = position;

    parts.add(101);
    mirror.sync(session, new Set([101]), { edited: 1 });
    expect(meshes()[0]?.geometry).toBe(geometry);
    expect(position.updateRanges).toEqual([{ start: 3, count: 3 }]);
    expect([...position.array.slice(3, 6)]).toEqual([5, 6, 7]);
    expect(position.array).toHaveLength(9);
    expect(position.version).toBeGreaterThan(version);
    expect([...index.array]).toEqual([1, 2, 0]);

    // Once it is sent and nothing is moving any more, nothing of it stays in memory.
    for (const attribute of [position, index]) attribute.clearUpdateRanges();
    (geometry?.getAttribute('normal') as BufferAttribute).clearUpdateRanges();
    mirror.sync(session, new Set());
    expect(position.array).toHaveLength(0);
    expect(position.count).toBe(3);
  });

  it('draws nothing half-made when reading fails, and then reads everything', () => {
    const { session, parts, mirror, meshes } = setUp([object(1), object(2)]);
    const working = session.withMeshDrawing.bind(session);
    const known: boolean[] = [];
    parts.add(102);
    session.withMeshDrawing = () => {
      throw new Error('out of memory');
    };
    expect(() => {
      mirror.sync(session, new Set([102]));
    }).toThrow('out of memory');
    expect(meshes()).toHaveLength(1);

    session.withMeshDrawing = (meshId, isKnown, read) => {
      known.push(isKnown);
      working(meshId, isKnown, read);
    };
    mirror.sync(session, new Set());
    expect(known).toEqual([false]);
    expect(meshes()).toHaveLength(2);
  });

  it('removes and disposes objects the session no longer has', () => {
    const { objects, session, reads, mirror, meshes } = setUp([object(1), object(2)]);
    const disposed = vi.fn();
    meshes()[0]?.geometry.addEventListener('dispose', disposed);
    objects.shift();
    reads.length = 0;

    mirror.sync(session, new Set([101]));
    expect(meshes()).toHaveLength(1);
    expect(disposed).toHaveBeenCalledOnce();
    expect(reads).toEqual([]);
  });

  it('moves, stretches and hides without reading buffers again', () => {
    const { objects, session, reads, mirror, meshes } = setUp([object(1)]);
    const [mesh] = meshes();
    reads.length = 0;
    const transform = {
      position: [1, 2, 3],
      rotation: [0, 0, 1, 0],
      scale: [2, 1, 0.5],
    } satisfies ObjectInfo['transform'];
    objects[0] = object(1, { transform, visible: false });

    mirror.sync(session, new Set());
    expect(reads).toEqual([]);
    expect(meshes()).toEqual([mesh]);
    expect(mesh?.position.toArray()).toEqual(transform.position);
    expect(mesh?.quaternion.toArray()).toEqual(transform.rotation);
    expect(mesh?.scale.toArray()).toEqual(transform.scale);
    expect(mesh?.visible).toBe(false);
  });

  it('marks what is selected, and knows whether any of it can be seen', () => {
    const { objects, session, mirror, meshes } = setUp([object(1), object(2)]);
    const marked = () => meshes().map((mesh) => mesh.layers.isEnabled(SELECTED_LAYER));
    expect([marked(), mirror.showsSelection()]).toEqual([[false, false], false]);
    objects[1] = object(2, { selected: true });
    mirror.sync(session, new Set());
    expect([marked(), mirror.showsSelection()]).toEqual([[false, true], true]);
    objects[1] = object(2, { selected: true, visible: false });
    mirror.sync(session, new Set());
    expect(mirror.showsSelection()).toBe(false);
    objects[1] = object(2);
    mirror.sync(session, new Set());
    expect(marked()).toEqual([false, false]);
  });

  it('shares the geometry of linked copies until the last one is gone', () => {
    const linked = [object(1, { meshId: 50 }), object(2, { meshId: 50 })];
    const { objects, session, reads, mirror, meshes } = setUp(linked);
    expect(reads).toEqual([50]);
    expect(meshes()[0]?.geometry).toBe(meshes()[1]?.geometry);
    const disposed = vi.fn();
    meshes()[0]?.geometry.addEventListener('dispose', disposed);

    objects.shift();
    mirror.sync(session, new Set());
    expect(disposed).not.toHaveBeenCalled();
    objects.shift();
    mirror.sync(session, new Set([50]));
    expect(disposed).toHaveBeenCalledOnce();
  });

  it('draws objects of the same shape in one go, unless something is different about them', () => {
    const shape = { shapeId: 101 };
    const others = [2, 3, 4, 5].map((id) => object(id, shape));
    const { objects, session, reads, mirror, meshes } = setUp([object(1), ...others, object(6)]);
    // The order can matter.
    expect(meshes()).toHaveLength(6);
    expect(reads).toEqual([101, 106]);
    const batches = () => {
      const all: [marked: boolean, count: number][] = [];
      mirror.follow(eye);
      mirror.group.traverse((it) => {
        if (it instanceof InstancedMesh && it.isMesh)
          all.push([it.layers.isEnabled(SELECTED_LAYER), it.count]);
      });
      return all;
    };
    const eye = new PerspectiveCamera();
    eye.position.set(0, 0, 10);
    const sync = (how: Parameters<typeof mirror.sync>[2] = {}) => {
      mirror.sync(session, new Set(), { inBatches: true, ...how });
    };
    const counts = () => [meshes().length, batches()];

    sync();
    expect(counts()).toEqual([1, [[false, 5]]]);
    expect(reads).toEqual([101, 106]);
    sync({ edited: 3 });
    expect(counts()).toEqual([2, [[false, 4]]]);
    objects[1] = object(2, { ...shape, selected: true });
    sync();
    expect(counts()).toEqual([2, [[false, 4]]]);
    objects[2] = object(3, { ...shape, selected: true });
    sync();
    expect(counts()).toEqual([
      1,
      [
        [false, 3],
        [true, 2],
      ],
    ]);
    objects[2] = object(3, { ...shape, selected: true, seen: false });
    objects[3] = object(4, { ...shape, hole: true, role: 'hole' });
    sync();
    expect(counts()).toEqual([4, [[false, 2]]]);
    expect(meshes().filter(({ visible }) => !visible)).toHaveLength(1);

    mirror.sync(session, new Set());
    expect(counts()).toEqual([6, []]);
    sync();
    mirror.clear();
    expect(counts()).toEqual([0, []]);
  });

  it('draws a batch again whose shape has changed', () => {
    const { session, reads, mirror } = setUp([object(1), object(2, { shapeId: 101 })]);
    const batch = () => mirror.group.getObjectsByProperty('isInstancedMesh', true)[0] as Mesh;
    mirror.sync(session, new Set(), { inBatches: true });
    const before = batch().geometry;
    reads.length = 0;
    mirror.sync(session, new Set([101]), { inBatches: true });
    expect(reads).toEqual([101]);
    expect(batch().geometry).not.toBe(before);
  });

  it('draws the object that is edited without its effects, and their result around it', () => {
    const { session, reads, mirror, meshes } = setUp([withEffect, object(2, { meshId: 50 })]);
    expect(reads).toEqual([101, 50]);
    const [mesh] = meshes();
    reads.length = 0;
    const layers = () => mesh?.children.map((part) => [part.name, part.layers.mask]);

    mirror.sync(session, new Set(), { edited: 1 });
    // The linked copy without effects has shown the source already.
    expect(reads).toEqual([]);
    expect(mesh?.geometry).toBe(meshes()[1]?.geometry);
    expect(layers()).toEqual([['result', 1 << RESULT_LAYER]]);
    expect(mirror.bounds()).toEqual({ min: [-2, 0, 0], max: [1, 1, 0] });

    mirror.sync(session, new Set(), { edited: 1, withEdges: true });
    expect(layers()).toEqual([
      ['result', 1 << RESULT_LAYER],
      ['edges', 1 << EDGE_LAYER],
      ['resultEdges', 1 << EDGE_LAYER],
    ]);

    mirror.sync(session, new Set());
    expect(layers()).toEqual([]);
    expect(mesh?.geometry).not.toBe(meshes()[1]?.geometry);
    expect(mirror.bounds()).toEqual({ min: [0, 0, 0], max: [1, 1, 0] });
  });

  it('draws the new shape if an effect gives it one, and what is edited as a cage', () => {
    const [info] = withEffect.modifiers;
    if (!info) throw new Error('no effect');
    const smooth = (enabled: boolean) => ({
      ...withEffect,
      modifiers: [info, { ...info, modifier: { kind: 'smoothSurface' } as const, enabled }],
    });
    for (const isOn of [true, false]) {
      const { session, mirror, meshes } = setUp([smooth(isOn), object(2, { meshId: 50 })]);
      const [mesh, source] = meshes();
      const result = mesh?.geometry;
      const isOnLayer = (layer: number) => ((mesh?.layers.mask ?? 0) & (1 << layer)) !== 0;
      mirror.sync(session, new Set(), { edited: 1 });
      expect(mirror.showsCage()).toBe(isOn);
      expect(mesh?.geometry).toBe(isOn ? result : source?.geometry);
      expect([isOnLayer(RESHAPED_LAYER), isOnLayer(SURFACE_LAYER)]).toEqual([isOn, !isOn]);
      const [part] = mesh?.children ?? [];
      expect(part?.layers.mask).toBe(1 << (isOn ? CAGE_LAYER : RESULT_LAYER));

      mirror.sync(session, new Set());
      expect(mirror.showsCage()).toBe(false);
      expect([mesh?.children, isOnLayer(SURFACE_LAYER)]).toEqual([[], true]);
    }
  });

  it('draws what a hole leaves of the edited object, and the object itself as a cage', () => {
    const cut = object(1, { sourceId: 50, group: 9 });
    const hole = object(2, { hole: true, role: 'tool', group: 9 });
    const { session, mirror, meshes } = setUp([cut, hole]);
    mirror.sync(session, new Set(), { edited: 1 });
    expect(mirror.showsCage()).toBe(true);
    expect(meshes()[0]?.layers.isEnabled(RESHAPED_LAYER)).toBe(true);
  });

  it('stripes holes, and draws only what is meant to be seen', () => {
    const hole = (change: Partial<ObjectInfo>) => object(2, { hole: true, ...change });
    const { objects, session, mirror, meshes, tool } = setUp([object(1), hole({ role: 'hole' })]);
    const isStriped = () => meshes().map(({ material }) => material === tool);
    const isVisible = () => meshes().map(({ visible }) => visible);
    expect([isStriped(), isVisible()]).toEqual([
      [false, true],
      [true, true],
    ]);
    objects[1] = hole({ role: 'tool', seen: false });
    mirror.sync(session, new Set());
    expect(isVisible()).toEqual([true, false]);
    objects[1] = hole({ role: 'tool' });
    mirror.sync(session, new Set());
    expect([isStriped(), isVisible()]).toEqual([
      [false, true],
      [true, true],
    ]);
    // The lines of what is being edited need something solid behind them.
    mirror.sync(session, new Set(), { edited: 2 });
    expect(isStriped()).toEqual([false, false]);
  });

  it('draws a few objects alone, and afterwards all without reading them again', () => {
    const { mirror, session, reads, meshes } = setUp([
      object(1),
      object(2, { shapeId: 20, meshId: 20 }),
      object(3, { shapeId: 20, meshId: 20 }),
    ]);
    const before = reads.length;
    mirror.sync(session, new Set(), { only: new Set([2]) });
    expect(meshes()).toHaveLength(1);
    mirror.sync(session, new Set(), { inBatches: true });
    expect(meshes()).toHaveLength(1);
    mirror.sync(session, new Set());
    expect(meshes()).toHaveLength(3);
    expect(reads).toHaveLength(before);
  });

  it('rebuilds everything after `clear`', () => {
    const { session, mirror, meshes } = setUp([object(1), object(2)]);
    mirror.clear();
    expect(meshes()).toHaveLength(0);
    mirror.sync(session, new Set());
    expect(meshes()).toHaveLength(2);
  });
});

describe('asEdited', () => {
  it('leaves an object without effects as it is', () => {
    const plain = object(1);
    expect(asEdited(plain)).toBe(plain);
  });

  it('puts the box of the source into the world', () => {
    const half = Math.SQRT1_2;
    // A quarter turn around Z: what was to the right is behind now.
    const transform = {
      position: [10, 0, 0],
      rotation: [0, 0, half, half],
      scale: [3, 1, 1],
    } satisfies ObjectInfo['transform'];
    const source = asEdited({ ...withEffect, transform, pointCount: 0 });
    expect(source).toMatchObject({ meshId: 50, localMin: [-2, 0, 0], localMax: [1, 1, 0] });
    source.boundsMin.forEach((value, axis) => {
      expect(value).toBeCloseTo([9, -6, 0][axis] ?? NaN);
    });
    source.boundsMax.forEach((value, axis) => {
      expect(value).toBeCloseTo([10, 3, 0][axis] ?? NaN);
    });
    // Nothing is left of it, but it can still be edited.
    expect(boundsOf([source])).not.toBeNull();
  });
});

describe('boundsOf', () => {
  it('joins all objects and skips empty and hidden ones', () => {
    const empty = object(3, { pointCount: 0, boundsMin: [-99, 0, 0] });
    const far = object(2, { boundsMin: [4, -2, 0], boundsMax: [5, 0, 7] });
    const hidden = object(4, { visible: false, boundsMax: [99, 0, 0] });
    const tool = object(5, { seen: false, boundsMax: [99, 0, 0] });
    const all = [empty, object(1), hidden, far, tool];
    expect(boundsOf(all)).toEqual({ min: [0, -2, 0], max: [5, 1, 7] });
    expect(boundsOf([{ ...tool, seen: true }])?.max[0]).toBe(99);
    expect(boundsOf([empty])).toBeNull();
  });
});
