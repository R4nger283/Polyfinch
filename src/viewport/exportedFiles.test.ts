import { readFileSync } from 'node:fs';
import { Box3, BufferGeometry, Matrix3, Mesh, Vector3, type Object3D } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { OBJLoader } from 'three/addons/loaders/OBJLoader.js';
import { PLYLoader } from 'three/addons/loaders/PLYLoader.js';
import { STLLoader } from 'three/addons/loaders/STLLoader.js';
import { beforeAll, describe, expect, it } from 'vitest';
import {
  convertFile,
  fileFormats,
  initSync,
  readFile,
  Session,
} from '../../crates/core-wasm/pkg/polyfinch_core.js';
import type { Command, HistoryInfo, ObjectInfo, Shape } from '../session';
import type { ExportMeasures } from '../session/generated/ExportMeasures';
import type { ExportOptions } from '../session/generated/ExportOptions';
import type { FormatInfo } from '../session/generated/FormatInfo';
import type { ObjectUpdate } from '../session/generated/ObjectUpdate';
import { updated } from '../session/listing';

// Can other programs read what the core writes? Here the loaders of three.js answer, which share
// no code with it. These tests run the real WASM: build it first (`npm run wasm:dev`).
const wasmFile = new URL('../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);

beforeAll(() => {
  initSync({ module: readFileSync(wasmFile) });
});

const known = new WeakMap<Session, readonly ObjectInfo[]>();
function objectsOf(session: Session): readonly ObjectInfo[] {
  const update = JSON.parse(session.objectUpdate()) as ObjectUpdate;
  const objects = updated(known.get(session) ?? [], update);
  known.set(session, objects);
  return objects;
}
const run = (session: Session, command: Command) => session.execute(JSON.stringify(command));

function emptySession(): Session {
  const session = new Session();
  const objects = objectsOf(session).map(({ id }) => id);
  run(session, { name: 'object.delete', params: { objects } });
  return session;
}

/**
 * A flag, different along every axis: the pole stands on the origin, the cloth points right and
 * bends inwards, and a nose at the top looks to the front (-Y in the core).
 */
const flag: Command = {
  name: 'object.import',
  params: {
    meshes: [
      {
        points: [
          [0, 0, 0],
          [0, 0, 3],
          [1.5, 0, 3],
          [1.5, 0, 2],
          [0.25, 0, 2],
          [0, -0.5, 3],
        ],
        faces: [
          [0, 4, 3, 2, 1],
          [0, 1, 5],
        ],
      },
    ],
    objects: [0, 10].map((x) => ({
      name: 'Bayrak',
      mesh: 0,
      transform: { position: [x, 0, 0], rotation: [0, 0, 0, 1], scale: [1, 1, 1] },
    })),
  },
};

const shapes: Shape[] = [
  { kind: 'cube', size: 0.2 },
  { kind: 'plane', size: 2, segments: 3 },
  { kind: 'sphere', radius: 0.5, segments: 16, rings: 8 },
  { kind: 'icosphere', radius: 0.5, subdivisions: 3 },
  { kind: 'cylinder', radius: 0.5, height: 2, segments: 32 },
  { kind: 'cone', radius: 0.5, height: 2, segments: 32 },
  { kind: 'torus', radius: 0.5, tubeRadius: 0.1, segments: 24, tubeSegments: 8 },
];

function write(session: Session, options: ExportOptions): ArrayBuffer {
  const bytes = convertFile(session.snapshot(), JSON.stringify(options));
  return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
}

function meshesIn(root: Object3D): Mesh<BufferGeometry>[] {
  root.updateMatrixWorld(true);
  const found: Mesh<BufferGeometry>[] = [];
  root.traverse((child) => {
    if (child instanceof Mesh) found.push(child as Mesh<BufferGeometry>);
  });
  return found;
}

const readGltf = async (session: Session, options: Partial<ExportOptions> = {}) =>
  meshesIn(
    (await new GLTFLoader().parseAsync(write(session, { format: 'gltf', ...options }), '')).scene,
  );

const readObj = (session: Session, options: Partial<ExportOptions> = {}) =>
  meshesIn(
    new OBJLoader().parse(new TextDecoder().decode(write(session, { format: 'obj', ...options }))),
  );

const readStl = (session: Session, options: Partial<ExportOptions> = {}) =>
  meshesIn(new Mesh(new STLLoader().parse(write(session, { format: 'stl', ...options }))));

/** The file has no directions; here they follow from the corners. */
function readPly(session: Session) {
  const geometry = new PLYLoader().parse(write(session, { format: 'ply' })).toNonIndexed();
  geometry.computeVertexNormals();
  return meshesIn(new Mesh(geometry));
}

/** The corners of every triangle in the world, with their stored normals. */
function trianglesOf(meshes: Mesh<BufferGeometry>[]) {
  return meshes.flatMap((mesh) => {
    const flat = mesh.geometry.index ? mesh.geometry.toNonIndexed() : mesh.geometry;
    // As the graphics card does it: a stretched object tilts its normals the other way.
    const turn = new Matrix3().getNormalMatrix(mesh.matrixWorld);
    const read = (name: string, corner: number) =>
      new Vector3().fromBufferAttribute(flat.getAttribute(name), corner);
    return Array.from({ length: flat.getAttribute('position').count / 3 }, (_, triangle) =>
      [0, 1, 2].map((corner) => ({
        point: read('position', triangle * 3 + corner).applyMatrix4(mesh.matrixWorld),
        normal: read('normal', triangle * 3 + corner).applyNormalMatrix(turn),
      })),
    );
  });
}

function boxOf(meshes: Mesh<BufferGeometry>[]) {
  const box = new Box3();
  for (const triangle of trianglesOf(meshes))
    triangle.forEach(({ point }) => box.expandByPoint(point));
  return box;
}

/** Every stored normal must fit the way in which the corners run around their triangle. */
function expectFlatFaces(meshes: Mesh<BufferGeometry>[]) {
  for (const [a, b, c] of trianglesOf(meshes)) {
    if (!a || !b || !c) throw new Error('a triangle has three corners');
    const across = c.point.clone().sub(a.point);
    const winding = b.point.clone().sub(a.point).cross(across).normalize();
    for (const { normal } of [a, b, c]) expect(normal.dot(winding)).toBeGreaterThan(0.999);
  }
}

const close = (vector: Vector3) => vector.toArray().map((value) => Number(value.toFixed(4)));

describe('three.js reads an exported', () => {
  it('glTF with names, directions and shared geometry', async () => {
    const session = emptySession();
    run(session, flag);
    const [first, second] = objectsOf(session);
    if (!first || !second) throw new Error('expected two flags');
    const names = { [first.id]: 'Bayrak', [second.id]: 'Bayrak 2' };
    const meshes = await readGltf(session, { names });
    // The loader itself turns spaces into underscores.
    expect(meshes.map(({ name }) => name)).toEqual(['Bayrak', 'Bayrak_2']);
    expect(meshes[0]?.geometry).toBe(meshes[1]?.geometry);
    expect(trianglesOf(meshes)).toHaveLength(8);
    expectFlatFaces(meshes);
    // Y is up and the nose looks to +Z.
    const box = boxOf(meshes.slice(0, 1));
    expect([close(box.min), close(box.max)]).toEqual([
      [0, 0, 0],
      [1.5, 3, 0.5],
    ]);
    expect(boxOf(meshes).max.x).toBeCloseTo(11.5);
    // The cloth, which is the first face, looks to the front.
    expect(trianglesOf(meshes)[0]?.map(({ normal }) => close(normal))).toEqual(
      Array.from({ length: 3 }, () => [0, 0, 1]),
    );
  });

  it('OBJ with names, polygons and directions', () => {
    const session = emptySession();
    run(session, flag);
    const [first] = objectsOf(session);
    if (!first) throw new Error('expected a flag');
    const meshes = readObj(session, { objects: [first.id], names: { [first.id]: 'Masa ayağı' } });
    expect(meshes.map(({ name }) => name)).toEqual(['Masa_ayağı']);
    expect(trianglesOf(meshes)).toHaveLength(4);
    const box = boxOf(meshes);
    expect([close(box.min), close(box.max)]).toEqual([
      [0, 0, 0],
      [1.5, 3, 0.5],
    ]);
  });

  it('STL in millimetres with Z up', () => {
    const session = emptySession();
    run(session, flag);
    const meshes = readStl(session);
    expect(trianglesOf(meshes)).toHaveLength(8);
    expectFlatFaces(meshes);
    const box = boxOf(meshes);
    expect([close(box.min), close(box.max)]).toEqual([
      [0, -500, 0],
      [11500, 0, 3000],
    ]);
  });

  it.each(shapes)(
    '$kind with the measures and triangles that the core announced',
    async (shape) => {
      const session = emptySession();
      run(session, { name: 'object.add', params: { shape, position: [1, 2, 3] } });
      const objects = objectsOf(session).map(({ id }) => id);
      // Turned and stretched, so that rotation and scale have to arrive as well.
      const pivot: [number, number, number] = [1, 2, 3];
      run(session, {
        name: 'object.rotate',
        params: { objects, axis: [1, 2, 3], angle: 0.7, pivot },
      });
      run(session, { name: 'object.resize', params: { objects, factor: [2, 1, 0.5], pivot } });
      const measures = JSON.parse(session.exportMeasures('null')) as ExportMeasures;
      const { width, depth, height } = measures;

      for (const [meshes, size] of [
        [await readGltf(session), [width, height, depth]],
        [readObj(session), [width, height, depth]],
        [readStl(session, { unit: 'metre' }), [width, depth, height]],
        [readPly(session), [width, depth, height]],
      ] as const) {
        expect(trianglesOf(meshes)).toHaveLength(measures.triangleCount);
        const actual = boxOf(meshes).getSize(new Vector3()).toArray();
        actual.forEach((side, axis) => expect(side).toBeCloseTo(size[axis] ?? NaN, 4));
      }
      expectFlatFaces(await readGltf(session));
      expectFlatFaces(readStl(session));
    },
  );
});

describe('an import', () => {
  it('is one step, and its geometry does not cross with every change', () => {
    const source = emptySession();
    run(source, flag);
    const bytes = new Uint8Array(write(source, { format: 'gltf' }));

    const session = emptySession();
    const options = JSON.stringify({ format: 'gltf', name: 'kite' });
    const answer = session.addParcel(readFile(bytes, options, () => undefined));
    expect(answer).not.toContain('"points":');
    expect(JSON.parse(answer)).toMatchObject({
      change: { kind: 'execute', command: { name: 'object.import', params: { meshes: [] } } },
      warnings: [],
    });
    const [first, second] = objectsOf(session);
    expect(first).toMatchObject({
      name: { custom: expect.stringMatching(/^Object \d+$/) as string },
      selected: true,
    });
    expect(first?.meshId).toBe(second?.meshId);

    const history = JSON.parse(session.history()) as HistoryInfo;
    expect([history.undo?.name, history.adjustable]).toEqual(['object.import', null]);
    expect(session.undo()).not.toContain('"points":');
    expect(objectsOf(session)).toEqual([]);
    expect(session.redo()).not.toContain('"points":');
    expect(objectsOf(session)).toHaveLength(2);
  });

  it('refuses what is no model and says which formats there are', () => {
    const formats = JSON.parse(fileFormats()) as FormatInfo[];
    const readable = formats.filter(({ canImport }) => canImport);
    expect(readable.map(({ id }) => id)).toEqual(['gltf', 'obj', 'stl', 'ply', 'svg']);
    for (const { id } of readable) {
      const file = new Uint8Array([1, 2, 3]);
      const read = () => readFile(file, JSON.stringify({ format: id }), () => undefined);
      expect(read).toThrow(
        expect.objectContaining({
          messageKey: expect.stringMatching(/^error\.import\./) as string,
        }),
      );
    }
  });
});
