import {
  DynamicDrawUsage,
  InstancedBufferAttribute,
  Frustum,
  Group,
  InstancedMesh,
  Matrix4,
  Quaternion,
  Sphere,
  Vector3,
  type BufferGeometry,
  type Camera,
  type Material,
} from 'three';

import type { MeshId, Transform } from '../session';
import { EDGE_LAYER, SELECTED_LAYER, SURFACE_LAYER } from './layers';
import { PLAIN } from './paints';

/**
 * Draws many objects of the same shape in one go. Three.js draws each by itself otherwise, and with
 * hundreds of them that costs more than everything else.
 */
export interface Batches {
  group: Group;
  /** Everything that is to be drawn in this way from now on. */
  sync(sets: readonly SameShape[]): void;
  /** Call before each drawing. What `eye` cannot see is left out, as Three.js does it. */
  follow(eye: Camera): void;
  /** Those that show another geometry are gone. */
  keepOnly(geometries: ReadonlySet<BufferGeometry | null>): void;
}

/** Objects of the same shape. They can have different places and colours. */
export interface SameShape {
  shape: MeshId;
  selected: boolean;
  /** One sees through all of it, so that only an outline is drawn from it here (`glass.ts`). */
  isGlass: boolean;
  /** With a bounding sphere. */
  geometry: BufferGeometry;
  /** The lines around the faces, if they are to be drawn. */
  edges: BufferGeometry | null;
  transforms: readonly Transform[];
  /** Where the colours of each begin, as `Paints.placeOf` says. */
  paints: readonly number[];
}

interface Batch {
  surface: InstancedMesh;
  lines: InstancedMesh | null;
  /** The matrix of each object, 16 numbers. */
  places: Float64Array;
  /** The sphere around each object: its middle and its radius. */
  spheres: Float64Array;
  paints: readonly number[];
  count: number;
}

/** Room for a few more, so that not every new object needs a new buffer. */
const roomFor = (count: number) => Math.ceil(count * 1.5);

