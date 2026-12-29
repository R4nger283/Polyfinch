import {
  Box3,
  BufferGeometry,
  InstancedMesh,
  Matrix4,
  MeshBasicMaterial,
  PerspectiveCamera,
  Sphere,
  Vector3,
} from 'three';
import { describe, expect, it, vi } from 'vitest';

import { createGlass, type GlassPiece } from './glass';
import { GLASS_LAYER, SURFACE_LAYER } from './layers';

function ball(): BufferGeometry {
  const geometry = new BufferGeometry();
  geometry.boundingBox = new Box3(new Vector3(-0.5, -0.5, -0.5), new Vector3(0.5, 0.5, 0.5));
  geometry.boundingSphere = geometry.boundingBox.getBoundingSphere(new Sphere());
  return geometry;
}
const [round, other] = [ball(), ball()];

const at = (place: [number, number, number], change: Partial<GlassPiece> = {}): GlassPiece => ({
  ...{ geometry: round, paint: 0 },
  transform: { position: place, rotation: [0, 0, 0, 1], scale: [1, 1, 1] },
  ...change,
});

/** Ten metres in front of the origin, looking along -Z; four metres to each side are seen there. */
function eye(x = 0) {
  const camera = new PerspectiveCamera(45, 1, 0.1, 100);
  camera.position.set(x, 0, 10);
  return camera;
}

function setUp(pieces: readonly GlassPiece[]) {
  const material = new MeshBasicMaterial();
  const glass = createGlass(material);
  glass.sync(pieces);
  glass.follow(eye());
  /** What is drawn, one after the other. */
  const drawn = () =>
    (glass.group.children as InstancedMesh[])
      .filter(({ visible }) => visible)
      .sort((one, next) => one.renderOrder - next.renderOrder);
  const placesOf = (run: InstancedMesh) =>
    Array.from({ length: run.count }, (_, number) => {
      const matrix = new Matrix4();
      const cells = Array.from({ length: 16 }, (_cell, cell) =>
        run.instanceMatrix.getComponent(number, cell),
      );
      matrix.fromArray(cells);
      return new Vector3().setFromMatrixPosition(matrix).add(glass.group.position).toArray();
    });
  return { glass, material, drawn, places: () => drawn().map(placesOf) };
}

