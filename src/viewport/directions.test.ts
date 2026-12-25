import type { InstancedBufferGeometry, Mesh, Scene, WebGLRenderer } from 'three';
import { PerspectiveCamera } from 'three';
import { describe, expect, it, vi } from 'vitest';

import type { CoreSession, ObjectInfo } from '../session';
import { createDirectionLines } from './directions';
import { objectInfo as object } from './testing';
import type { ViewportTheme } from './theme';

/** Two faces for each mesh; the views are wiped after reading, like detached WASM memory. */
function setUp() {
  const reads: number[] = [];
  const session: Pick<CoreSession, 'withFaceDirections'> = {
    withFaceDirections(meshId, read) {
      reads.push(meshId);
      const views = {
        middles: new Float32Array([0, 0, 1, 0, 0, 0]),
        areas: new Float32Array([0, 0, 4, 0, 0, -4]),
      };
      const result = read(views);
      Object.values(views).forEach((view) => view.fill(9));
      return result;
    },
  };
  const lines = createDirectionLines({} as ViewportTheme);
  const sync = (objects: ObjectInfo[], changed: number[] = []) => {
    lines.sync(session as CoreSession, objects, new Set(changed));
  };
  /** What would be drawn. */
  const drawn = () => {
    const meshes: Mesh<InstancedBufferGeometry>[] = [];
    const render = (scene: Scene) => {
      scene.traverse((it) => {
        if ('isMesh' in it) meshes.push(it as Mesh<InstancedBufferGeometry>);
      });
    };
    const eye = new PerspectiveCamera();
    lines.draw({ render } as unknown as WebGLRenderer, eye, { width: 8, height: 6 }, false);
    return meshes;
  };
  return { reads, sync, drawn, lines };
}

describe('createDirectionLines', () => {
  it('draws nothing without any object', () => {
    const { reads, sync, drawn } = setUp();
    sync([]);
    expect([drawn(), reads]).toEqual([[], []]);
  });

  it('copies one line for each face', () => {
    const { sync, drawn } = setUp();
    sync([object(1)]);
    const [mesh] = drawn();
    expect(mesh?.geometry.instanceCount).toBe(2);
    expect([...(mesh?.geometry.getAttribute('middle').array ?? [])]).toEqual([0, 0, 1, 0, 0, 0]);
    expect([...(mesh?.geometry.getAttribute('area').array ?? [])]).toEqual([0, 0, 4, 0, 0, -4]);
  });

  it('follows its object without reading the faces again', () => {
    const { reads, sync, drawn } = setUp();
    sync([object(1)]);
    const [before] = drawn();
    const transform = {
      position: [1, 2, 3],
      rotation: [0, 0, 1, 0],
      scale: [1, 2, 0.5],
    } satisfies ObjectInfo['transform'];
    sync([object(1, { transform })]);
    const [after] = drawn();
    expect(after).toBe(before);
    expect(after?.position.toArray()).toEqual([1, 2, 3]);
    expect(after?.quaternion.toArray()).toEqual([0, 0, 1, 0]);
    expect(after?.scale.toArray()).toEqual([1, 2, 0.5]);
    expect(reads).toEqual([101]);
  });

  it('reads a shared mesh once, a changed one again, and frees what is gone', () => {
    const { reads, sync, drawn } = setUp();
    sync([object(1), object(2, { meshId: 101 }), object(3)]);
    expect(reads).toEqual([101, 103]);
    const disposed = vi.fn();
    drawn().forEach(({ geometry }) => {
      geometry.addEventListener('dispose', disposed);
    });
    sync([object(1), object(2, { meshId: 101 }), object(3)], [103]);
    expect(reads).toEqual([101, 103, 103]);
    expect(disposed).toHaveBeenCalledTimes(1);
    sync([]);
    expect(drawn()).toEqual([]);
    // The one that two objects share; the new one for 103 was made after listening.
    expect(disposed).toHaveBeenCalledTimes(2);
  });

  it('comes back after a lost context', () => {
    const { reads, sync, drawn, lines } = setUp();
    sync([object(1)]);
    lines.clear();
    expect(drawn()).toEqual([]);
    sync([object(1)]);
    expect([drawn().length, reads]).toEqual([1, [101, 101]]);
  });
});
