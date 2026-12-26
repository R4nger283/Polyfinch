import {
  Box3,
  BufferGeometry,
  Group,
  LineSegments,
  Mesh,
  Sphere,
  Vector3,
  type BufferAttribute,
  type Camera,
  type Material,
} from 'three';

import type {
  CoreSession,
  MeshId,
  Modifier,
  ObjectId,
  ObjectInfo,
  RenderBuffers,
  RenderPart,
} from '../session';
import { createBatches, type SameShape } from './batches';
import type { Bounds } from './camera';
import { edgeIndices } from './edges';
import {
  CAGE_LAYER,
  EDGE_LAYER,
  RESHAPED_LAYER,
  RESULT_LAYER,
  SELECTED_LAYER,
  SURFACE_LAYER,
} from './layers';
import { dropStandIn, overwrite, uploadOnce } from './uploads';
import { moved, rotated, type Vec3 } from './vectors';

/**
 * Meshes that repeat what the core session contains. Nothing here is a source of truth: it can be
 * cleared and rebuilt from the session at any time. Reference pictures are drawn by `pictures.ts`,
 * but count for the bounds and the selection.
 */
export interface SceneMirror {
  group: Group;
  /**
   * Makes the group equal to the session. Buffers are read only for new meshes and for
   * `changedMeshes`, and of those only the part around the points that have moved, if nothing else
   * is different; moving, turning, stretching and hiding an object costs no upload.
   * The lines around the faces are made when they are first asked for.
   * The object that is being edited is drawn without its effects, and what they make of it as a
   * thin veil around it. If they or a hole give it another shape, that one is drawn, and the
   * object itself is the cage in which it lies.
   * Holes are striped. What is at work in others is seen only while it is selected.
   * With `inBatches`, objects that look the same but for their place are drawn in one go.
   */
  sync(session: CoreSession, changedMeshes: ReadonlySet<MeshId>, how?: MirrorOptions): void;
  /** Call before each picture. */
  follow(eye: Camera): void;
  /** Bounds of everything visible after the last `sync`; null when there is nothing to see. */
  bounds(): Bounds | null;
  /** What the last `sync` found. */
  objects(): readonly ObjectInfo[];
  /** Whether anything selected is visible, that is, whether an outline must be drawn. */
  showsSelection(): boolean;
  /** Whether the lines of the edited object need its depth instead of that of what is drawn. */
  showsCage(): boolean;
  clear(): void;
}

interface MirrorOptions {
  withEdges?: boolean;
  /** Not where it matters which object is drawn first. */
  inBatches?: boolean;
  /** The object that is being edited. */
  edited?: ObjectId | null | undefined;
  /** Draws nothing but these. The buffers of the others stay for the next time. */
  only?: ReadonlySet<ObjectId>;
}

export interface MirrorMaterials {
  surface: Material;
  edges: Material;
  /** The same for many objects at once. */
  batchSurface: Material;
  batchEdges: Material;
  /** For what effects make of the object that is being edited. */
  result: Material;
  resultEdges: Material;
  cage: Material;
  /** For what is there to shape others. */
  tool: Material;
}

/** Hangs below the mesh of its object, so it moves and hides with it. */
type Part = 'edges' | 'result' | 'resultEdges' | 'cage';
const PARTS = {
  edges: { Shape: LineSegments, layer: EDGE_LAYER },
  result: { Shape: Mesh, layer: RESULT_LAYER },
  resultEdges: { Shape: LineSegments, layer: EDGE_LAYER },
  cage: { Shape: Mesh, layer: CAGE_LAYER },
} as const;

/** These only put something beside the object. All others put another shape in its place. */
const adding: ReadonlySet<Modifier['kind']> = new Set(['mirror', 'repeat', 'repeatAround']);
const isReshaped = ({ modifiers }: ObjectInfo) =>
  modifiers.some(({ enabled, modifier }) => enabled && !adding.has(modifier.kind));
const cuts = ({ hole, role }: ObjectInfo) => hole && role === 'tool';

