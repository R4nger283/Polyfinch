import { readFileSync } from 'node:fs';
import { Color } from 'three';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type CoreSession, type Soft } from '../session';
import { DEFAULT_CAMERA, project, viewFrom } from './camera';
import type { ViewportTheme } from './theme';
import { createTransformer, type Transformer } from './transformer';
import type { CameraState, DragInfo, DragTool } from './types';
import { typeInto } from './typing';
import type { Vec3 } from './vectors';

it('builds a number from single keys', () => {
  const typed = (...keys: string[]) => keys.reduce((text, key) => typeInto(text, key), '');
  expect(typed('1', ',', '5')).toBe('1,5');
  expect(typed('.', '5', '.', ',')).toBe('0.5');
  expect(typed('2', '-')).toBe('-2');
  expect(typed('2', '-', '-')).toBe('2');
  expect(typed('2', 'a', 'Backspace', 'Backspace')).toBe('');
});

it('takes the unit of a length after its number', () => {
  const typed = (keys: string) =>
    keys.split('').reduce((text, key) => typeInto(text, key === '<' ? 'Backspace' : key, true), '');
  expect(typed('30 cm')).toBe('30 cm');
  expect(typed('2,5MM')).toBe('2,5 mm');
  expect(typed('cm30')).toBe('30');
  expect(typed('30cm5,')).toBe('30 cm');
  expect(typed('30cm-')).toBe('-30 cm');
  expect(typed('30cmm<')).toBe('30 c');
  expect(typed('30cm<<')).toBe('30');
  expect(typed('30cm<<<')).toBe('3');
});

