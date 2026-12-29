import {
  BufferGeometry,
  DynamicDrawUsage,
  Frustum,
  Group,
  InstancedInterleavedBuffer,
  InstancedMesh,
  InterleavedBufferAttribute,
  Matrix4,
  Quaternion,
  Sphere,
  Vector3,
  type Camera,
  type InstancedBufferAttribute,
  type Material,
} from 'three';

import type { Transform } from '../session';
import { GLASS_LAYER } from './layers';

/**
 * Draws what one can see through. What lies behind has to be there before what lies in front of it,
 * but only where the two meet on the screen: everything else of the same shape is drawn in one go.
 */
export interface Glass {
  group: Group;
  /** Everything that is to be drawn in this way from now on. */
  sync(pieces: readonly GlassPiece[]): void;
  /** Call before each drawing. What `eye` cannot see is left out. */
  follow(eye: Camera): void;
  /** Those that show another geometry are gone. */
  keepOnly(geometries: ReadonlySet<BufferGeometry | null>): void;
}

export interface GlassPiece {
  /** With a bounding sphere and a bounding box. */
  geometry: BufferGeometry;
  transform: Transform;
  /** Where its colours begin, as `Paints.placeOf` says. */
  paint: number;
}

/** Into so many cells the screen is divided along each side, or into fewer if that is much work. */
const MOST_CELLS = 128;
const LEAST_CELLS = 8;
/** So many cells may be looked at for one picture: about a millisecond. */
const MOST_VISITS = 200_000;
/** A matrix and the place of the colours. */
const STRIDE = 17;
const NOTHING = new BufferGeometry();

interface Seen {
  number: number;
  /** Along the line of sight, from the eye. */
  distance: number;
  /** What it covers of the screen, from 0 to 1: left, bottom, right, top. */
  area: readonly [number, number, number, number];
  /** All with the same number lie beside each other on the screen; what is behind comes first. */
  layer: number;
}