export function createSceneMirror(materials: MirrorMaterials): SceneMirror {
  const group = new Group();
  const batches = createBatches({ surface: materials.batchSurface, edges: materials.batchEdges });
  group.add(batches.group);
  /** One per shape, however many objects have it. */
  const geometries = new Map<MeshId, BufferGeometry>();
  const edges = new Map<MeshId, BufferGeometry>();
  /** Of `geometries`: what the session has changed since they were read. */
  const stale = new Set<MeshId>();
  /** Of `geometries`: in which only parts were read the last time. */
  const inParts = new Set<MeshId>();
  const meshes = new Map<ObjectId, Mesh<BufferGeometry>>();
  let bounds: Bounds | null = null;
  let showsSelection = false;
  let showsCage = false;
  let objects: readonly ObjectInfo[] = [];

  const forget = (id: MeshId) => {
    geometries.get(id)?.dispose();
    geometries.delete(id);
    edges.get(id)?.dispose();
    edges.delete(id);
    stale.delete(id);
    inParts.delete(id);
  };

  const removeUnless = (
    keepGeometry: (id: MeshId) => boolean,
    keepObject: (id: ObjectId) => boolean,
  ) => {
    for (const id of geometries.keys()) if (!keepGeometry(id)) forget(id);
    const remaining = new Set(geometries.values());
    batches.keepOnly(remaining);
    for (const [id, mesh] of meshes) {
      if (keepObject(id) && remaining.has(mesh.geometry)) continue;
      group.remove(mesh);
      meshes.delete(id);
    }
  };

  const geometryOf = (session: CoreSession, object: ObjectInfo) => {
    const { shapeId } = object;
    const known = geometries.get(shapeId);
    if (known && !stale.has(shapeId)) return known;
    try {
      session.withMeshDrawing(shapeId, known !== undefined, {
        whole(buffers) {
          // Also the lines around its faces.
          if (known) forget(shapeId);
          geometries.set(shapeId, createGpuGeometry(buffers));
        },
        part(part) {
          // The lines are the same, and their points are those of the surface.
          if (known) overwriteGeometry(known, part);
          inParts.add(shapeId);
        },
      });
    } catch (error) {
      // Nothing half-made is drawn, and the next time everything is read.
      removeUnless(
        (id) => !stale.has(id),
        () => true,
      );
      throw error;
    }
    stale.delete(shapeId);
    const geometry = geometries.get(shapeId) ?? new BufferGeometry();
    // Known from the core; Three.js could not compute it once the arrays are dropped.
    const box = new Box3(new Vector3(...object.localMin), new Vector3(...object.localMax));
    geometry.boundingSphere ??= new Sphere();
    box.getBoundingSphere(geometry.boundingSphere);
    return geometry;
  };

  const edgesOf = (session: CoreSession, object: ObjectInfo) => {
    const known = edges.get(object.shapeId);
    if (known) return known;
    const geometry = createEdgeGeometry(session, object.shapeId, geometryOf(session, object));
    edges.set(object.shapeId, geometry);
    return geometry;
  };

  const meshOf = (object: ObjectInfo, geometry: BufferGeometry) => {
    const known = meshes.get(object.id);
    if (known) return known;
    const mesh = new Mesh(geometry, materials.surface);
    meshes.set(object.id, mesh);
    group.add(mesh);
    return mesh;
  };

  const showPart = (mesh: Mesh, part: Part, geometry: BufferGeometry | null) => {
    const known = mesh.children.find(({ name }) => name === part) as Mesh | undefined;
    if (known && geometry) known.geometry = geometry;
    else if (known) mesh.remove(known);
    else if (geometry) {
      const { Shape, layer } = PARTS[part];
      const shape = new Shape(geometry, materials[part]);
      shape.name = part;
      shape.layers.set(layer);
      mesh.add(shape);
    }
  };

  return {
    group,
    sync(session, changedMeshes, how = {}) {
      const { withEdges = false, inBatches = false, edited = null, only } = how;
      objects = session.objects();
      const sources = new Map(
        objects
          .filter(({ id, meshId, sourceId }) => id === edited && meshId !== sourceId)
          .map((object) => [object.id, asEdited(object)]),
      );
      bounds = boundsOf([...objects, ...sources.values()]);
      showsSelection = objects.some(({ selected, visible }) => selected && visible);
      const solid = objects.filter(({ image }) => !image);
      const usedShapes = new Set([...solid, ...sources.values()].map(({ shapeId }) => shapeId));
      const drawn = only ? solid.filter(({ id }) => only.has(id)) : solid;
      const same = inBatches ? sameShapes(drawn.filter(({ id }) => id !== edited)) : [];
      const single = new Set(drawn);
      for (const set of same) for (const object of set) single.delete(object);
      const present = new Set([...single].map(({ id }) => id));
      removeUnless(
        (id) => usedShapes.has(id),
        (id) => present.has(id),
      );
      for (const id of changedMeshes) if (geometries.has(id)) stale.add(id);
      for (const id of inParts) {
        const geometry = geometries.get(id);
        if (!stale.has(id) && geometry && dropStandIns(geometry)) inParts.delete(id);
      }
      showsCage = false;
      const hasHoles = objects.some(cuts);
      batches.sync(
        same.map(([first, ...others]): SameShape => {
          const { shapeId: shape, selected } = first;
          const geometry = geometryOf(session, first);
          const lines = withEdges ? edgesOf(session, first) : null;
          const transforms = [first, ...others].map(({ transform }) => transform);
          return { shape, selected, geometry, edges: lines, transforms };
        }),
      );
      for (const object of single) {
        const source = sources.get(object.id);
        const isCut = hasHoles && object.group !== null;
        const hasCage = source !== undefined && (isCut || isReshaped(object));
        showsCage ||= hasCage && object.seen;
        const shown = hasCage ? object : (source ?? object);
        const geometry = geometryOf(session, shown);
        const mesh = meshOf(object, geometry);
        mesh.geometry = geometry;
        mesh.position.set(...object.transform.position);
        mesh.quaternion.set(...object.transform.rotation);
        mesh.scale.set(...object.transform.scale);
        mesh.visible = object.seen;
        const isTool = object.role !== 'solid' && object.id !== edited;
        mesh.material = isTool ? materials.tool : materials.surface;
        if (object.selected) mesh.layers.enable(SELECTED_LAYER);
        else mesh.layers.disable(SELECTED_LAYER);
        mesh.layers.disable(hasCage ? SURFACE_LAYER : RESHAPED_LAYER);
        mesh.layers.enable(hasCage ? RESHAPED_LAYER : SURFACE_LAYER);
        showPart(mesh, 'cage', hasCage ? geometryOf(session, source) : null);
        showPart(mesh, 'edges', withEdges ? edgesOf(session, source ?? object) : null);
        showPart(mesh, 'result', source && !hasCage ? geometryOf(session, object) : null);
        showPart(mesh, 'resultEdges', source && withEdges ? edgesOf(session, object) : null);
      }
    },
    follow: (eye) => batches.follow(eye),
    bounds: () => bounds,
    objects: () => objects,
    showsSelection: () => showsSelection,
    showsCage: () => showsCage,
    clear() {
      removeUnless(
        () => false,
        () => false,
      );
    },
  };
}

