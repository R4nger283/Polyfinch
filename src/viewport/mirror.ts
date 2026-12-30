import {
  Box3,
  BufferGeometry,
  Group,
  LineSegments,
  Mesh,
  Sphere,
  Vector3,
  type Camera,
  type Material,
} from 'three';

import type {
  CoreSession,
  MaterialId,
  MaterialInfo,
  MeshId,
  Modifier,
  ObjectId,
  ObjectInfo,
} from '../session';
import { createBatches, type SameShape } from './batches';
import type { Bounds } from './camera';
import { createGlass, type GlassPiece } from './glass';
import {
  CAGE_LAYER,
  EDGE_LAYER,
  RESHAPED_LAYER,
  RESULT_LAYER,
  SELECTED_LAYER,
  SURFACE_LAYER,
} from './layers';
import { drawFrom, type Paints } from './paints';
import { createShapes, type GraphicsMemory } from './shapes';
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
   * If that takes longer than `mayTake`, call again later: until all shapes are there, the group
   * stays as it is. Changes that come meanwhile have to wait until it has been shown what the
   * session had at the beginning, or else nothing new would be seen while somebody goes on
   * dragging.
   * The lines around the faces are made when they are first asked for.
   * The object that is being edited is drawn without its effects, and what they make of it as a
   * thin veil around it. If they or a hole give it another shape, that one is drawn, and the
   * object itself is the cage in which it lies.
   * Holes are striped. What is at work in others is seen only while it is selected.
   * With `inBatches`, objects of the same shape are drawn in one go, also in different colours.
   */
  sync(session: CoreSession, changedMeshes: ReadonlySet<MeshId>, how?: MirrorOptions): Progress;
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
  /** Whether anything is seen of which one can see through a part. */
  showsGlass(): boolean;
  /** Whether something is painted by hand. */
  showsPaint(): boolean;
  /** When a whole shape last needed room on the graphics card, as of `performance.now()`. */
  lastSent(): number;
  clear(): void;
}

/**
 * How far the group has got: it is as it was, it shows something newer but not the newest yet, or
 * it is equal to the session.
 */
export type Progress = 'waiting' | 'closer' | 'done';

interface MirrorOptions {
  withEdges?: boolean;
  /** Not where it matters which object is drawn first. */
  inBatches?: boolean;
  /** What one can see through is drawn as glass, after everything else and from far to near. */
  withGlass?: boolean;
  /** The object that is being edited. */
  edited?: ObjectId | null | undefined;
  /** Draws nothing but these. The buffers of the others stay for the next time. */
  only?: ReadonlySet<ObjectId> | undefined;
  /** In milliseconds. */
  mayTake?: number;
}

