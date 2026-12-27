import { readFileSync } from 'node:fs';
import { beforeAll, beforeEach, expect, it } from 'vitest';
import { initSync } from '../../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type Command, type CoreSession, type Shape } from '../../session';
import { adjustableValues } from '../scene/adjustable';
import { useUi } from '../state/store';
import { nutFor, partTools, watchScrews } from './partTools';
import type { ToolContext } from './registry';
import { runTool } from './runTool';
import { selectedIds } from './selected';

const wasmFile = '../../../crates/core-wasm/pkg/polyfinch_core_bg.wasm';
/** All that these tools ask of the view: how large something new shall be, and where. */
const viewport = { getCamera: () => ({ target: [0, 0, 0] }), bringIntoView: () => undefined };
let session: CoreSession;

beforeAll(() => {
  initSync({ module: readFileSync(new URL(wasmFile, import.meta.url)) });
});
beforeEach(async () => {
  session = await createSession();
  watchScrews(session);
  session.begin();
  useUi.setState({ fixedShapeScale: 0.05, notice: null });
});

function add(name: string): Shape {
  const tool = partTools.find(({ id }) => id === `add${name}`);
  if (!tool) throw new Error(`no tool ${name}`);
  runTool(tool, { session, viewport } as unknown as ToolContext);
  expect(useUi.getState().notice).toBeNull();
  return lastShape();
}
function lastShape(): Shape {
  const last = session.history().adjustable;
  if (last?.name !== 'object.add') throw new Error('nothing has been added');
  return last.params.shape;
}
function adjust(id: string, value: number) {
  const last = session.history().adjustable;
  const field =
    last && adjustableValues(last, useUi.getState().settings).find((it) => it.id === id);
  if (!field) throw new Error(`no field ${id}`);
  session.adjustLast(field.with(value));
}
const nutOf = (radius: number, pitch: number) =>
  nutFor({ kind: 'screw', radius, length: 10 * radius, pitch });

it('adds all four, each number with a name of its own', () => {
  for (const name of ['Star', 'Gear', 'Screw', 'Nut']) {
    const shape = add(name);
    expect(shape.kind).toBe(name.toLowerCase());
    const numbers = Object.keys(shape).filter((key) => key !== 'kind');
    const command: Command = { name: 'object.add', params: { shape, position: [0, 0, 0] } };
    const fields = adjustableValues(command, useUi.getState().settings);
    expect(fields.map(({ id }) => id)).toEqual(numbers);
    expect(new Set(fields.map(({ label }) => label)).size).toBe(numbers.length);
  }
});

it('shows what is small in millimetres, and changes it by little', () => {
  const field = (id: string) => {
    const command = session.history().adjustable;
    const { settings } = useUi.getState();
    return command && adjustableValues(command, settings).find((it) => it.id === id);
  };
  add('Nut');
  expect(field('screwRadius')?.quantity.unit).toBe('cm');
  const [gap, pitch] = [field('gap'), field('pitch')];
  expect([gap?.quantity.format(gap.value), gap?.quantity.unit]).toEqual(['0,3', 'mm']);
  expect(gap?.quantity.nudge(gap.value, 1)).toBeCloseTo(0.0004, 9);
  expect([pitch?.quantity.format(pitch.value), pitch?.quantity.unit]).toEqual(['5', 'mm']);

  // A gear can do without its hole.
  add('Gear');
  const hole = field('holeRadius');
  expect(hole?.quantity.nudge(hole.value, -1)).toBe(0);
});

it('gives a nut that fits the last screw as it is now', () => {
  const usual = nutOf(0.01, 0.005);
  expect(add('Nut')).toEqual(usual);

  add('Screw');
  adjust('radius', 0.02);
  adjust('pitch', 0.004);
  expect(add('Nut')).toEqual(nutOf(0.02, 0.004));

  // Another one, which is taken back: the first counts again.
  add('Screw');
  expect(add('Nut')).toEqual(usual);
  session.undo();
  session.undo();
  expect(add('Nut')).toEqual(nutOf(0.02, 0.004));
});

it('finds a screw again that was taken back and repeated, or made larger', () => {
  add('Screw');
  adjust('radius', 0.008);
  session.undo();
  expect(add('Nut')).toEqual(nutOf(0.01, 0.005));
  session.undo();

  add('Screw');
  adjust('radius', 0.008);
  session.undo();
  session.redo();
  const [object] = selectedIds(session);
  if (object === undefined) throw new Error('nothing is selected');
  expect(add('Nut')).toEqual(nutOf(0.008, 0.005));
  const { transform } = session.objects().find(({ id }) => id === object) ?? {};
  if (!transform) throw new Error('the screw is gone');
  const scale = (scale: [number, number, number]) =>
    session.execute({
      name: 'object.setTransform',
      params: { object, transform: { ...transform, scale } },
    });
  scale([2, 2, 2]);
  expect(add('Nut')).toEqual(nutOf(0.016, 0.01));
  scale([1, 1, 2]);
  expect(add('Nut')).toEqual(nutOf(0.008, 0.005));
});

it('forgets the screws of another file', () => {
  add('Screw');
  adjust('radius', 0.02);
  session.begin();
  expect(add('Nut')).toEqual(nutOf(0.01, 0.005));
});

it('leaves room enough for a 3D printer, but never more than the thread allows', () => {
  const gapFor = (radius: number, pitch: number) => {
    const nut = nutOf(radius, pitch);
    return nut.kind === 'nut' ? nut.gap : null;
  };
  expect(gapFor(0.01, 0.005)).toBe(0.0003);
  expect(gapFor(0.005, 0.0025)).toBe(0.0003);
  expect(gapFor(0.003, 0.0015)).toBe(0.00018);
  expect(gapFor(0.2, 0.1)).toBe(0.006);
});

it('makes the nut for the screw that is there, not for one that was only pulled past', () => {
  add('Screw');
  adjust('radius', 0.01);
  const [first, larger] = [nutOf(0.01, 0.005), 0.02];
  const pulled = (): Command => {
    const shape: Shape = { kind: 'screw', radius: larger, length: 0.2, pitch: 0.005 };
    return { name: 'object.add', params: { shape, position: [0, 0, 0] } };
  };
  for (let step = 0; step < 3; step += 1) session.preview(pulled());
  session.cancel();
  expect(add('Nut')).toEqual(first);
  session.undo();

  for (let step = 0; step < 3; step += 1) session.preview(pulled());
  session.commit();
  expect(add('Nut')).toEqual(nutOf(larger, 0.005));
  session.undo();
  session.undo();
  expect(add('Nut')).toEqual(first);
});
