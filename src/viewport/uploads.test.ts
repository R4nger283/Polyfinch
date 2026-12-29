import { readFileSync } from 'node:fs';
import {
  Color,
  GLBufferAttribute,
  MeshBasicMaterial,
  PerspectiveCamera,
  type BufferAttribute,
  type BufferGeometry,
  type Mesh,
  type Object3D,
  type Scene,
  type TypedArray,
} from 'three';
import { beforeAll, describe, expect, it } from 'vitest';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type Command, type CoreSession, type MeshId } from '../session';
import { createElementOverlay } from './elements';
import { createSceneMirror } from './mirror';
import { createPaints } from './paints';
import { graphicsMemory } from './testing';
import type { ViewportTheme } from './theme';

beforeAll(() => {
  const file = new URL('../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);
  initSync({ module: readFileSync(file) });
});

/** Takes what Three.js would send, in the same way, and counts it. */
function graphicsCard() {
  const has = new Map<BufferAttribute, { numbers: TypedArray; version: number }>();
  const memory = graphicsMemory();
  const card = {
    memory,
    sent: 0,
    take(attribute: BufferAttribute | GLBufferAttribute): Iterable<number> {
      if (attribute instanceof GLBufferAttribute) return memory.read(attribute);
      const known = has.get(attribute);
      if (!known) {
        const numbers = attribute.array.slice() as TypedArray;
        has.set(attribute, { numbers, version: attribute.version });
        card.sent += numbers.length;
        attribute.onUploadCallback();
        return numbers;
      }
      if (known.version < attribute.version) {
        expect(attribute.array.byteLength).toBe(known.numbers.byteLength);
        const ranges = attribute.updateRanges;
        const all = [{ start: 0, count: attribute.array.length }];
        for (const { start, count } of ranges.length > 0 ? ranges : all) {
          known.numbers.set(attribute.array.subarray(start, start + count), start);
          card.sent += count;
        }
        attribute.clearUpdateRanges();
        known.version = attribute.version;
        attribute.onUploadCallback();
      }
      return known.numbers;
    },
    /** Every shape with the numbers of all its attributes. */
    draw(root: Object3D) {
      const shapes: { name: string; order: number; numbers: Record<string, number[]> }[] = [];
      root.traverse((shape) => {
        const { geometry } = shape as Partial<Mesh<BufferGeometry>>;
        if (!geometry) return;
        const { attributes: own, index } = geometry;
        const attributes = index ? { ...own, index } : own;
        const numbers = Object.entries(attributes).map(([name, attribute]) => [
          name,
          [...card.take(attribute as BufferAttribute)],
        ]);
        shapes.push({
          name: shape.name,
          order: shape.renderOrder,
          numbers: Object.fromEntries(numbers) as Record<string, number[]>,
        });
      });
      return shapes;
    },
  };
  return card;
}

const theme = new Proxy({}, { get: () => new Color() }) as ViewportTheme;

/** The parts of the 3D view that follow the session. */
function view() {
  const material = () => new MeshBasicMaterial();
  const card = graphicsCard();
  const materials = {
    ...{ surface: material(), edges: material(), result: material(), resultEdges: material() },
    ...{ batchSurface: material(), batchEdges: material(), clear: material() },
    ...{ cage: material(), tool: material() },
  };
  const mirror = createSceneMirror(materials, createPaints(), card.memory.gl);
  const overlay = createElementOverlay(theme);
  return {
    card,
    overlay,
    draw(session: CoreSession, changed: ReadonlySet<MeshId>) {
      const edited = session.editInfo();
      mirror.sync(session, changed, { withEdges: true, edited: edited?.object });
      const object = session.objects().find(({ id }) => id === edited?.object);
      overlay.sync(session, object ?? null, edited);
      let scene: Object3D | null = null;
      const renderer = {
        autoClear: true,
        render: (it: Scene) => (scene = it),
      } as unknown as Parameters<typeof overlay.draw>[0];
      const how = { through: false, isCage: false };
      overlay.draw(renderer, new PerspectiveCamera(), { width: 800, height: 600 }, 1, how);
      return [card.draw(mirror.group), scene ? card.draw(scene) : []];
    },
  };
}

async function start(kind: 'points' | 'edges' | 'faces', steps: Command[]) {
  const session = await createSession();
  const objects = session.objects().map(({ id }) => id);
  const shape = { kind: 'sphere', radius: 1, segments: 24, rings: 12 } as const;
  session.execute({ name: 'object.delete', params: { objects } });
  session.execute({ name: 'object.add', params: { shape, position: [0, 0, 0] } });
  const [object] = session.objects();
  if (!object) throw new Error('expected an object');
  session.execute({ name: 'edit.start', params: { object: object.id, kind } });
  for (const step of steps) session.execute(step);
  return { session, object };
}

describe('what the graphics card has while something is dragged', () => {
  const hole: Command[] = [
    { name: 'edit.select', params: { elements: { faces: [40] } } },
    { name: 'mesh.delete', params: {} },
  ];
  it.each([
    ['one face', 'faces', [{ name: 'edit.select', params: { elements: { faces: [100] } } }]],
    [
      'a point beside a hole',
      'points',
      [...hole, { name: 'edit.select', params: { elements: { points: [41, 42] } } }],
    ],
    [
      'edges with mirror editing',
      'edges',
      [
        { name: 'edit.setMirror', params: { on: true } },
        { name: 'edit.select', params: { elements: { edges: [[30, 31]] } } },
      ],
    ],
  ] as [string, 'points' | 'edges' | 'faces', Command[]][])(
    'is what a new view would send: %s',
    async (_, kind, steps) => {
      const { session, object } = await start(kind, steps);
      const following = view();
      following.draw(session, new Set());
      const { card } = following;
      const forget = () => {
        const sent = card.sent + card.memory.sent;
        card.sent = card.memory.sent = 0;
        return sent;
      };
      const everything = forget();
      const changed = new Set<MeshId>();
      session.subscribe(({ changedMeshes }) => {
        changedMeshes.forEach((id) => changed.add(id));
      });
      const compare = () => {
        const shown = following.draw(session, new Set(changed));
        changed.clear();
        expect(shown).toEqual(view().draw(session, new Set()));
      };
      for (const step of [1, 2, 3]) {
        forget();
        const offset: [number, number, number] = [0.05 * step, 0.02, 0.1 * step];
        session.preview({ name: 'mesh.move', params: { offset } });
        compare();
        expect(forget()).toBeLessThan(everything / 3);
      }
      session.commit();
      compare();
      // Another surface under the same lines, other faces, and everything back again.
      const objects = [object.id];
      session.execute({ name: 'object.setSmooth', params: { objects, smooth: true } });
      compare();
      session.execute({ name: 'mesh.move', params: { offset: [0, 0.1, 0] } });
      compare();
      session.execute({ name: 'edit.selectKind', params: { kind: 'faces' } });
      session.execute({ name: 'edit.select', params: { elements: { faces: [5, 6] } } });
      compare();
      session.execute({ name: 'mesh.delete', params: {} });
      compare();
      while (session.undo()) compare();
    },
  );
});
