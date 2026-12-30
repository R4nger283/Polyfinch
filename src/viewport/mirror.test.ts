import { InstancedMesh, Mesh, MeshBasicMaterial, PerspectiveCamera } from 'three';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type {
  CoreSession,
  MaterialInfo,
  MeshReader,
  ObjectInfo,
  RenderPart,
  RenderRoom,
} from '../session';
import { asEdited, boundsOf, createSceneMirror } from './mirror';
import {
  CAGE_LAYER,
  EDGE_LAYER,
  GLASS_LAYER,
  RESHAPED_LAYER,
  RESULT_LAYER,
  SELECTED_LAYER,
  SURFACE_LAYER,
} from './layers';
import { createPaints } from './paints';
import { graphicsMemory, objectInfo as object } from './testing';

/**
 * One triangle per mesh, or several that come one by one. How high they are says how often the
 * mesh has changed. The views are wiped after reading, like detached WASM memory. For the meshes
 * in `parts` only the second corner is new, if the view knows the rest.
 */
function fakeSession(objects: ObjectInfo[]) {
  const reads: number[] = [];
  const parts = new Set<number>();
  const heights = new Map<number, number>();
  const counts = new Map<number, number>();
  let room: RenderRoom | null = null;
  let rest: RenderPart[] = [];
  const show = (part: RenderPart, read: (part: RenderPart) => void) => {
    read(part);
    Object.values(part).forEach((view: Float32Array | Uint32Array) => view.fill(9));
  };
  const triangle = (
    number: number,
    height: number,
    { withLines, withUvs }: { withLines: boolean; withUvs: boolean },
  ): RenderPart => {
    const [a, b, c] = [3 * number, 3 * number + 1, 3 * number + 2];
    return {
      runs: new Uint32Array([a, 3, a, 3, ...(withLines ? [2 * a, 6] : [0, 0])]),
      positions: new Float32Array([0, 0, height, 1, 0, height, 0, 1, height]),
      normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
      indices: new Uint32Array([a, b, c]),
      lines: new Uint32Array(withLines ? [a, b, b, c, c, a] : []),
      slots: new Float32Array(),
      uvs: new Float32Array(withUvs ? [0, 0, 1, 0, 0, 1] : []),
      coats: new Uint8Array(),
    };
  };
  let materials: readonly MaterialInfo[] = [];
  /** The same list until something changes, and never written into. */
  let listed: ObjectInfo[] = [];
  const list = () => {
    const isSame = listed.length === objects.length && listed.every((it, at) => it === objects[at]);
    if (!isSame) listed = [...objects];
    return listed;
  };
  const session = {
    objects: list,
    materials: () => materials,
    withMeshDrawing(meshId, { isKnown, ...wanted }, read) {
      reads.push(meshId);
      if (isKnown && parts.has(meshId)) {
        const part = {
          runs: new Uint32Array([1, 1, 0, 3, 0, 0]),
          positions: new Float32Array([5, 6, 7]),
          normals: new Float32Array([1, 0, 0]),
          indices: new Uint32Array([1, 2, 0]),
          lines: new Uint32Array(),
          slots: new Float32Array(),
          uvs: new Float32Array(),
          coats: new Uint8Array(),
        };
        show(part, read);
        return true;
      }
      const count = counts.get(meshId) ?? 1;
      const lineEnds = wanted.withLines ? 6 * count : 0;
      const uvs = wanted.withUvs ? 6 * count : 0;
      room = { vertices: 3 * count, indices: 3 * count, lineEnds, slots: 0, uvs, coats: 0 };
      const height = heights.get(meshId) ?? 0;
      rest = Array.from({ length: count }, (_, number) => triangle(number, height, wanted));
      return false;
    },
    withMoreOfMesh(read: MeshReader) {
      if (room) {
        read.room(room);
        room = null;
        return true;
      }
      const part = rest.shift();
      if (part) {
        show(part, (it) => {
          read.part(it);
        });
      }
      return part !== undefined;
    },
    leaveMesh() {
      [room, rest] = [null, []];
    },
  } satisfies Partial<CoreSession>;
  const mix = (next: readonly MaterialInfo[]) => {
    materials = next;
  };
  return { session: session as unknown as CoreSession, reads, parts, heights, counts, mix };
}