// These drags run the real WASM: build it first (`npm run wasm:dev`).
const wasmFile = new URL('../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);
const size = { width: 800, height: 600 };
const keys = { shiftKey: false, ctrlKey: false };
const theme = new Proxy({}, { get: () => new Color() }) as ViewportTheme;

let session: CoreSession;
let camera: CameraState;
let transformer: Transformer;
/** What is shown beside the pointer. */
let shown: DragInfo | null;
let reaches: number[];

beforeAll(() => {
  initSync({ module: readFileSync(wasmFile) });
});
/** With the starting cube: 1 m, standing on the ground in the middle. */
beforeEach(async () => {
  session = await createSession();
  camera = DEFAULT_CAMERA;
  shown = null;
  reaches = [];
  transformer = createTransformer({
    ...{ session, theme, size, camera: () => camera, isThrough: () => false },
    requestDraw: () => undefined,
    onDrag: (info) => {
      shown = info;
    },
    onProblem: (error) => {
      throw error;
    },
    onReach: ({ radius }) => reaches.push(radius),
  });
});

const first = () => {
  const [object] = session.objects();
  if (!object) throw new Error('no object');
  return object;
};
const at = (point: Vec3) => {
  const place = project(camera, size, point);
  if (!place) throw new Error('behind the eye');
  return { x: place.x, y: place.y };
};
const addCube = (side: number, position: Vec3) =>
  session.execute({
    name: 'object.add',
    params: { shape: { kind: 'cube', size: side }, position },
  });

/** Takes something at a point of the model; `to` goes on to another one. */
function take(tool: DragTool, grabbed: Vec3) {
  transformer.setTool(tool);
  transformer.follow();
  const drag = transformer.start({ tool, axis: null }, at(grabbed), grabbed);
  if (!drag) throw new Error('nothing to drag');
  return {
    ...drag,
    to: (point: Vec3) => {
      drag.move(at(point), keys);
    },
  };
}

function editTop() {
  session.execute({ name: 'edit.start', params: { object: first().id, kind: 'faces' } });
  const top = [0, 1, 2, 3, 4, 5].find((face) => {
    session.execute({ name: 'edit.select', params: { elements: { faces: [face] } } });
    return session.editInfo()?.middle?.[2] === 1;
  });
  expect(top).toBeDefined();
}

describe('typing while dragging', () => {
  /** One key after the other, as the canvas gets them. */
  const type = (drag: ReturnType<typeof take>, text: string) => {
    for (const key of text) {
      const event = { code: `Key${key.toUpperCase()}`, key, ctrlKey: false };
      drag.press?.(event as KeyboardEvent);
    }
  };

  it('understands the unit beside the number', () => {
    session.execute({ name: 'selection.set', params: { objects: [first().id] } });
    const resize = take('resize', [0.5, -0.5, 1]);
    resize.to([0.6, -0.5, 1.1]);
    type(resize, '56 cm');
    expect(shown).toMatchObject({ kind: 'resize', typed: '56 cm' });
    resize.finish(keys);
    expect(first().size[2]).toBeCloseTo(0.56, 5);

    const move = take('move', [0.2, 0, 0.2]);
    move.to([0.4, 0, 0.2]);
    type(move, '30mm');
    move.finish(keys);
    expect(first().transform.position[0]).toBeCloseTo(0.03, 5);
  });

  it('understands it for a part that is torn off, too', () => {
    editTop();
    session.execute({ name: 'edit.selectKind', params: { kind: 'points' } });
    session.execute({ name: 'edit.selectBy', params: { by: 'nothing' } });
    const corner = [0, 1, 2, 3, 4, 5, 6, 7].find((point) => {
      session.execute({ name: 'edit.select', params: { elements: { points: [point] } } });
      const [x, y, z] = session.editInfo()?.middle ?? [];
      return x === 0.5 && y === -0.5 && z === 1;
    });
    expect(corner).toBeDefined();
    const rip = take('rip', [0.5, -0.5, 1]);
    rip.to([0.7, -0.5, 1]);
    type(rip, '30 cm');
    expect(shown).toMatchObject({ typed: '30 cm' });
    rip.cancel();
  });

  it('knows no unit for several objects, whose number is a factor', () => {
    addCube(1, [3, 0, 0]);
    const objects = session.objects().map(({ id }) => id);
    session.execute({ name: 'selection.set', params: { objects } });
    const resize = take('resize', [0.5, -0.5, 1]);
    resize.to([0.6, -0.5, 1.1]);
    type(resize, '2 cm');
    expect(shown).toMatchObject({ kind: 'resize', typed: '2', factor: 2 });
    resize.cancel();
  });
});

describe('docking', () => {
  it('does not hold back what is pulled out where it began', () => {
    editTop();
    transformer.setSnapping(true, 'corner');
    const drag = take('extrude', [0.5, -0.5, 1]);
    for (let frame = 0; frame < 4; frame += 1) {
      drag.to([0.5, -0.5, 1.03]);
      expect(shown?.dock).toBeNull();
      expect(first().size[2]).toBeCloseTo(1.03, 5);
    }
    drag.finish(keys);
    expect(first().size[2]).toBeCloseTo(1.03, 5);
    expect(session.history().undo?.name).toBe('mesh.extrude');
  });

  it('works at the corners of the object itself, also while a soft selection waits', () => {
    // A lower and a higher part.
    addCube(1.5, [2, 0, 0]);
    const objects = session.objects().map(({ id }) => id);
    session.execute({ name: 'object.join', params: { objects, into: first().id } });
    editTop();
    transformer.setSnapping(true, 'corner');
    transformer.setSoft({ radius: 0.2 });
    const corner: Vec3 = [1.25, -0.75, 1.5];
    const pull = take('extrude', [0.1, 0.1, 1]);
    pull.to(corner);
    expect(shown).toMatchObject({ kind: 'extrude', dock: at(corner), reach: null });
    expect(session.editInfo()?.middle?.[2]).toBeCloseTo(1.5, 5);
    pull.cancel();

    // Here the higher part might come along.
    const move = take('move', [0.5, -0.5, 1]);
    move.to(corner);
    expect(shown).toMatchObject({ kind: 'move', dock: null, reach: 0.2 });
    move.cancel();
    transformer.setSoft(null);
    const exact = take('move', [0.5, -0.5, 1]);
    exact.to([1.2, -0.7, 1]);
    exact.cancel();
  });

  it('never throws anything far away', () => {
    transformer.setSnapping(true, 'face');
    const { id } = first();
    session.execute({ name: 'selection.set', params: { objects: [id] } });
    // From the front the ground is a line. Higher up its places are far behind.
    camera = { ...viewFrom(DEFAULT_CAMERA, 'front'), target: [0, 0, 0.5] };
    for (const height of [0.1, 0.3, 0.45, 0.49, 0.6]) {
      const drag = take('move', [0.1, -0.5, 0.4]);
      drag.to([0.1, -0.5, 0.4 + height]);
      expect(Math.hypot(...first().transform.position)).toBeLessThan(6);
      drag.cancel();
    }

    // A wall at the end of the world, and one within sight.
    for (const [away, isNear] of [
      [2000, false],
      [20, true],
    ] as const) {
      addCube(away / 2, [0, away, 0]);
      session.execute({ name: 'selection.set', params: { objects: [id] } });
      const drag = take('move', [0.1, -0.5, 0.4]);
      drag.to([0.1, -0.5, 1.4]);
      const [, y] = first().transform.position;
      expect(shown?.dock !== null).toBe(isNear);
      expect(y).toBeCloseTo(isNear ? (away * 3) / 4 : 0, 3);
      drag.cancel();
      session.undo();
      session.undo();
    }
  });

  it('is not held back by the surface around what is pulled out', () => {
    editTop();
    session.execute({ name: 'mesh.subdivide', params: { cuts: 1 } });
    const all = Array.from({ length: session.editInfo()?.faces ?? 0 }, (_, face) => face);
    const front = all.find((face) => {
      session.execute({ name: 'edit.select', params: { elements: { faces: [face] } } });
      const [x = 0, y = 0, z = 0] = session.editInfo()?.middle ?? [];
      return x > 0 && y < 0 && z === 1;
    });
    expect(front).toBeDefined();
    transformer.setSnapping(true, 'face');
    const drag = take('extrude', [0.25, -0.25, 1]);
    // On the screen this is in front of the other parts of the top.
    drag.to([0.25, -0.25, 1.2]);
    expect(shown?.dock).toBeNull();
    expect(first().size[2]).toBeCloseTo(1.2, 5);
    drag.cancel();
  });

  it('leaves the ground alone when something is pulled away from it', () => {
    editTop();
    transformer.setSnapping(true, 'face');
    const up = take('extrude', [0, 0, 1]);
    up.to([0, 0, 1.8]);
    expect(shown?.dock).toBeNull();
    expect(first().size[2]).toBeCloseTo(1.8, 5);
    up.cancel();

    // Down to it, exactly: the bottom of a box that hangs in the air, seen from below.
    session.execute({ name: 'edit.stop', params: {} });
    session.execute({
      name: 'object.move',
      params: { objects: [first().id], offset: [0, 0, 2] },
    });
    editBottom();
    const down = take('extrude', [0.1, -0.5, 2]);
    down.to([0.1, -0.5, 0.05]);
    expect(shown?.dock).not.toBeNull();
    expect(first().boundsMin[2]).toBeCloseTo(0, 5);
    down.cancel();
  });
});

function editBottom() {
  session.execute({ name: 'edit.start', params: { object: first().id, kind: 'faces' } });
  const bottom = [0, 1, 2, 3, 4, 5].find((face) => {
    session.execute({ name: 'edit.select', params: { elements: { faces: [face] } } });
    return session.editInfo()?.direction?.[2] === -1;
  });
  expect(bottom).toBeDefined();
}

describe('the reach of a soft selection', () => {
  const soft: Soft = { radius: 0.5 };

  /** As the interface does it: what is reported comes back as the setting. */
  const turn = (times: number, pixels: number) => {
    transformer.setSoft(soft);
    const drag = take('move', [0, 0, 1]);
    for (let step = 0; step < times; step += 1) {
      transformer.turnWheel(pixels);
      const last = reaches.at(-1);
      if (last !== undefined) transformer.setSoft({ radius: last });
    }
    drag.cancel();
    return reaches.at(-1);
  };

  it('grows and shrinks in the smallest steps as well as in large ones', () => {
    editTop();
    const [large, small] = [turn(1, 300), turn(300, 1)];
    expect(large).toBe(2.2);
    expect(small).toBe(large);
    expect(turn(600, -0.5)).toBe(0.11);
    // Only round values are shown and sent.
    expect(reaches.every((reach) => Number(reach.toPrecision(2)) === reach)).toBe(true);
  });

  it('goes with the command, and comes back from its limits at once', () => {
    editTop();
    transformer.setSoft(soft);
    const drag = take('move', [0, 0, 1]);
    transformer.turnWheel(1e5);
    expect(reaches.at(-1)).toBe(1000);
    transformer.turnWheel(-200);
    expect(reaches.at(-1)).toBe(370);
    drag.to([0.2, 0, 1]);
    drag.finish(keys);
    expect(session.history().undo).toMatchObject({
      name: 'mesh.move',
      params: { soft: { radius: 370 } },
    });
  });
});
