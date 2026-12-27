import type { Page } from '@playwright/test';
import { byId, execute, getObjects, pagePoint, settle, undo, viewFrom, type Point } from './app';
import { expect, test } from './test';

/** The starting cube: 1 m, standing on the ground in the middle. */
const FRONT = [0, -0.5, 0.5];

const rounded = (values: readonly number[] = []) => values.map((it) => Number(it.toFixed(2)) + 0);
const last = async (app: Page) => (await getObjects(app)).at(-1);
const box = async (app: Page) => {
  const object = await last(app);
  return [rounded(object?.boundsMin ?? []), rounded(object?.boundsMax ?? [])];
};
/** The middle of the button. */
async function buttonAt(app: Page, id: string): Promise<Point> {
  const area = await byId(app, id).boundingBox();
  if (!area) throw new Error(id);
  return { x: area.x + area.width / 2, y: area.y + area.height / 2 };
}
async function pull(app: Page, id: string, to: Point) {
  const from = await buttonAt(app, id);
  await app.mouse.move(from.x, from.y);
  await app.mouse.down();
  await app.mouse.move(to.x, to.y, { steps: 8 });
  await settle(app);
}

test('a shape is pulled from its button onto the side of another one', async ({ app }) => {
  await pull(app, 'tool.addCylinder', await pagePoint(app, [0.02, -0.5, 0.52]));
  // Before it is let go: there, and in the middle of the face.
  expect(await getObjects(app)).toHaveLength(2);
  await expect(byId(app, 'viewport.dock')).toBeVisible();
  await expect(app.getByText('tam ortada')).toBeVisible();
  await app.mouse.up();
  await settle(app);
  // Lying: its base is on the face, and it reaches towards the viewer.
  expect(await box(app)).toEqual([
    [-0.5, -1.5, 0],
    [0.5, -0.5, 1],
  ]);
  await expect(byId(app, 'viewport.dock')).toBeHidden();
  await undo(app);
  expect(await getObjects(app)).toHaveLength(1);
});

test('a button that is only clicked, or left again, works as always', async ({ app }) => {
  const from = await buttonAt(app, 'tool.addCube');
  await app.mouse.move(from.x, from.y);
  await app.mouse.down();
  // The hand slips a little.
  await app.mouse.move(from.x + 8, from.y + 6, { steps: 3 });
  await app.mouse.up();
  await expect.poll(async () => (await getObjects(app)).length).toBe(2);
  await undo(app);

  // Pulled out and brought back: nothing was meant.
  const view = await pagePoint(app, [1.5, -1, 0]);
  await pull(app, 'tool.addCube', view);
  expect(await getObjects(app)).toHaveLength(2);
  await app.mouse.move(from.x, from.y, { steps: 4 });
  expect(await getObjects(app)).toHaveLength(1);
  await app.mouse.up();
  await settle(app);
  expect(await getObjects(app)).toHaveLength(1);

  // Esc, and letting go afterwards does not count either.
  await pull(app, 'tool.addCube', view);
  await app.keyboard.press('Escape');
  expect(await getObjects(app)).toHaveLength(1);
  await app.mouse.up();
  await settle(app);
  expect(await getObjects(app)).toHaveLength(1);
});

test('a shape can be pulled in while Align is on, and everything still answers', async ({
  app,
}) => {
  await execute(app, {
    name: 'object.add',
    params: { shape: { kind: 'cube', size: 0.4 }, position: [1.5, -1, 0] },
  });
  await app.keyboard.press('Control+a');
  await byId(app, 'tool.align').click();
  await expect(byId(app, 'align.handle.x.min')).toBeVisible();
  await pull(app, 'tool.addCylinder', await pagePoint(app, [-1.5, -1, 0]));
  expect(await getObjects(app)).toHaveLength(3);
  await expect(byId(app, 'viewport.measure')).toBeAttached();
  await app.mouse.up();
  await settle(app);
  expect(await getObjects(app)).toHaveLength(3);
  await expect(byId(app, 'align.handle.x.min')).toBeHidden();
  await undo(app);
  expect(await getObjects(app)).toHaveLength(2);
  await expect(byId(app, 'align.handle.x.min')).toBeVisible();
});