export function createBatches(materials: { surface: Material; edges: Material }): Batches {
  const group = new Group();
  const batches = new Map<string, Batch>();

  const frustum = new Frustum();
  const view = new Matrix4();
  const sphere = new Sphere();
  const place = new Matrix4();
  const [position, rotation, scale] = [new Vector3(), new Quaternion(), new Vector3()];

  function remove(name: string, { surface, lines }: Batch) {
    // This frees the matrices only; the geometry belongs to whoever gave it.
    for (const shape of [surface, lines]) {
      if (!shape) continue;
      group.remove(shape);
      shape.dispose();
    }
    batches.delete(name);
  }

  function create(name: string, set: SameShape): Batch {
    const room = roomFor(set.transforms.length);
    const surface = new InstancedMesh(set.geometry, materials.surface, room);
    surface.instanceMatrix.setUsage(DynamicDrawUsage);
    // To Three.js it is a colour. Our shaders look for it in their table (`paints.ts`).
    surface.instanceColor = new InstancedBufferAttribute(new Float32Array(room), 1);
    surface.instanceColor.setUsage(DynamicDrawUsage);
    surface.frustumCulled = false;
    // Three.js would measure all of them to know which to draw first.
    surface.boundingSphere = new Sphere();
    if (set.selected) surface.layers.enable(SELECTED_LAYER);
    if (set.isGlass) surface.layers.disable(SURFACE_LAYER);
    group.add(surface);
    const batch = {
      ...{ surface, lines: null, count: 0, paints: set.paints },
      ...{ places: new Float64Array(16 * room), spheres: new Float64Array(4 * room) },
    };
    batches.set(name, batch);
    return batch;
  }

  function showLines(batch: Batch, edges: BufferGeometry | null) {
    if (batch.lines && edges) batch.lines.geometry = edges;
    else if (batch.lines) {
      group.remove(batch.lines);
      batch.lines = null;
    } else if (edges) {
      const lines = new InstancedMesh(edges, materials.edges, 0);
      // Three.js has only surfaces of this kind, but draws lines in the same way when asked.
      Object.assign(lines, { isMesh: false, isLine: true, isLineSegments: true });
      lines.instanceMatrix = batch.surface.instanceMatrix;
      lines.frustumCulled = false;
      lines.boundingSphere = new Sphere();
      lines.layers.set(EDGE_LAYER);
      group.add(lines);
      batch.lines = lines;
    }
  }

  function put(batch: Batch, geometry: BufferGeometry, transforms: readonly Transform[]) {
    batch.count = transforms.length;
    transforms.forEach((transform, number) => {
      position.set(...transform.position);
      rotation.set(...transform.rotation);
      scale.set(...transform.scale);
      place.compose(position, rotation, scale).toArray(batch.places, 16 * number);
      if (geometry.boundingSphere) sphere.copy(geometry.boundingSphere).applyMatrix4(place);
      sphere.center.toArray(batch.spheres, 4 * number);
      batch.spheres[4 * number + 3] = sphere.radius;
    });
  }

  return {
    group,
    sync(sets) {
      const wanted = new Set<string>();
      for (const set of sets) {
        const name = `${String(set.shape)} ${String(set.selected)} ${String(set.isGlass)}`;
        wanted.add(name);
        let batch = batches.get(name);
        if (batch && batch.spheres.length < 4 * set.transforms.length) {
          remove(name, batch);
          batch = undefined;
        }
        batch ??= create(name, set);
        batch.surface.geometry = set.geometry;
        showLines(batch, set.edges);
        put(batch, set.geometry, set.transforms);
        batch.paints = set.paints;
      }
      for (const [name, batch] of batches) if (!wanted.has(name)) remove(name, batch);
    },
    follow(eye) {
      if (batches.size === 0) return;
      eye.updateMatrixWorld();
      view.multiplyMatrices(eye.projectionMatrix, eye.matrixWorldInverse);
      frustum.setFromProjectionMatrix(view, eye.coordinateSystem, eye.reversedDepth);
      // The graphics card knows only seven digits. Measured from the eye they are enough also for
      // what is kilometres away from the origin.
      const { x, y, z } = group.position.setFromMatrixPosition(eye.matrixWorld);
      const beside = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, x, y, z, 0];
      for (const { surface, lines, places, spheres, paints, count } of batches.values()) {
        const { instanceMatrix, instanceColor } = surface;
        const sent = instanceMatrix.array;
        let seen = 0;
        let [first, last] = [sent.length, -1];
        for (let number = 0; number < count; number += 1) {
          sphere.center.fromArray(spheres, 4 * number);
          sphere.radius = spheres[4 * number + 3] ?? 0;
          if (!frustum.intersectsSphere(sphere)) continue;
          for (let cell = 0; cell < 16; cell += 1) {
            const value = Math.fround((places[16 * number + cell] ?? 0) - (beside[cell] ?? 0));
            if (sent[16 * seen + cell] === value) continue;
            sent[16 * seen + cell] = value;
            first = Math.min(first, 16 * seen);
            last = 16 * (seen + 1);
          }
          const paint = paints[number] ?? PLAIN;
          if (instanceColor && instanceColor.array[seen] !== paint) {
            instanceColor.array[seen] = paint;
            instanceColor.needsUpdate = true;
          }
          seen += 1;
        }
        for (const shape of [surface, lines]) {
          if (!shape) continue;
          shape.count = seen;
          shape.visible = seen > 0;
        }
        if (last < 0) continue;
        instanceMatrix.addUpdateRange(first, last - first);
        instanceMatrix.needsUpdate = true;
      }
    },
    keepOnly(geometries) {
      for (const [name, batch] of batches) {
        if (!geometries.has(batch.surface.geometry)) remove(name, batch);
      }
    },
  };
}
