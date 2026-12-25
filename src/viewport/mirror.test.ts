import { MeshBasicMaterial, type BufferAttribute, type Mesh } from 'three';
import { describe, expect, it, vi } from 'vitest';

import type { CoreSession, ObjectInfo } from '../session';
import { boundsOf, createSceneMirror } from './mirror';
import { SELECTED_LAYER } from './layers';
import { objectInfo as object } from './testing';

/** One triangle per mesh; the views are wiped after reading, like detached WASM memory. */
function fakeSession(objects: ObjectInfo[]) {
  const reads: number[] = [];
  const session: Pick<CoreSession, 'objects' | 'withRenderBuffers'> = {
    objects: () => objects,
    withRenderBuffers(meshId, read) {
      reads.push(meshId);
      const buffers = {
        positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]),
        normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
        indices: new Uint32Array([0, 1, 2]),
        triangleFaces: new Uint32Array([0]),
      };
      const result = read(buffers);
      Object.values(buffers).forEach((view) => view.fill(9));
      return result;
    },
  };
  return { session: session as CoreSession, reads };
}

function setUp(objects: ObjectInfo[]) {
  const { session, reads } = fakeSession(objects);
  const mirror = createSceneMirror(new MeshBasicMaterial(), new MeshBasicMaterial());
  mirror.sync(session, new Set());
  const meshes = () => mirror.group.children as Mesh[];
  return { objects, session, reads, mirror, meshes };
}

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

  it('rebuilds everything after `clear`', () => {
    const { session, mirror, meshes } = setUp([object(1), object(2)]);
    mirror.clear();
    expect(meshes()).toHaveLength(0);
    mirror.sync(session, new Set());
    expect(meshes()).toHaveLength(2);
  });
});

describe('boundsOf', () => {
  it('joins all objects and skips empty and hidden ones', () => {
    const empty = object(3, { pointCount: 0, boundsMin: [-99, 0, 0] });
    const far = object(2, { boundsMin: [4, -2, 0], boundsMax: [5, 0, 7] });
    const hidden = object(4, { visible: false, boundsMax: [99, 0, 0] });
    expect(boundsOf([empty, object(1), hidden, far])).toEqual({ min: [0, -2, 0], max: [5, 1, 7] });
    expect(boundsOf([empty])).toBeNull();
  });
});