export interface MirrorMaterials {
  surface: Material;
  edges: Material;
  /** The same for many objects at once. */
  batchSurface: Material;
  batchEdges: Material;
  /** For what one can see through; draws only that part of an object. */
  clear: Material;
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

/** Everything that is to be shown at once. */
interface Scene {
  objects: readonly ObjectInfo[];
  materials: readonly MaterialInfo[];
  /** The edited object as it is below its effects, if it has some. */
  source: ObjectInfo | null;
  /** Drawn in one go each, and drawn one by one. */
  same: AtLeastOne[];
  single: readonly ObjectInfo[];
  /** Those that one can see through: whether it is all of it, or only a part. */
  glass: ReadonlyMap<ObjectId, 'all' | 'part'>;
  /** The shapes that this needs, and those of them on which a picture lies. */
  shapes: ReadonlySet<MeshId>;
  textured: ReadonlySet<MeshId>;
  how: {
    withEdges: boolean;
    inBatches: boolean;
    edited: ObjectId | null;
    only: ReadonlySet<ObjectId> | undefined;
  };
}

function sceneOf(session: CoreSession, options: MirrorOptions): Scene {
  const [objects, materials] = [session.objects(), session.materials()];
  const { withEdges = false, inBatches = false, withGlass = false, edited = null, only } = options;
  const own = objects.find(({ id, meshId, sourceId }) => id === edited && meshId !== sourceId);
  const source = own ? asEdited(own) : null;
  const drawn = objects.filter(({ id, image }) => !image && (!only || only.has(id)));
  const clear = new Set(materials.filter(({ look }) => look.transparency > 0).map(({ id }) => id));
  const isClear = (material: MaterialId | null) => material !== null && clear.has(material);
  const glass = new Map<ObjectId, 'all' | 'part'>();
  for (const { id, materials: own } of withGlass && clear.size > 0 ? drawn : []) {
    if (own.some(isClear)) glass.set(id, own.every(isClear) ? 'all' : 'part');
  }
  const alike = drawn.filter(({ id }) => id !== edited);
  const same = inBatches ? sameShapes(alike, glass) : [];
  const inOneGo = new Set(same.flat());
  const shapes = new Set(drawn.map(({ shapeId }) => shapeId));
  if (source && drawn.some(({ id }) => id === edited)) shapes.add(source.shapeId);
  const withPicture = new Set(materials.filter(({ look }) => look.texture).map(({ id }) => id));
  const hasPicture = (object: ObjectInfo) =>
    object.materials.some((material) => material !== null && withPicture.has(material));
  const textured = new Set(
    withPicture.size > 0 ? drawn.filter(hasPicture).map(({ shapeId }) => shapeId) : [],
  );
  if (own && source && textured.has(own.shapeId)) textured.add(source.shapeId);
  const single = drawn.filter((object) => !inOneGo.has(object));
  const how = { withEdges, inBatches, edited, only };
  return { objects, materials, source, same, single, glass, shapes, textured, how };
}

/** Whether they show the same objects with the same shapes, wherever and however large. */
function isAlike(one: Scene, other: Scene): boolean {
  if (one.objects.length !== other.objects.length) return false;
  const [{ how }, now] = [one, other.how];
  return (
    how.withEdges === now.withEdges &&
    how.inBatches === now.inBatches &&
    how.edited === now.edited &&
    how.only === now.only &&
    one.objects.every(({ id, shapeId, sourceId }, number) => {
      const same = other.objects[number];
      return same?.id === id && same.shapeId === shapeId && same.sourceId === sourceId;
    })
  );
}

export function createSceneMirror(
  materials: MirrorMaterials,
  paints: Pick<Paints, 'set' | 'placeOf'>,
  gl: GraphicsMemory,
): SceneMirror {
  const group = new Group();
  const batches = createBatches({ surface: materials.batchSurface, edges: materials.batchEdges });
  const pile = createGlass(materials.clear);
  group.add(batches.group, pile.group);
  const shapes = createShapes(gl);
  const meshes = new Map<ObjectId, Mesh<BufferGeometry>>();
  let shown: Scene | null = null;
  /** What is to be shown next, and the shapes that it still waits for. */
  let next: { scene: Scene; missing: Set<MeshId> } | null = null;
  let bounds: Bounds | null = null;
  let showsSelection = false;
  let showsCage = false;
  let showsGlass = false;

  const surfaceOf = ({ shapeId }: ObjectInfo) =>
    shapes.get(shapeId)?.surface ?? new BufferGeometry();
  const linesOf = ({ shapeId }: ObjectInfo) => shapes.get(shapeId)?.lines ?? new BufferGeometry();

  function measure(object: ObjectInfo) {
    const shape = shapes.get(object.shapeId);
    if (!shape) return;
    // Known from the core; Three.js could not compute it from what is on the graphics card.
    const box = (shape.surface.boundingBox ??= new Box3());
    box.set(new Vector3(...object.localMin), new Vector3(...object.localMax));
    const sphere = (shape.surface.boundingSphere ??= new Sphere());
    box.getBoundingSphere(sphere);
    if (shape.lines) shape.lines.boundingSphere = sphere;
  }

  const meshOf = (object: ObjectInfo, geometry: BufferGeometry) => {
    const known = meshes.get(object.id);
    if (known) return known;
    const mesh = new Mesh(geometry, materials.surface);
    drawFrom(mesh);
    meshes.set(object.id, mesh);
    group.add(mesh);
    return mesh;
  };

  /** It has the colours of its object. */
  const showPart = (mesh: Mesh, part: Part, geometry: BufferGeometry | null) => {
    const known = mesh.children.find(({ name }) => name === part) as Mesh | undefined;
    if (known && geometry) known.geometry = geometry;
    else if (known) mesh.remove(known);
    else if (geometry) {
      const { Shape, layer } = PARTS[part];
      const shape = new Shape(geometry, materials[part]);
      shape.name = part;
      shape.layers.set(layer);
      drawFrom(shape, mesh);
      mesh.add(shape);
    }
  };

  /** Everything whose shape is not on the graphics card any more. */
  function removeEmpty() {
    const there = new Set(shapes.all().flatMap(({ surface, lines }) => [surface, lines]));
    batches.keepOnly(there);
    pile.keepOnly(there);
    for (const [id, mesh] of meshes) {
      const parts = [...mesh.children] as Mesh[];
      mesh.remove(...parts.filter(({ geometry }) => !there.has(geometry)));
      if (there.has(mesh.geometry)) continue;
      group.remove(mesh);
      meshes.delete(id);
    }
  }

  function show(scene: Scene) {
    const { objects, source, same, single, glass, how } = scene;
    const { withEdges, edited } = how;
    shown = scene;
    paints.set(scene.materials, new Set(objects.map((object) => object.materials)));
    bounds = boundsOf(source ? [...objects, source] : objects);
    showsSelection = objects.some(({ selected, visible }) => selected && visible);
    const used = [...objects.filter(({ image }) => !image), ...(source ? [source] : [])];
    shapes.settle(new Set(used.map(({ shapeId }) => shapeId)));
    for (const object of [...same.map(([first]) => first), ...single]) measure(object);
    if (source) measure(source);

    const present = new Set(single.map(({ id }) => id));
    for (const [id, mesh] of meshes) {
      if (present.has(id)) continue;
      group.remove(mesh);
      meshes.delete(id);
    }
    batches.sync(
      same.map(([first, ...others]): SameShape => {
        const { shapeId: shape, selected } = first;
        const isGlass = glass.get(first.id) === 'all';
        const edges = withEdges ? linesOf(first) : null;
        const all = [first, ...others];
        const transforms = all.map(({ transform }) => transform);
        const colors = all.map((object) => paints.placeOf(object.materials));
        const geometry = surfaceOf(first);
        return { shape, selected, isGlass, geometry, edges, transforms, paints: colors };
      }),
    );
    const pieces: GlassPiece[] = [];
    const addGlass = (object: ObjectInfo, geometry: BufferGeometry) => {
      if (!glass.has(object.id) || !object.seen) return;
      pieces.push({
        ...{ geometry, transform: object.transform },
        paint: paints.placeOf(object.materials),
      });
    };
    for (const object of same.flat()) addGlass(object, surfaceOf(object));
    showsCage = false;
    const hasHoles = objects.some(cuts);
    for (const object of single) {
      const below = object.id === source?.id ? source : null;
      const isCut = hasHoles && object.group !== null;
      const hasCage = below !== null && (isCut || isReshaped(object));
      showsCage ||= hasCage && object.seen;
      const geometry = surfaceOf(hasCage ? object : (below ?? object));
      const mesh = meshOf(object, geometry);
      mesh.geometry = geometry;
      mesh.position.set(...object.transform.position);
      mesh.quaternion.set(...object.transform.rotation);
      mesh.scale.set(...object.transform.scale);
      mesh.visible = object.seen;
      mesh.userData.paint = paints.placeOf(object.materials);
      const isTool = object.role !== 'solid' && object.id !== edited;
      mesh.material = isTool ? materials.tool : materials.surface;
      if (!isTool) addGlass(object, geometry);
      if (object.selected) mesh.layers.enable(SELECTED_LAYER);
      else mesh.layers.disable(SELECTED_LAYER);
      const isThere = isTool || glass.get(object.id) !== 'all';
      for (const layer of [SURFACE_LAYER, RESHAPED_LAYER]) {
        if (isThere && (layer === RESHAPED_LAYER) === hasCage) mesh.layers.enable(layer);
        else mesh.layers.disable(layer);
      }
      showPart(mesh, 'cage', hasCage ? surfaceOf(below) : null);
      showPart(mesh, 'edges', withEdges ? linesOf(below ?? object) : null);
      showPart(mesh, 'result', below && !hasCage ? surfaceOf(object) : null);
      showPart(mesh, 'resultEdges', below && withEdges ? linesOf(object) : null);
    }
    pile.sync(pieces);
    showsGlass = pieces.length > 0;
  }

  return {
    group,
    sync(session, changedMeshes, { mayTake = Infinity, ...options } = {}) {
      const until = performance.now() + mayTake;
      shapes.change(changedMeshes);
      const now = sceneOf(session, options);
      const wanted = { lines: now.how.withEdges, textured: now.textured };
      const missing = () => shapes.missing(now.shapes, wanted);
      const bring = (ids: Set<MeshId>) => shapes.bring(session, ids, wanted, until);
      let progress: Progress = 'waiting';
      try {
        if (next && isAlike(next.scene, now)) {
          if (!bring(next.missing)) return progress;
          const { scene } = next;
          next = null;
          show(scene);
          const isNewest = scene.objects === now.objects && scene.materials === now.materials;
          if (isNewest && missing().size === 0) return 'done';
          progress = 'closer';
        }
        shapes.giveUpUnless(now.shapes, wanted);
        next = { scene: now, missing: missing() };
        if (!bring(next.missing)) return progress;
        next = null;
        show(now);
        return 'done';
      } catch (error) {
        // Nothing half-made is drawn, and the next time everything is read.
        next = null;
        shapes.dropDoubtful();
        removeEmpty();
        throw error;
      }
    },
    follow(eye) {
      batches.follow(eye);
      pile.follow(eye);
    },
    bounds: () => bounds,
    objects: () => shown?.objects ?? [],
    showsSelection: () => showsSelection,
    showsCage: () => showsCage,
    showsGlass: () => showsGlass,
    showsPaint: () => shapes.hasPaint(),
    lastSent: () => shapes.lastSent(),
    clear() {
      next = null;
      shapes.clear();
      removeEmpty();
    },
  };
}

type AtLeastOne = [ObjectInfo, ...ObjectInfo[]];

/** Those that are seen and have the same shape, if there is more than one. */
function sameShapes(objects: readonly ObjectInfo[], glass: Scene['glass']): AtLeastOne[] {
  const sets = new Map<string, AtLeastOne>();
  for (const object of objects) {
    if (!object.seen || object.role !== 'solid') continue;
    const isGlass = glass.get(object.id) === 'all';
    const look = `${String(object.shapeId)} ${String(object.selected)} ${String(isGlass)}`;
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
