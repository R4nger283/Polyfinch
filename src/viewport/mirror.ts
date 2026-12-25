import {
  Box3,
  BufferAttribute,
  BufferGeometry,
  Group,
  LineSegments,
  Mesh,
  Sphere,
  Vector3,
  type Material,
  type TypedArray,
} from 'three';

import type { CoreSession, MeshId, ObjectId, ObjectInfo } from '../session';
import type { Bounds } from './camera';
import { edgeIndices } from './edges';
import { EDGE_LAYER, SELECTED_LAYER } from './layers';

/**
 * Meshes that repeat what the core session contains. Nothing here is a source of truth: it can be
 * cleared and rebuilt from the session at any time. Reference pictures are drawn by `pictures.ts`,
 * but count for the bounds and the selection.
 */
export interface SceneMirror {
  group: Group;
  /**
   * Makes the group equal to the session. Buffers are read only for new meshes and for
   * `changedMeshes`; moving, turning, stretching and hiding an object costs no upload.
   * The lines around the faces are made when they are first asked for.
   */
  sync(session: CoreSession, changedMeshes: ReadonlySet<MeshId>, withEdges?: boolean): void;
  /** Bounds of everything visible after the last `sync`; null when there is nothing to see. */
  bounds(): Bounds | null;
  /** What the last `sync` found. */
  objects(): readonly ObjectInfo[];
  /** Whether anything selected is visible, that is, whether an outline must be drawn. */
  showsSelection(): boolean;
  clear(): void;
}

export function createSceneMirror(material: Material, edgeMaterial: Material): SceneMirror {
  const group = new Group();
  /** One per mesh of the core, however many objects show it. */
  const geometries = new Map<MeshId, BufferGeometry>();
  const edges = new Map<MeshId, BufferGeometry>();
  const meshes = new Map<ObjectId, Mesh<BufferGeometry>>();
  let bounds: Bounds | null = null;
  let showsSelection = false;
  let objects: readonly ObjectInfo[] = [];

  const removeUnless = (
    keepGeometry: (id: MeshId) => boolean,
    keepObject: (id: ObjectId) => boolean,
  ) => {
    for (const [id, geometry] of geometries) {
      if (keepGeometry(id)) continue;
      geometry.dispose();
      geometries.delete(id);
      edges.get(id)?.dispose();
      edges.delete(id);
    }
    // Also those whose geometry is gone: should reading it again fail, nothing half-made is drawn.
    const remaining = new Set(geometries.values());
    for (const [id, mesh] of meshes) {
      if (keepObject(id) && remaining.has(mesh.geometry)) continue;
      group.remove(mesh);
      meshes.delete(id);
    }
  };

  const geometryOf = (session: CoreSession, object: ObjectInfo) => {
    const known = geometries.get(object.meshId);
    if (known) return known;
    const geometry = createGpuGeometry(session, object);
    geometries.set(object.meshId, geometry);
    return geometry;
  };

  const meshOf = (object: ObjectInfo, geometry: BufferGeometry) => {
    const known = meshes.get(object.id);
    if (known) return known;
    const mesh = new Mesh(geometry, material);
    meshes.set(object.id, mesh);
    group.add(mesh);
    return mesh;
  };

  /** Hangs below the mesh of its object, so it moves and hides with it. */
  const showEdges = (session: CoreSession, { meshId }: ObjectInfo, mesh: Mesh<BufferGeometry>) => {
    let geometry = edges.get(meshId);
    if (!geometry) {
      geometry = createEdgeGeometry(session, meshId, mesh.geometry);
      edges.set(meshId, geometry);
    }
    const [known] = mesh.children as LineSegments[];
    if (known) known.geometry = geometry;
    else {
      const lines = new LineSegments(geometry, edgeMaterial);
      lines.layers.set(EDGE_LAYER);
      mesh.add(lines);
    }
  };

  return {
    group,
    sync(session, changedMeshes, withEdges = false) {
      objects = session.objects();
      bounds = boundsOf(objects);
      showsSelection = objects.some(({ selected, visible }) => selected && visible);
      const solid = objects.filter(({ image }) => !image);
      const usedMeshes = new Set(solid.map(({ meshId }) => meshId));
      const present = new Set(solid.map(({ id }) => id));
      removeUnless(
        (id) => usedMeshes.has(id) && !changedMeshes.has(id),
        (id) => present.has(id),
      );
      for (const object of solid) {
        const geometry = geometryOf(session, object);
        const mesh = meshOf(object, geometry);
        mesh.geometry = geometry;
        mesh.position.set(...object.transform.position);
        mesh.quaternion.set(...object.transform.rotation);
        mesh.scale.set(...object.transform.scale);
        mesh.visible = object.visible;
        if (object.selected) mesh.layers.enable(SELECTED_LAYER);
        else mesh.layers.disable(SELECTED_LAYER);
        if (withEdges) showEdges(session, object, mesh);
        else mesh.clear();
      }
    },
    bounds: () => bounds,
    objects: () => objects,
    showsSelection: () => showsSelection,
    clear() {
      removeUnless(
        () => false,
        () => false,
      );
    },
  };
}

