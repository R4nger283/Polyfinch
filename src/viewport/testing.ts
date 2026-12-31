import type { BufferGeometry, GLBufferAttribute } from 'three';

import type { EditInfo, ObjectInfo } from '../session';
import type { GraphicsMemory } from './shapes';

/** The part of WebGL that keeps the shapes, and a way to look into it. */
export function graphicsMemory() {
  const names = {
    ...{ COPY_WRITE_BUFFER: 1, ELEMENT_ARRAY_BUFFER: 2, VERTEX_ARRAY_BINDING: 3 },
    ...{ STATIC_DRAW: 4, FLOAT: 5, UNSIGNED_INT: 6, UNSIGNED_BYTE: 7 },
  };
  const forIndices = names.ELEMENT_ARRAY_BUFFER;
  const buffers = new Map<WebGLBuffer, ArrayBuffer>();
  const bound = new Map<number, WebGLBuffer | null>();
  /** Where each buffer was bound first: WebGL draws with no others as indices. */
  const firstPlaces = new Map<WebGLBuffer, number>();
  /** That of Three.js, which remembers what is bound there. */
  const inUse = {};
  let vertexArray: object | null = inUse;
  const memory = {
    /** How many numbers have been written. */
    sent: 0,
    buffers,
    gl: {
      ...names,
      createBuffer: () => ({}) as WebGLBuffer,
      getParameter: () => vertexArray,
      bindVertexArray(array: object | null) {
        vertexArray = array;
      },
      bindBuffer(place: number, buffer: WebGLBuffer | null) {
        if (place === forIndices && vertexArray) throw new Error('Three.js draws with this one');
        bound.set(place, buffer);
        if (buffer && !firstPlaces.has(buffer)) firstPlaces.set(buffer, place);
      },
      bufferData(place: number, bytes: number) {
        const buffer = bound.get(place);
        if (buffer) buffers.set(buffer, new ArrayBuffer(bytes));
      },
      bufferSubData(
        place: number,
        at: number,
        numbers: Float32Array | Uint32Array | Uint8Array,
        from: number,
        count: number,
      ) {
        const buffer = buffers.get(bound.get(place) ?? {});
        if (!buffer) throw new Error('no buffer to write to');
        const Numbers = [Float32Array, Uint32Array].find((it) => numbers instanceof it);
        new (Numbers ?? Uint8Array)(buffer, at, count).set(numbers.subarray(from, from + count));
        memory.sent += count;
      },
      deleteBuffer(buffer: WebGLBuffer | null) {
        if (buffer) buffers.delete(buffer);
      },
    } as unknown as GraphicsMemory,
    read(attribute: unknown): number[] {
      const { buffer, type } = attribute as GLBufferAttribute;
      const bytes = buffers.get(buffer);
      if (!bytes) throw new Error('the buffer is gone');
      if (type === memory.gl.UNSIGNED_BYTE) return [...new Uint8Array(bytes)];
      return [...(type === memory.gl.FLOAT ? new Float32Array(bytes) : new Uint32Array(bytes))];
    },
    /** Everything that a geometry draws with, by name. */
    readAll({ attributes, index }: BufferGeometry): Record<string, number[]> {
      if (vertexArray !== inUse) throw new Error('Three.js would draw with another vertex array');
      const all = Object.entries({ ...attributes, index });
      return Object.fromEntries(
        all.map(([name, own]) => {
          const place = firstPlaces.get((own as unknown as GLBufferAttribute).buffer);
          if ((place === forIndices) !== (name === 'index')) throw new Error(`nothing is drawn`);
          return [name, memory.read(own)];
        }),
      );
    },
  };
  return memory;
}

/** An object for unit tests. Its mesh has the id of the object plus 100, unless told otherwise. */
export const objectInfo = (id: number, change: Partial<ObjectInfo> = {}): ObjectInfo => ({
  id,
  name: { key: 'shape.cube', custom: null, number: 1 },
  meshId: id + 100,
  shapeId: change.meshId ?? id + 100,
  sourceId: id + 100,
  sourceMin: [0, 0, 0],
  sourceMax: [1, 1, 0],
  modifiers: [],
  materials: [],
  ...{ hole: false, role: 'solid', uncut: null },
  transform: { position: [0, 0, 0], rotation: [0, 0, 0, 1], scale: [1, 1, 1] },
  degrees: [0, 0, 0],
  ...{ visible: true, seen: change.visible ?? true },
  selected: false,
  group: null,
  follows: null,
  pointCount: 3,
  faceCount: 1,
  triangleCount: 1,
  size: [1, 1, 0],
  localMin: [0, 0, 0],
  localMax: [1, 1, 0],
  boundsMin: [0, 0, 0],
  boundsMax: [1, 1, 0],
  ...change,
});

/** One face of object 1 is selected, the top of a cube of one metre. */
export const editInfo = (change: Partial<EditInfo> = {}): EditInfo => ({
  ...{ object: 1, kind: 'faces', selected: 1, selectedPoints: 4, selectedFaces: 1 },
  ...{ points: 8, edges: 12, faces: 6, openEdges: 0, sharpEdges: 0, seamEdges: 0 },
  laid: null,
  middle: [0, 0, 1],
  boundsMin: [-0.5, -0.5, 1],
  boundsMax: [0.5, 0.5, 1],
  direction: [0, 0, 1],
  mirror: false,
  materials: [null],
  ...change,
});
