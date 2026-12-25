import { readFileSync } from 'node:fs';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { initSync } from '../../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type Command, type CoreSession, type EditInfo } from '../../session';
import { adjustableValues } from '../scene/adjustable';
import { useUi } from '../state/store';
import type { ToolContext } from './registry';
import { runTool } from './runTool';
import { turnTools } from './turnTools';

const wasmFile = '../../../crates/core-wasm/pkg/polyfinch_core_bg.wasm';
let session: CoreSession;

beforeAll(() => {
  initSync({ module: readFileSync(new URL(wasmFile, import.meta.url)) });
});
beforeEach(async () => {
  session = await createSession();
  useUi.getState().clearNotice();
});

function use(id: string) {
  const tool = turnTools.find((it) => it.id === id);
  if (!tool) throw new Error(`no tool ${id}`);
  runTool(tool, { session } as ToolContext);
}
const notice = () => useUi.getState().notice;

function edited(): EditInfo {
  const info = session.editInfo();
  if (!info) throw new Error('nothing is being edited');
  return info;
}

/** Edits a new shape of 1 m in which this face is selected. */
function pick(shape: Extract<Command, { name: 'object.add' }>['params']['shape'], face: number) {
  session.execute({ name: 'object.add', params: { shape, position: [4, 0, 0] } });
  const object = session.objects().find(({ selected }) => selected);
  if (!object) throw new Error('nothing has been added');
  session.execute({ name: 'edit.start', params: { object: object.id, kind: 'faces' } });
  session.execute({ name: 'edit.select', params: { elements: { faces: [face] } } });
}

function transform(change: { rotation: [number, number, number, number] }) {
  const object = session.objects().find(({ id }) => id === edited().object);
  if (!object) throw new Error('nothing is being edited');
  session.execute({
    name: 'object.setTransform',
    params: { object: object.id, transform: { ...object.transform, ...change } },
  });
}

/** Tilts the edited object to its side and to the back at once. */
function tilt(degrees: number) {
  const half = (degrees * Math.PI) / 360;
  const [side, up] = [Math.sin(half), Math.cos(half)];
  const whole = Math.hypot(side, side, up);
  transform({ rotation: [side / whole, side / whole, 0, up / whole] });
}
const upright: [number, number, number, number] = [Math.SQRT1_2, 0, 0, Math.SQRT1_2];