function setUp(objects: ObjectInfo[]) {
  const fake = fakeSession(objects);
  const material = () => new MeshBasicMaterial();
  const tool = material();
  const card = graphicsMemory();
  const materials = {
    ...{ surface: material(), edges: material() },
    ...{ batchSurface: material(), batchEdges: material(), clear: material() },
    ...{ result: material(), resultEdges: material(), cage: material(), tool },
  };
  const mirror = createSceneMirror(materials, createPaints(), card.gl);
  mirror.sync(fake.session, new Set());
  const meshes = () => mirror.group.children.filter((it): it is Mesh => it instanceof Mesh);
  return { ...fake, objects, card, mirror, meshes, tool };
}

/** Its source, 50, reaches farther than what is left of it. */
const withEffect = object(1, {
  sourceId: 50,
  ...{ sourceMin: [-2, 0, 0], sourceMax: [1, 1, 0] },
  modifiers: [
    {
      ...{ modifier: { kind: 'mirror' }, enabled: true, problem: null },
      ...{ inputMin: [-2, 0, 0], inputMax: [1, 1, 0], inputTriangles: 12 },
    },
  ],
});

describe('createSceneMirror', () => {
  it('sends the buffers at once, because the originals do not survive the read', () => {
    const { meshes, card } = setUp([object(1)]);
    expect(card.readAll(meshes()[0]!.geometry)).toEqual({
      position: [0, 0, 0, 1, 0, 0, 0, 1, 0],
      normal: [0, 0, 1, 0, 0, 1, 0, 0, 1],
      index: [0, 1, 2],
    });
  });

  it('draws the lines around the faces between the same points', () => {
    const { session, mirror, meshes, reads, card } = setUp([object(1)]);
    mirror.sync(session, new Set(), { withEdges: true });
    const [mesh] = meshes();
    const lines = mesh?.children[0] as Mesh;
    expect(lines.geometry.getAttribute('position')).toBe(mesh?.geometry.getAttribute('position'));
    expect(card.read(lines.geometry.getIndex())).toEqual([0, 1, 1, 2, 2, 0]);
    // What has once been there stays, also while nobody looks at it.
    mirror.sync(session, new Set());
    mirror.sync(session, new Set(), { withEdges: true });
    expect(reads).toEqual([101, 101]);
    expect(card.buffers.size).toBe(4);
  });

  it('reads only changed meshes again and disposes what they replace', () => {
    const { session, reads, mirror, meshes, card } = setUp([object(1), object(2)]);
    const [first, second] = meshes();
    const [kept, replaced] = [first?.geometry, second?.geometry];
    const disposed = vi.fn();
    replaced?.addEventListener('dispose', disposed);
    reads.length = 0;

    mirror.sync(session, new Set([102]));
    expect(reads).toEqual([102]);
    expect(disposed).toHaveBeenCalledOnce();
    expect(meshes()).toEqual([first, second]);
    expect(first?.geometry).toBe(kept);
    expect(second?.geometry).not.toBe(replaced);
    // Also those with which Three.js has never drawn.
    expect(card.buffers.size).toBe(6);
  });

  it('draws glass after everything else in the light, and like all others elsewhere', () => {
    const same = { shapeId: 7, meshId: 7 };
    const objects = [
      ...[object(1, same), object(2, same)],
      ...[object(3, { ...same, materials: [1] }), object(4, { ...same, materials: [null, 1] })],
      ...[object(5, { materials: [1], selected: true }), object(6, { materials: [1], hole: true })],
    ];
    Object.assign(objects[5]!, { role: 'hole' });
    const { session, mirror, meshes, mix } = setUp(objects);
    const material = (transparency: number): MaterialInfo => ({
      ...{ id: 1, name: { key: 'material.color', custom: null, number: 1 }, objects: 2 },
      pattern: null,
      look: { color: '#ffffff', metallic: 0, roughness: 0, glow: 0, transparency },
    });
    const layersOf = ({ layers }: Mesh) =>
      [SURFACE_LAYER, SELECTED_LAYER].filter((layer) => layers.isEnabled(layer));
    /** How many objects are drawn together on this layer. */
    const together = (layer: number) => {
      const counts: number[] = [];
      mirror.group.traverse((it) => {
        if (it instanceof InstancedMesh && it.visible && it.layers.isEnabled(layer))
          counts.push(it.count);
      });
      return counts;
    };
    const eye = new PerspectiveCamera();
    eye.position.z = 10;
    const show = (withGlass: boolean) => {
      mirror.sync(session, new Set(), { inBatches: true, withGlass });
      mirror.follow(eye);
    };
    mix([material(0.9)]);
    show(true);
    // One is glass only in part. Nothing is left of the others, but one of them has an outline.
    expect([together(SURFACE_LAYER), meshes().map(layersOf)]).toEqual([
      [3],
      [[], [SELECTED_LAYER], [SURFACE_LAYER]],
    ]);
    // A hole is no glass. All lie at the same place, so one is drawn after the other.
    expect(together(GLASS_LAYER)).toEqual([1, 1, 1]);
    expect(mirror.showsGlass()).toBe(true);
    show(false);
    expect([together(SURFACE_LAYER), meshes().map(layersOf)]).toEqual([
      [4],
      [[SURFACE_LAYER, SELECTED_LAYER], [SURFACE_LAYER]],
    ]);
    expect([together(GLASS_LAYER), mirror.showsGlass()]).toEqual([[], false]);
    mix([material(0)]);
    show(true);
    expect([together(SURFACE_LAYER), together(GLASS_LAYER)]).toEqual([[4], []]);
  });

  it('reads where the corners are in a picture only for what shows one', () => {
    const objects = [object(1, { materials: [7] }), object(2, { materials: [8] })];
    const { session, reads, card, mirror, meshes, mix } = setUp(objects);
    const look = { color: '#ffffff', metallic: 0, roughness: 0.5, glow: 0, transparency: 0 };
    const texture = { image: 1, size: [1, 1], turn: 0, shift: [0, 0] };
    const all = [
      { id: 7, look: { ...look, texture } },
      { id: 8, look },
    ];
    reads.length = 0;
    mix(all as unknown as MaterialInfo[]);
    mirror.sync(session, new Set());
    expect(reads).toEqual([101]);
    const uvs = meshes().map(({ geometry }) => card.readAll(geometry).uv);
    expect(uvs).toEqual([[0, 0, 1, 0, 0, 1], undefined]);
    mirror.sync(session, new Set());
    expect(reads).toEqual([101]);
  });

  it('overwrites only what is new when points have moved', () => {
    const { session, parts, mirror, meshes, card } = setUp([object(1)]);
    const geometry = meshes()[0]!.geometry;
    card.sent = 0;
    parts.add(101);
    mirror.sync(session, new Set([101]), { edited: 1 });
    expect(meshes()[0]?.geometry).toBe(geometry);
    expect(card.readAll(geometry)).toEqual({
      position: [0, 0, 0, 5, 6, 7, 0, 1, 0],
      normal: [0, 0, 1, 1, 0, 0, 0, 0, 1],
      index: [1, 2, 0],
    });
    expect(card.sent).toBe(9);
  });

  it('draws nothing half-made when reading fails, and then reads everything', () => {
    const { session, parts, mirror, meshes, card } = setUp([object(1), object(2)]);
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

    session.withMeshDrawing = (meshId, view, read) => {
      known.push(view.isKnown);
      return working(meshId, view, read);
    };
    mirror.sync(session, new Set());
    expect(known).toEqual([false]);
    expect(meshes()).toHaveLength(2);

    // The same in the middle of it.
    const more = session.withMoreOfMesh.bind(session);
    parts.clear();
    session.withMoreOfMesh = () => {
      throw new Error('out of memory');
    };
    expect(() => {
      mirror.sync(session, new Set([102]));
    }).toThrow('out of memory');
    expect([meshes().length, card.buffers.size]).toEqual([1, 3]);
    session.withMoreOfMesh = more;
    mirror.sync(session, new Set());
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

describe('a shape that is too large for one turn', () => {
  let now = 0;
  afterEach(() => {
    vi.restoreAllMocks();
  });

  /** Object 1 is large, and only half of its parts can be brought at a time. */
  function setUpLarge(objects: ObjectInfo[]) {
    // Every look at the clock takes a millisecond.
    vi.spyOn(performance, 'now').mockImplementation(() => (now += 1));
    const all = setUp(objects);
    const { session, mirror, meshes, card, counts, heights, reads } = all;
    counts.set(101, 6);
    reads.length = 0;
    const height = (number: number) => {
      const geometry = meshes()[number]?.geometry;
      return geometry && card.readAll(geometry).position?.[2];
    };
    const change = (id: number) => {
      heights.set(id, (heights.get(id) ?? 0) + 1);
      return new Set([id]);
    };
    const sync = (changed: ReadonlySet<number> = new Set(), how = {}) =>
      mirror.sync(session, changed, { mayTake: 3, ...how });
    return { ...all, height, change, sync };
  }

  it('is drawn when it is complete, and until then everything stays as it is', () => {
    const { objects, sync, change, height, meshes, card, reads } = setUpLarge([object(1)]);
    const old = meshes()[0]?.geometry;
    const transform = { ...object(1).transform, position: [1, 2, 3] as [number, number, number] };
    objects[0] = object(1, { transform });
    const said = [sync(change(101))];
    while (said.at(-1) === 'waiting') {
      expect(meshes()[0]?.geometry).toBe(old);
      expect([height(0), meshes()[0]?.position.x]).toEqual([0, 0]);
      said.push(sync());
    }
    expect(said).toEqual(['waiting', 'waiting', 'done']);
    expect([height(0), meshes()[0]?.position.x]).toEqual([1, 1]);
    expect(card.readAll(meshes()[0]!.geometry).index).toHaveLength(18);
    expect(reads).toEqual([101]);
    expect(card.buffers.size).toBe(3);
    expect(sync()).toBe('done');
  });

  it('is seen although it goes on changing', () => {
    const { sync, change, height } = setUpLarge([object(1)]);
    const seen = [];
    for (let step = 0; step < 12; step += 1) {
      if (sync(change(101)) !== 'waiting') seen.push(height(0));
    }
    // Not the newest, but each time a newer one.
    expect(seen.length).toBeGreaterThan(2);
    expect(seen).toEqual([...new Set(seen)].sort((a, b) => a! - b!));
    let last = sync();
    while (last !== 'done') last = sync();
    expect(height(0)).toBe(12);
  });

  it('is given up when nobody needs it any more', () => {
    const { objects, session, sync, change, meshes, card, reads } = setUpLarge([
      object(1),
      object(2),
    ]);
    const left = vi.spyOn(session, 'leaveMesh');
    expect(sync(change(101))).toBe('waiting');
    objects.shift();
    expect(sync()).toBe('done');
    expect(left).toHaveBeenCalledOnce();
    expect([meshes().length, card.buffers.size, reads]).toEqual([1, 3, [101]]);
  });

  it('is not read again because something else has come', () => {
    const { objects, sync, change, height, meshes, reads } = setUpLarge([object(1)]);
    expect(sync(change(101))).toBe('waiting');
    objects.push(object(2));
    while (sync() !== 'done');
    expect(reads).toEqual([101, 102]);
    expect([meshes().length, height(0)]).toEqual([2, 1]);

    // But what somebody has changed on purpose must not be seen with the wrong shape.
    reads.length = 0;
    expect(sync(change(101))).toBe('waiting');
    objects.push(object(3));
    expect(sync(change(101))).toBe('waiting');
    while (sync() !== 'done');
    expect(reads).toEqual([101, 101, 103]);
    expect(height(0)).toBe(3);
  });

  it('comes with its lines if they are wanted meanwhile', () => {
    const { sync, change, meshes, card } = setUpLarge([object(1)]);
    expect(sync(change(101))).toBe('waiting');
    while (sync(new Set(), { withEdges: true }) !== 'done');
    const lines = meshes()[0]?.children[0] as Mesh;
    expect(card.read(lines.geometry.getIndex())).toHaveLength(36);
    expect(card.buffers.size).toBe(4);
  });

  it('leaves nothing behind when the view is cleared on the way', () => {
    const { mirror, sync, change, meshes, card } = setUpLarge([object(1)]);
    expect(sync(change(101))).toBe('waiting');
    mirror.clear();
    expect(card.buffers.size).toBe(0);
    while (sync() !== 'done');
    expect(meshes()).toHaveLength(1);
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