/** Hidden objects and those without points must not stretch the bounds; a picture counts none. */
export function boundsOf(objects: readonly ObjectInfo[]): Bounds | null {
  let bounds: Bounds | null = null;
  for (const { pointCount, image, visible, boundsMin, boundsMax } of objects) {
    if ((pointCount === 0 && !image) || !visible) continue;
    if (!bounds) {
      bounds = { min: [...boundsMin], max: [...boundsMax] };
      continue;
    }
    for (const axis of [0, 1, 2] as const) {
      bounds.min[axis] = Math.min(bounds.min[axis], boundsMin[axis]);
      bounds.max[axis] = Math.max(bounds.max[axis], boundsMax[axis]);
    }
  }
  return bounds;
}

/**
 * The only place that reads the session's buffers. They are views into WASM memory
 * that the next core call may detach, and Three.js uploads later, when it draws. So the views are
 * copied here, and each copy is dropped as soon as the graphics card has it: a big model would
 * otherwise stay in memory twice. After a lost context the geometry is rebuilt from the session.
 */
function createGpuGeometry(session: CoreSession, object: ObjectInfo): BufferGeometry {
  const geometry = new BufferGeometry();
  session.withRenderBuffers(object.meshId, ({ positions, normals, indices }) => {
    geometry.setAttribute('position', uploadOnce(positions.slice(), 3));
    geometry.setAttribute('normal', uploadOnce(normals.slice(), 3));
    geometry.setIndex(uploadOnce(indices.slice(), 1));
  });
  // Known from the core; Three.js could not compute it once the arrays are dropped.
  const box = new Box3(new Vector3(...object.localMin), new Vector3(...object.localMax));
  geometry.boundingSphere = box.getBoundingSphere(new Sphere());
  return geometry;
}

/** The points are the ones of the surface and are on the graphics card only once. */
function createEdgeGeometry(session: CoreSession, meshId: MeshId, surface: BufferGeometry) {
  const geometry = new BufferGeometry();
  geometry.setAttribute('position', surface.getAttribute('position'));
  geometry.boundingSphere = surface.boundingSphere;
  session.withRenderBuffers(meshId, ({ indices, triangleFaces }) => {
    geometry.setIndex(uploadOnce(edgeIndices(indices, triangleFaces), 1));
  });
  return geometry;
}

/** The array is dropped once the graphics card has it. */
export function uploadOnce(copy: TypedArray, itemSize: number): BufferAttribute {
  const attribute = new BufferAttribute(copy, itemSize);
  attribute.onUpload(() => {
    attribute.array = new Float32Array();
  });
  return attribute;
}