export function createGlass(material: Material): Glass {
  const group = new Group();
  /** Drawn one after the other: each shows some objects of the same shape. */
  const runs: InstancedMesh[] = [];
  let pieces: readonly GlassPiece[] = [];
  /** The matrix of each object, 16 numbers, and the sphere around it: its middle and its radius. */
  let places = new Float64Array(0);
  let spheres = new Float64Array(0);
  let buffer = new InstancedInterleavedBuffer(new Float32Array(0), STRIDE);

  const frustum = new Frustum();
  const view = new Matrix4();
  const toScreen = new Matrix4();
  const sphere = new Sphere();
  const place = new Matrix4();
  const corner = new Vector3();
  const [position, rotation, scale] = [new Vector3(), new Quaternion(), new Vector3()];

  /** Where its box is on the screen: never smaller than the piece itself. Needs `view`. */
  function areaOf(number: number): Seen['area'] {
    const box = pieces[number]?.geometry.boundingBox;
    if (!box) return [0, 0, 1, 1];
    toScreen.multiplyMatrices(view, place.fromArray(places, 16 * number));
    const e = toScreen.elements;
    const [byX = 0, byY = 0, byZ = 0, always = 1] = [e[3], e[7], e[11], e[15]];
    const area: [number, number, number, number] = [1, 1, 0, 0];
    for (let side = 0; side < 8; side += 1) {
      corner.set(
        (side & 1 ? box.max : box.min).x,
        (side & 2 ? box.max : box.min).y,
        (side & 4 ? box.max : box.min).z,
      );
      // Beside the eye or behind it: it can be anywhere.
      if (byX * corner.x + byY * corner.y + byZ * corner.z + always <= 0) return [0, 0, 1, 1];
      corner.applyMatrix4(toScreen);
      const [across, up] = [(corner.x + 1) / 2, (corner.y + 1) / 2];
      area[0] = Math.min(area[0], across);
      area[1] = Math.min(area[1], up);
      area[2] = Math.max(area[2], across);
      area[3] = Math.max(area[3], up);
    }
    return area;
  }

  /** From the farthest to the nearest. */
  function lookThrough(eye: Camera): Seen[] {
    eye.updateMatrixWorld();
    view.multiplyMatrices(eye.projectionMatrix, eye.matrixWorldInverse);
    frustum.setFromProjectionMatrix(view, eye.coordinateSystem, eye.reversedDepth);
    const seen: Seen[] = [];
    pieces.forEach((_, number) => {
      sphere.center.fromArray(spheres, 4 * number);
      sphere.radius = spheres[4 * number + 3] ?? 0;
      if (!frustum.intersectsSphere(sphere)) return;
      const distance = -corner.copy(sphere.center).applyMatrix4(eye.matrixWorldInverse).z;
      seen.push({ number, distance, area: areaOf(number), layer: 0 });
    });
    return seen.sort((one, other) => other.distance - one.distance);
  }

  /** The buffer has room for all pieces, so that turning the view needs no new one. */
  function makeRoom(count: number) {
    if (buffer.count >= count) return;
    // This frees the buffer only; the geometry belongs to whoever gave it. Its own `dispose` does the
    // same, but fails with a part of a buffer.
    for (const run of runs) run.dispatchEvent({ type: 'dispose' });
    group.clear();
    runs.length = 0;
    buffer = new InstancedInterleavedBuffer(
      new Float32Array(STRIDE * Math.ceil(count * 1.5)),
      STRIDE,
    );
    buffer.setUsage(DynamicDrawUsage);
  }

  /** `first` and `count` say which part of the buffer it draws. */
  function show(number: number, geometry: BufferGeometry, first: number, count: number) {
    let run = runs[number];
    if (!run) {
      run = new InstancedMesh(NOTHING, material, 0);
      run.frustumCulled = false;
      // Three.js would measure all of them to know which to draw first.
      run.boundingSphere = new Sphere();
      run.renderOrder = number;
      run.layers.set(GLASS_LAYER);
      runs[number] = run;
      group.add(run);
    }
    run.geometry = geometry;
    run.count = count;
    run.visible = true;
    const known = run.instanceMatrix as unknown as Partial<InterleavedBufferAttribute>;
    if (known.data === buffer && known.offset === STRIDE * first) return;
    // To Three.js both are buffers of their own, but it draws from a part of one just as well.
    const part = (size: number, offset: number) =>
      new InterleavedBufferAttribute(
        ...([buffer, size, STRIDE * first + offset] as const),
      ) as unknown as InstancedBufferAttribute;
    run.instanceMatrix = part(16, 0);
    run.instanceColor = part(1, 16);
  }

  function hideFrom(number: number) {
    for (const run of runs.slice(number)) {
      run.geometry = NOTHING;
      run.visible = false;
    }
  }

  function sync(next: readonly GlassPiece[]) {
    pieces = next;
    makeRoom(next.length);
    if (places.length < 16 * next.length) {
      places = new Float64Array(16 * buffer.count);
      spheres = new Float64Array(4 * buffer.count);
    }
    next.forEach(({ geometry, transform }, number) => {
      position.set(...transform.position);
      rotation.set(...transform.rotation);
      scale.set(...transform.scale);
      place.compose(position, rotation, scale).toArray(places, 16 * number);
      if (geometry.boundingSphere) sphere.copy(geometry.boundingSphere).applyMatrix4(place);
      sphere.center.toArray(spheres, 4 * number);
      spheres[4 * number + 3] = sphere.radius;
    });
  }

  return {
    group,
    sync,
    follow(eye) {
      if (pieces.length === 0) {
        hideFrom(0);
        return;
      }
      const seen = lookThrough(eye);
      putInLayers(seen);
      const shapes = new Map<BufferGeometry, number>();
      const shapeOf = ({ number }: Seen) => {
        const geometry = pieces[number]?.geometry ?? NOTHING;
        const known = shapes.get(geometry) ?? shapes.size;
        shapes.set(geometry, known);
        return known;
      };
      const order = seen.map((it) => ({ ...it, shape: shapeOf(it) }));
      order.sort((one, other) => one.layer - other.layer || one.shape - other.shape);
      // The graphics card knows only seven digits: measured from the eye, as in `batches.ts`.
      const { x, y, z } = group.position.setFromMatrixPosition(eye.matrixWorld);
      const beside = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, x, y, z, 0];
      const sent = buffer.array;
      let [changed, last] = [sent.length, -1];
      const write = (cell: number, value: number) => {
        if (sent[cell] === value) return;
        sent[cell] = value;
        changed = Math.min(changed, cell);
        last = Math.max(last, cell + 1);
      };
      let count = 0;
      let first = 0;
      order.forEach((it, at) => {
        const piece = pieces[it.number];
        if (!piece) return;
        for (let cell = 0; cell < 16; cell += 1) {
          const value = (places[16 * it.number + cell] ?? 0) - (beside[cell] ?? 0);
          write(STRIDE * at + cell, Math.fround(value));
        }
        write(STRIDE * at + 16, piece.paint);
        const next = order[at + 1];
        if (next && next.layer === it.layer && next.shape === it.shape) return;
        show(count, piece.geometry, first, at + 1 - first);
        count += 1;
        first = at + 1;
      });
      hideFrom(count);
      if (last < 0) return;
      buffer.addUpdateRange(changed, last - changed);
      buffer.needsUpdate = true;
    },
    keepOnly(geometries) {
      const rest = pieces.filter(({ geometry }) => geometries.has(geometry));
      if (rest.length === pieces.length) return;
      sync(rest);
      hideFrom(0);
    },
  };
}

/** `seen` begins with the farthest. Two that share a cell of the screen lie behind each other. */
function putInLayers(seen: Seen[]) {
  let cells = MOST_CELLS;
  const spanOf = (from: number, to: number): [number, number] => [
    Math.max(0, Math.floor(from * cells)),
    Math.min(cells - 1, Math.floor(to * cells)),
  ];
  const visits = () =>
    seen.reduce((sum, { area: [left, bottom, right, top] }) => {
      const [[a, b], [c, d]] = [spanOf(left, right), spanOf(bottom, top)];
      return sum + Math.max(0, b - a + 1) * Math.max(0, d - c + 1);
    }, 0);
  while (cells > LEAST_CELLS && visits() > MOST_VISITS) cells /= 2;
  /** How many layers there are in each cell already. */
  const heights = new Uint32Array(cells * cells);
  for (const it of seen) {
    const [left, bottom, right, top] = it.area;
    const [[a, b], [c, d]] = [spanOf(left, right), spanOf(bottom, top)];
    let height = 0;
    for (let row = c; row <= d; row += 1) {
      for (let cell = row * cells + a; cell <= row * cells + b; cell += 1) {
        height = Math.max(height, heights[cell] ?? 0);
      }
    }
    it.layer = height;
    for (let row = c; row <= d; row += 1)
      heights.fill(height + 1, row * cells + a, row * cells + b + 1);
  }
}