describe('pulling around', () => {
  // The caps of the cylinder lie across the axis, its sides are slanted.
  const cylinder = { kind: 'cylinder', radius: 0.5, height: 1, segments: 8 } as const;
  const faces = [
    ...[0, 1, 2, 3, 4, 5].map((face) => ({ shape: { kind: 'cube', size: 1 } as const, face })),
    ...[0, 1, 2, 3, 4, 5, 6, 7, 8, 9].map((face) => ({ shape: cylinder, face })),
  ];
  it.each(faces)('bends face $face of a $shape.kind outwards', ({ shape, face }) => {
    pick(shape, face);
    const before = edited();
    use('spin');
    expect(notice()).toBeNull();
    const after = edited();
    expect(after.openEdges).toBe(0);
    // Around its own side: that one gets no wall. The caps have eight sides.
    const walls = before.selectedPoints === 4 ? [3 * 8] : [7 * 8, 8 * 8];
    expect(walls).toContain(after.faces - before.faces);
    // The end lies in front of where the face was.
    const way = (after.middle ?? []).map((to, axis) => to - (before.middle?.[axis] ?? 0));
    const out = way.reduce((sum, it, axis) => sum + it * (before.direction?.[axis] ?? 0), 0);
    expect(out).toBeGreaterThan(0.1);
  });

  // Standing at an angle the faces do not lie across the axis any more, but it still runs through
  // the body: a ring would pass through it.
  const leaning = [0.01, 1, 20, 45, 80].flatMap((degrees) =>
    faces.map((it) => ({ ...it, degrees })),
  );
  it.each(leaning)(
    'bends face $face of a $shape.kind that is tilted by $degrees degrees',
    ({ shape, face, degrees }) => {
      pick(shape, face);
      tilt(degrees);
      const before = edited();
      use('spin');
      expect(notice()).toBeNull();
      const after = edited();
      expect(after).toMatchObject({ openEdges: 0, selected: 1 });
      expect(after.faces - before.faces).toBeLessThanOrEqual(8 * 8);
      const way = (after.middle ?? []).map((to, axis) => to - (before.middle?.[axis] ?? 0));
      const out = way.reduce((sum, it, axis) => sum + it * (before.direction?.[axis] ?? 0), 0);
      expect(out).toBeGreaterThan(0.1);
    },
  );

  it('makes a ring of a sheet, and of a body beside the axis', () => {
    // Upright and one metre to the side of the middle of its object.
    pick({ kind: 'plane', size: 1, segments: 1 }, 0);
    transform({ rotation: upright });
    session.execute({ name: 'mesh.move', params: { offset: [1, 0, 0] } });
    use('spin');
    expect(notice()).toBeNull();
    expect(edited()).toMatchObject({ faces: 4 * 32, openEdges: 0 });

    pick({ kind: 'cube', size: 1 }, 0);
    session.execute({ name: 'edit.selectBy', params: { by: 'all' } });
    session.execute({ name: 'mesh.move', params: { offset: [2, 0, 0] } });
    session.execute({ name: 'edit.select', params: { elements: { faces: [2] } } });
    use('spin');
    expect(notice()).toBeNull();
    expect(edited()).toMatchObject({ faces: 6 + 4 * 32 });
  });

  it('says what is wrong with a line on both sides of the axis', () => {
    // A roof, and a triangle that is deleted again: nobody imports lines alone.
    const roof = [
      ...[[-0.5, 0, 0] as const, [0, 0, 0.5] as const, [0.5, 0, 0] as const],
      ...[[0, 1, 0] as const, [1, 1, 0] as const, [0, 2, 0] as const],
    ].map((place): [number, number, number] => [...place]);
    const edges: [number, number][] = [
      [0, 1],
      [1, 2],
    ];
    const at = { position: [4, 0, 0], rotation: [0, 0, 0, 1], scale: [1, 1, 1] } as const;
    session.execute({
      name: 'object.import',
      params: {
        meshes: [{ points: roof, faces: [[3, 4, 5]], edges }],
        objects: [{ name: 'roof', mesh: 0, transform: structuredClone(at) }],
      },
    } as unknown as Command);
    const object = session.objects().find(({ selected }) => selected);
    if (!object) throw new Error('nothing has been added');
    session.execute({ name: 'edit.start', params: { object: object.id, kind: 'faces' } });
    session.execute({ name: 'edit.select', params: { elements: { faces: [0] } } });
    session.execute({ name: 'mesh.delete', params: {} });
    session.execute({ name: 'edit.selectKind', params: { kind: 'edges' } });
    session.execute({ name: 'edit.selectBy', params: { by: 'all' } });
    expect(edited()).toMatchObject({ faces: 0, selected: 2 });
    use('spin');
    expect(notice()).toMatchObject({ error: { code: 'edit.acrossAxis' } });
    expect(edited()).toMatchObject({ faces: 0, selected: 2 });
  });

  it('bends the mouth of a leaning pipe', () => {
    pick(cylinder, 9);
    session.execute({ name: 'mesh.delete', params: {} });
    // Little enough for the axis still to run through the mouth.
    tilt(5);
    session.execute({ name: 'edit.selectKind', params: { kind: 'edges' } });
    session.execute({ name: 'edit.selectTrait', params: { which: 'openEdges' } });
    const before = edited();
    expect(before).toMatchObject({ selected: 8, openEdges: 8 });
    use('spin');
    expect(notice()).toBeNull();
    // Around its own side, so that the mouth stays as large as it is.
    expect(edited()).toMatchObject({ openEdges: 8, selected: 8 });
  });

  it('goes on after a bend around the same side', () => {
    pick({ kind: 'cube', size: 1 }, 1);
    use('spin');
    session.repeatLast();
    // Half a turn: now it looks down.
    expect(edited().direction?.[2]).toBeCloseTo(-1, 5);
  });
});

describe('leaning', () => {
  it('keeps the lowest part, or for a sheet on the ground the front, where it is', () => {
    pick({ kind: 'cube', size: 1 }, 1);
    use('shear');
    // The upper face alone is flat: it leans from the foot of the object.
    expect(edited().middle?.[0]).toBeCloseTo(4 + Math.tan(Math.PI / 12), 5);
    pick({ kind: 'plane', size: 1, segments: 1 }, 0);
    use('shear');
    expect(notice()).toBeNull();
    expect(edited().boundsMin?.[0]).toBeCloseTo(3.5, 5);
    expect(edited().boundsMax?.[0]).toBeCloseTo(4.5 + Math.tan(Math.PI / 12), 5);
  });

  /**
   * The first press on "-" goes from 15 to 0 degrees. Switched off until `Session::adjust_last`
   * takes `NothingChanges` as "back to where it was" for every command; then it is `it`.
   */
  it('goes back to upright with the button for less, and on to the other side', () => {
    pick({ kind: 'cube', size: 1 }, 1);
    const before = edited();
    use('shear');
    const pressLess = () => {
      const command = session.history().adjustable;
      const settings = { language: 'en', lengthUnit: 'm' } as const;
      const angle = command && adjustableValues(command, settings).find(({ id }) => id === 'angle');
      if (!angle) throw new Error('there is no angle');
      session.adjustLast(angle.with(angle.quantity.nudge(angle.value, -1)));
    };
    pressLess();
    expect(edited().middle).toEqual(before.middle);
    pressLess();
    expect(edited().middle?.[0]).toBeCloseTo(4 - Math.tan(Math.PI / 12), 5);
    session.undo();
    expect(edited().middle).toEqual(before.middle);
  });

  it('says what to do when nothing is selected', () => {
    pick({ kind: 'cube', size: 1 }, 1);
    session.execute({ name: 'edit.selectBy', params: { by: 'nothing' } });
    for (const id of ['spin', 'shear']) {
      use(id);
      expect(notice()).toMatchObject({ error: { code: 'edit.nothingSelected' } });
    }
  });
});
