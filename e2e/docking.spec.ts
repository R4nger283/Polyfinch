import type { Page } from '@playwright/test';
import { byId, execute, getEditInfo, getObjects, pagePoint, settle } from './app';
import { expect, test } from './test';

/** The top of the starting cube: 1 m, standing on the ground in the middle. */
const TOP = [0.1, 0.1, 1];
const mark = (app: Page) => byId(app, 'viewport.dock');
const height = async (app: Page) => (await getObjects(app))[0]?.size[2];
/** How high the selected part is. */
const middle = async (app: Page) => (await getEditInfo(app))?.middle?.[2];

/** Selects the top of the cube, and lets things dock at corners. */
async function takeTop(app: Page) {
  await byId(app, 'mode.edit').click();
  const { x, y } = await pagePoint(app, TOP);
  await app.mouse.click(x, y);
  await settle(app);
  expect(await middle(app)).toBe(1);
  await app.keyboard.press('s');
  await app.getByText('Köşe', { exact: true }).click();
}

/** The button stays down. */
async function press(app: Page, point: number[]) {
  const { x, y } = await pagePoint(app, point);
  await app.mouse.move(x, y);
  await app.mouse.down();
}
async function moveTo(app: Page, point: number[], steps = 5) {
  const { x, y } = await pagePoint(app, point);
  await app.mouse.move(x, y, { steps });
}

test('a face that is pulled out is not held back by the corners it leaves', async ({ app }) => {
  await takeTop(app);
  await byId(app, 'tool.extrude').click();
  await press(app, [0.47, -0.47, 1]);
  // Near its old corner all the time, and the hand trembles.
  for (const above of [1.04, 1.041, 1.039, 1.04]) {
    await moveTo(app, [0.47, -0.47, above], 1);
    await expect(mark(app)).toHaveCount(0);
    expect(await height(app)).toBeCloseTo(above, 2);
  }
  await app.mouse.up();
  await settle(app);
  expect(await height(app)).toBeCloseTo(1.04, 2);
  await app.keyboard.press('Control+z');
  expect(await height(app)).toBe(1);
});

test('with a soft selection on, a face still docks at another corner of its object', async ({
  app,
}) => {
  const shape = { kind: 'cube', size: 1.5 } as const;
  await execute(app, { name: 'object.add', params: { shape, position: [2, 0, 0] } });
  const objects = (await getObjects(app)).map(({ id }) => id);
  const [into = 0] = objects;
  await execute(app, { name: 'object.join', params: { objects, into } });
  await takeTop(app);
  await byId(app, 'tool.soft').click();
  await expect(byId(app, 'tool.soft')).toHaveAttribute('aria-pressed', 'true');

  // The nearest corner on top of the higher part.
  const corner = [1.25, -0.75, 1.5];
  await byId(app, 'tool.extrude').click();
  await press(app, TOP);
  await moveTo(app, corner);
  await expect(mark(app)).toBeVisible();
  await app.mouse.up();
  await settle(app);
  expect(await middle(app)).toBeCloseTo(1.5, 5);
  await app.keyboard.press('Control+z');

  // Moving is soft: the corner might come along, so nothing docks there.
  await byId(app, 'tool.move').click();
  await press(app, [0.45, -0.45, 1]);
  await moveTo(app, corner);
  await expect(mark(app)).toHaveCount(0);
  await app.keyboard.press('Escape');
  await app.mouse.up();
});

test('the reach of a soft selection fits the next object, too', async ({ app }) => {
  await byId(app, 'mode.edit').click();
  await byId(app, 'tool.move').click();
  await byId(app, 'tool.soft').click();
  await expect(byId(app, 'soft.reach')).toHaveValue('50 cm');
  await byId(app, 'mode.object').click();

  const shape = { kind: 'cube', size: 0.01 } as const;
  await execute(app, { name: 'object.add', params: { shape, position: [3, 0, 0] } });
  await byId(app, 'mode.edit').click();
  await expect(byId(app, 'soft.reach')).toHaveValue('3 mm');
});
