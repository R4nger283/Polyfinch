import type { Page } from '@playwright/test';
import type { Command, ElementKind } from '../src/session';
import { byId, execute, getEditInfo, getObjects, pagePoint, settle, type AppWindow } from './app';
import { expect, test } from './test';

/** What only shows when tools of different parts of the program meet. */
test.use({ settings: { level: 'advanced' } });

const steps = (app: Page) =>
  app.evaluate(() => (window as AppWindow).__polyfinch.session.steps().done.length);

test('while editing, "do again" leaves whole objects alone', async ({ app }) => {
  await byId(app, 'tool.addSphere').click();
  await byId(app, 'mode.edit').click();
  await app.keyboard.press('Shift+R');
  await expect(app.getByRole('status')).toContainText('Burada bir daha yapılacak bir işlem yok.');
  expect(await getObjects(app)).toHaveLength(2);
  expect(await getEditInfo(app)).not.toBeNull();

  // What was done to parts is done again.
  await app.keyboard.press('Control+A');
  await app.keyboard.press('Shift+E');
  const [, once] = await getObjects(app);
  await app.keyboard.press('Shift+R');
  await settle(app);
  const [, twice] = await getObjects(app);
  expect(twice?.size[0]).toBeGreaterThan(once?.size[0] ?? Infinity);
});

const TURN = Math.PI / 6;
type Place = readonly [x: number, y: number, z: number];
const turned = ([x, y, z]: Place, angle: number): Place => [
  x * Math.cos(angle) - y * Math.sin(angle),
  x * Math.sin(angle) + y * Math.cos(angle),
  z,
];

/** Points whose image on the other side of the mirror is missing. */
async function unpaired(app: Page): Promise<number> {
  const text = await app.evaluate(async () => {
    const { session } = (window as AppWindow).__polyfinch;
    const options = { format: 'obj', unit: 'metre', up: 'z' } as const;
    const file = await session.jobs.convertFile(session.snapshot(), options, 0);
    return new TextDecoder().decode(file);
  });
  const points = text
    .split('\n')
    .filter((line) => line.startsWith('v '))
    .map((line) => turned(line.split(/\s+/).slice(1).map(Number) as unknown as Place, -TURN));
  expect(points.length).toBeGreaterThan(8);
  return points.filter(
    ([x, y, z]) => !points.some(([a, b, c]) => Math.hypot(a + x, b - y, c - z) < 2e-4),
  ).length;
}

test('mirror, soft selection, snapping, own axes and x-ray go with every drag', async ({ app }) => {
  const object = (await getObjects(app))[0]?.id ?? 0;
  const before: Command[] = [
    { name: 'edit.start', params: { object, kind: 'faces' } },
    { name: 'edit.selectBy', params: { by: 'all' } },
    { name: 'mesh.subdivide', params: { cuts: 3 } },
    { name: 'edit.stop', params: {} },
    { name: 'object.setRotation', params: { object, degrees: [0, 0, 30] } },
    { name: 'edit.start', params: { object, kind: 'faces' } },
  ];
  for (const command of before) await execute(app, command);
  for (const keys of ['a', 'Shift+S', 's', 'x']) await app.keyboard.press(keys);
  await app.keyboard.press('w');
  await byId(app, 'frame.axes').getByText('Nesne', { exact: true }).click();
  await byId(app, 'view.front').click();

  // A point, an edge and a face of the front, right of the middle.
  const places = { points: [0.25, 0.5], edges: [0.25, 0.62], faces: [0.37, 0.62] } as const;
  const drags: [keys: string, kind: ElementKind, command: string][] = [
    ['w', 'points', 'mesh.move'],
    ['d', 'faces', 'mesh.extrude'],
    ['n', 'faces', 'mesh.inset'],
    ['u', 'edges', 'mesh.bevel'],
    ['y', 'edges', 'mesh.slide'],
    ['v', 'edges', 'mesh.cutLoop'],
    ['Shift+U', 'faces', 'mesh.bisect'],
  ];
  for (const [keys, kind, command] of drags) {
    await execute(app, { name: 'edit.selectKind', params: { kind } });
    await execute(app, { name: 'edit.selectBy', params: { by: 'nothing' } });
    await app.keyboard.press(keys);
    await settle(app);
    const [x, z] = places[kind];
    const isCut = command === 'mesh.bisect';
    const [from, to] = await Promise.all(
      [[isCut ? 0.7 : x, z] as const, [isCut ? -0.7 : x + 0.11, z + 0.17] as const].map(([x, z]) =>
        pagePoint(app, turned([x, -0.5, z], TURN)),
      ),
    );
    if (!from || !to) throw new Error('no places');
    await app.mouse.move(from.x, from.y);
    await app.mouse.down();
    await app.mouse.move(to.x, to.y, { steps: 4 });
    await app.mouse.up();
    await settle(app);
    const last = await app.evaluate(
      () => (window as AppWindow).__polyfinch.session.history().undo?.name,
    );
    expect(last, keys).toBe(command);
    expect(await unpaired(app), command).toBe(0);
    const done = await steps(app);
    await app.keyboard.press('Control+Z');
    await settle(app);
    expect(await steps(app), command).toBe(done - 1);
    expect((await getEditInfo(app))?.points, command).toBe(98);
  }
});
