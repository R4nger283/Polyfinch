import type { Page } from '@playwright/test';
import { byId, execute, getObjects, pagePoint, settle } from './app';
import { expect, test } from './test';

const addCube = (app: Page, position: [number, number, number]) =>
  execute(app, { name: 'object.add', params: { shape: { kind: 'cube', size: 1 }, position } });
const places = async (app: Page, axis: number) =>
  (await getObjects(app)).map(({ transform }) => Number(transform.position[axis]?.toFixed(3)));

test('lines objects up and makes the gaps equal, one undo step each', async ({ app }) => {
  await addCube(app, [2, 1, 0]);
  await addCube(app, [6, 3, 0]);
  await app.keyboard.press('Control+a');
  await app.keyboard.press('l');
  await expect(byId(app, 'align.x.min')).toBeFocused();

  await byId(app, 'align.y.min').click();
  expect(await places(app, 1)).toEqual([0, 0, 0]);
  await byId(app, 'align.x.distribute').click();
  expect(await places(app, 0)).toEqual([0, 3, 6]);

  await app.keyboard.press('Control+z');
  expect(await places(app, 0)).toEqual([0, 2, 6]);
  await app.keyboard.press('Control+z');
  expect(await places(app, 1)).toEqual([0, 1, 3]);
});

test('says how many objects are needed', async ({ app }) => {
  await app.keyboard.press('Control+a');
  await byId(app, 'tool.align').click();
  await expect(app.getByText('en az 2 nesne')).toBeVisible();

  await addCube(app, [2, 0, 0]);
  await app.keyboard.press('Control+a');
  await byId(app, 'align.x.distribute').click();
  await expect(app.getByText('en az 3 nesne')).toBeVisible();
});

test('shows on a handle in the 3D view what it would do, and does it with a click', async ({
  app,
}) => {
  await addCube(app, [2, 1, 0]);
  await app.keyboard.press('Control+a');
  await byId(app, 'tool.align').click();
  await expect(byId(app, 'tool.align')).toHaveAttribute('aria-pressed', 'true');
  // The click has led to the buttons in the properties; what they do is told when asked for.
  await expect(byId(app, 'align.x.min')).toBeFocused();
  await expect(app.getByText('Sola hizala', { exact: true })).toHaveCount(0);
  const handle = byId(app, 'align.handle.y.min');
  await handle.hover();
  await expect.poll(() => places(app, 1)).toEqual([0, 0]);
  // The model as it was, as soon as something else is asked for.
  await app.mouse.move(5, 5);
  await expect.poll(() => places(app, 1)).toEqual([0, 1]);
  await handle.hover();
  await expect.poll(() => places(app, 1)).toEqual([0, 0]);
  // Takes back the last step, which is not what was only shown.
  await app.keyboard.press('Control+z');
  expect(await places(app, 1)).toEqual([0, 1]);
  await app.keyboard.press('Control+y');

  await handle.click();
  await app.mouse.move(5, 5);
  await settle(app);
  expect(await places(app, 1)).toEqual([0, 0]);
  await app.keyboard.press('Control+z');
  expect(await places(app, 1)).toEqual([0, 1]);
  await app.keyboard.press('l');
  await expect(handle).toHaveCount(0);
});

test('keeps the object in its place that is clicked, and lines the others up', async ({ app }) => {
  await addCube(app, [2, 1, 0]);
  await app.keyboard.press('Control+a');
  await app.keyboard.press('l');
  const anchor = byId(app, 'align.anchor');
  const { x, y } = await pagePoint(app, [2, 0.5, 0.5]);
  await app.mouse.click(x, y);
  await expect(anchor).toBeVisible();
  await byId(app, 'align.handle.y.min').click();
  expect(await places(app, 1)).toEqual([1, 1]);
  // The buttons in the properties mean the same.
  await byId(app, 'align.x.center').click();
  expect(await places(app, 0)).toEqual([2, 2]);
  await app.keyboard.press('w');
  await expect(anchor).toHaveCount(0);
});