type AtLeastOne = [ObjectInfo, ...ObjectInfo[]];

/** Those that are seen and differ only in their place, if there is more than one. */
function sameShapes(objects: readonly ObjectInfo[]): AtLeastOne[] {
  const sets = new Map<string, AtLeastOne>();
  for (const object of objects) {
    if (!object.seen || object.role !== 'solid') continue;
    const look = `${String(object.shapeId)} ${String(object.selected)}`;
    const set = sets.get(look);
    if (set) set.push(object);
    else sets.set(look, [object]);
  }
  return [...sets.values()].filter(({ length }) => length > 1);
}

/** The object as it is below its effects and without holes: what is edited. */
export function asEdited(object: ObjectInfo): ObjectInfo {
  const { meshId, sourceId, transform, pointCount } = object;
  if (meshId === sourceId) return object;
  const { sourceMin: localMin, sourceMax: localMax } = object;
  const { position, rotation, scale } = transform;
  const corners = [0, 1, 2, 3, 4, 5, 6, 7].map((corner) => {
    const own = ([0, 1, 2] as const).map(
      (axis) => ((corner >> axis) & 1 ? localMax : localMin)[axis] * scale[axis],
    );
    return moved(position, rotated(own as Vec3, rotation), 1);
  });
  const along = (axis: 0 | 1 | 2) => corners.map((corner) => corner[axis]);
  return {
    ...object,
    ...{ meshId: sourceId, shapeId: sourceId, localMin, localMax },
    // How many it has is not known here, only that it is there even if nothing is left of it.
    pointCount: Math.max(pointCount, 1),
    boundsMin: [Math.min(...along(0)), Math.min(...along(1)), Math.min(...along(2))],
    boundsMax: [Math.max(...along(0)), Math.max(...along(1)), Math.max(...along(2))],
  };
}

/** What is not seen and what has no points must not stretch the bounds; a picture counts none. */
export function boundsOf(objects: readonly ObjectInfo[]): Bounds | null {
  let bounds: Bounds | null = null;
  for (const object of objects) {
    const { pointCount, image, seen, boundsMin, boundsMax } = object;
    if ((pointCount === 0 && !image) || !seen) continue;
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
 * The session's buffers are views into WASM memory that the next core call may detach,
 * and Three.js uploads later, when it draws. So the views are copied here, and each copy is dropped
 * as soon as the graphics card has it: a big model would otherwise stay in memory twice. After a
 * lost context the geometry is rebuilt from the session.
 */
function createGpuGeometry({ positions, normals, indices }: RenderBuffers): BufferGeometry {
  const geometry = new BufferGeometry();
  geometry.setAttribute('position', uploadOnce(positions.slice(), 3));
  geometry.setAttribute('normal', uploadOnce(normals.slice(), 3));
  geometry.setIndex(uploadOnce(indices.slice(), 1));
  return geometry;
}

function attributesOf(geometry: BufferGeometry) {
  const { position, normal } = geometry.attributes as Record<string, BufferAttribute>;
  return { position, normal, index: geometry.index };
}

function overwriteGeometry(geometry: BufferGeometry, part: RenderPart) {
  const { position, normal, index } = attributesOf(geometry);
  if (!position || !normal || !index) return;
  let [vertices, places] = [0, 0];
  for (let run = 0; run < part.runs.length; run += 4) {
    const [vertex = 0, vertexCount = 0, place = 0, placeCount = 0] = part.runs.subarray(run);
    const numbers = [3 * vertices, 3 * (vertices + vertexCount)] as const;
    overwrite(position, 3 * vertex, part.positions.subarray(...numbers));
    overwrite(normal, 3 * vertex, part.normals.subarray(...numbers));
    overwrite(index, place, part.indices.subarray(places, places + placeCount));
    vertices += vertexCount;
    places += placeCount;
  }
}

function dropStandIns(geometry: BufferGeometry): boolean {
  const all = Object.values(attributesOf(geometry)).filter((it) => it != null);
  return all.map(dropStandIn).every(Boolean);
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