describe('createGlass', () => {
  it('draws at once what lies beside each other', () => {
    const { material, drawn, places } = setUp([at([-2, 0, 0]), at([0, 0, 0]), at([2, 0, 0])]);
    expect(places()).toEqual([
      [
        [-2, 0, 0],
        [0, 0, 0],
        [2, 0, 0],
      ],
    ]);
    const [run] = drawn();
    expect(run).toMatchObject({ geometry: round, material, frustumCulled: false });
    const isOn = (layer: number) => run?.layers.isEnabled(layer);
    expect([isOn(GLASS_LAYER), isOn(SURFACE_LAYER)]).toEqual([true, false]);
  });

  it('draws what lies behind first, also if the list begins with what is in front', () => {
    const { glass, places } = setUp([
      at([0, 0, 2]),
      at([0.25, 0, 0]),
      at([0, 0, -3]),
      at([3, 0, 0]),
    ]);
    // The last one touches nobody, so it waits for nobody.
    expect(places()).toEqual([
      [
        [0, 0, -3],
        [3, 0, 0],
      ],
      [[0.25, 0, 0]],
      [[0, 0, 2]],
    ]);
    const back = eye();
    back.position.z = -10;
    back.lookAt(0, 0, 0);
    glass.follow(back);
    expect(places()).toEqual([
      [
        [0, 0, 2],
        [3, 0, 0],
      ],
      [[0.25, 0, 0]],
      [[0, 0, -3]],
    ]);
  });

  it('draws other shapes between them where they lie between them', () => {
    const box = { geometry: other };
    const { drawn } = setUp([
      at([0, 0, 0]),
      at([0, 0, -2], box),
      at([0, 0, -4]),
      at([3, 0, 0], box),
    ]);
    const isRound = drawn().map(({ geometry, count }) => [geometry === round, count]);
    expect(isRound).toEqual([
      [true, 1],
      [false, 1],
      [false, 1],
      [true, 1],
    ]);
  });

  it('needs few drawings for hundreds in rows', () => {
    const rows = Array.from({ length: 500 }, (_, number): GlassPiece => {
      const [column, row] = [number % 25, Math.floor(number / 25)];
      const position: [number, number, number] = [column * 0.3 - 3.6, row * 0.3 - 3, 0];
      const transform = { position, rotation: [0, 0, 0, 1], scale: [0.2, 0.2, 0.2] };
      return { ...at(position), transform: transform as GlassPiece['transform'] };
    });
    const { drawn } = setUp(rows);
    expect(drawn().reduce((sum, { count }) => sum + count, 0)).toBe(500);
    expect(drawn().length).toBeLessThanOrEqual(8);
  });

  it('takes one that is around the eye as lying before all others', () => {
    const around = at([0, 0, 9], {
      transform: { position: [0, 0, 9], rotation: [0, 0, 0, 1], scale: [6, 6, 6] },
    });
    const { places } = setUp([around, at([-3, 0, 0]), at([3, 0, 0])]);
    expect(places()).toEqual([
      [
        [-3, 0, 0],
        [3, 0, 0],
      ],
      [[0, 0, 9]],
    ]);
  });

  it('gives each its own colours and leaves out what the eye cannot see', () => {
    const { glass, drawn, places } = setUp([
      ...[at([50, 0, 0], { paint: 4 }), at([-1, 0, 0], { paint: 5 }), at([1, 0, 0], { paint: 6 })],
    ]);
    const colors = () =>
      drawn().map(({ count, instanceColor }) =>
        Array.from({ length: count }, (_, number) => instanceColor?.getX(number)),
      );
    expect(colors()).toEqual([[5, 6]]);
    glass.follow(eye(50));
    expect([colors(), places()]).toEqual([[[4]], [[[50, 0, 0]]]]);
    glass.follow(eye(-50));
    expect(drawn()).toEqual([]);
  });

  it('sends only what is new, and nothing for the same view', () => {
    const pieces = [at([-1, 0, 0]), at([1, 0, 0]), at([2.5, 0, 0])];
    const { glass, drawn } = setUp(pieces);
    const bufferOf = () => {
      const [run] = drawn();
      return (
        run?.instanceMatrix as unknown as { data: { version: number; updateRanges: unknown[] } }
      ).data;
    };
    const buffer = bufferOf();
    buffer.updateRanges.length = 0;
    const { version } = buffer;
    glass.follow(eye());
    expect(buffer.version).toBe(version);
    glass.sync(pieces.map((piece, number) => (number === 1 ? at([1, 0.5, 0]) : piece)));
    glass.follow(eye());
    expect(bufferOf()).toBe(buffer);
    // The height is in the last column of the second matrix.
    expect(buffer.updateRanges).toEqual([{ start: 17 + 13, count: 1 }]);
  });

  it('frees its buffer when it needs a larger one, and forgets shapes that are gone', () => {
    const { glass, drawn } = setUp([at([-1, 0, 0]), at([1, 0, 0], { geometry: other })]);
    const freed = vi.fn();
    for (const run of drawn()) run.addEventListener('dispose', freed);
    glass.sync([-3, -2, -1, 0, 1, 2, 3].map((x) => at([x, 0, 0])));
    expect(freed).toHaveBeenCalledTimes(2);
    glass.follow(eye());
    expect(drawn().reduce((sum, { count }) => sum + count, 0)).toBe(7);
    glass.keepOnly(new Set([other]));
    glass.follow(eye());
    expect(drawn()).toEqual([]);
    const held = (glass.group.children as InstancedMesh[]).map(({ geometry }) => geometry);
    expect(held).not.toContain(round);
  });
});