test('after a pull its button still answers the keyboard', async ({ app }) => {
  await pull(app, 'tool.addCube', await pagePoint(app, [1.5, -1, 0]));
  await app.mouse.up();
  await settle(app);
  expect(await getObjects(app)).toHaveLength(2);
  await byId(app, 'tool.addCube').focus();
  await app.keyboard.press('Enter');
  await expect.poll(async () => (await getObjects(app)).length).toBe(3);
});

test('the window with more shapes makes room for what is pulled out of it', async ({ app }) => {
  const popover = byId(app, 'popover.shapes');
  await byId(app, 'tool.moreShapes').click();
  await expect(popover).toBeVisible();
  const { x, y } = await buttonAt(app, 'tool.addStar');

  // Esc brings it back.
  await pull(app, 'tool.addStar', { x: x + 60, y: y + 200 });
  await expect(popover).toHaveCSS('opacity', '0');
  expect(await getObjects(app)).toHaveLength(2);
  await app.keyboard.press('Escape');
  await app.mouse.up();
  await settle(app);
  expect(await getObjects(app)).toHaveLength(1);
  await expect(popover).toHaveCSS('opacity', '1');

  // Where the window was there is a place like any other.
  await pull(app, 'tool.addStar', { x: x + 60, y: y + 200 });
  await app.mouse.up();
  await settle(app);
  expect(await getObjects(app)).toHaveLength(2);
  await expect(popover).toBeHidden();
});

test('an object is put on a face, turned there with the wheel, and one undo step', async ({
  app,
}) => {
  const cone = { kind: 'cone', radius: 0.2, height: 0.4, segments: 32 } as const;
  await execute(app, { name: 'object.add', params: { shape: cone, position: [1.5, -1, 0] } });
  await app.keyboard.press('Control+u');
  await expect(byId(app, 'tool.place')).toHaveAttribute('aria-pressed', 'true');

  const start = await pagePoint(app, [1.5, -1, 0.1]);
  await app.mouse.move(start.x, start.y);
  await app.mouse.down();
  const face = await pagePoint(app, FRONT);
  await app.mouse.move(face.x, face.y, { steps: 10 });
  await app.mouse.wheel(0, -100);
  await expect(byId(app, 'viewport.measure')).toContainText('15°');
  await app.mouse.up();
  await settle(app);
  // Turned by 15 degrees, so the box around it is a little larger.
  expect(await box(app)).toEqual([
    [-0.24, -0.9, 0.26],
    [0.24, -0.5, 0.74],
  ]);

  // Its numbers can still be changed.
  await byId(app, 'lastOperation.depth').fill('10 cm');
  await app.keyboard.press('Enter');
  await settle(app);
  expect((await box(app))[1]).toEqual([0.24, -0.4, 0.74]);
  await undo(app);
  expect(rounded((await last(app))?.transform.position)).toEqual([1.5, -1, 0]);
});

test('what stands on a wall is taken along the wall with the same side on it', async ({ app }) => {
  await viewFrom(app, 'front');
  await pull(app, 'tool.addCube', await pagePoint(app, FRONT));
  await app.mouse.up();
  await settle(app);
  await execute(app, {
    name: 'object.resize',
    params: {
      objects: [(await last(app))?.id ?? 0],
      pivot: [0, -0.5, 0.5],
      factor: [0.2, 0.2, 0.2],
    },
  });
  await byId(app, 'tool.place').click();
  const start = await pagePoint(app, [0, -0.7, 0.5]);
  const there = await pagePoint(app, [0.3, -0.5, 0.8]);
  await app.mouse.move(start.x, start.y);
  await app.mouse.down();
  await app.mouse.move(there.x + 60, there.y - 60, { steps: 4 });
  await app.mouse.move(there.x, there.y, { steps: 4 });
  await app.mouse.up();
  await settle(app);
  const [min, max] = await box(app);
  expect([min?.[1], max?.[1]]).toEqual([-0.7, -0.5]);
  const { position } = (await last(app))?.transform ?? {};
  expect(Math.abs((position?.[0] ?? 0) - 0.3)).toBeLessThan(0.06);
  expect(Math.abs((position?.[2] ?? 0) - 0.8)).toBeLessThan(0.06);
});
