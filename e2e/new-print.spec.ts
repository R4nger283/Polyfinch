import type { Page } from '@playwright/test';
import {
  byId,
  colorDistance,
  execute,
  getCamera,
  getObjects,
  pagePoint,
  settle,
  viewColors,
} from './app';
import { expect, test } from './test';

const sizes = async (app: Page) =>
  (await getObjects(app)).map(({ size }) => size.map((side) => Number(side.toFixed(5))));

/** The colour of the ground there, as a share of the 3D view and not of the page. */
async function groundAt(app: Page, places: [number, number][]) {
  const box = await byId(app, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('no 3D view');
  const points = [];
  for (const [x, y] of places) {
    const point = await pagePoint(app, [x, y, 0]);
    points.push({ x: (point.x - box.x) / box.width, y: (point.y - box.y) / box.height });
  }
  return viewColors(app, points);
}

/** Beside the lines of the grid: on the plate, and next to it. */
const onPlate: [number, number] = [-0.085, -0.085];
const besidePlate: [number, number] = [-0.125, -0.085];

test('a model for the printer begins small and on its plate', async ({ app }) => {
  await app.keyboard.press('F4');
  await byId(app, 'welcome.print').click();
  await expect.poll(() => sizes(app)).toEqual([[0.05, 0.05, 0.05]]);
  await expect(byId(app, 'project.name')).toHaveText('Adsız');
  await settle(app);
  // All of the plate is seen.
  const { distance } = await getCamera(app);
  expect(distance).toBeGreaterThan(0.4);
  expect(distance).toBeLessThan(0.8);
  const [inside, outside] = await groundAt(app, [onPlate, besidePlate]);
  if (!inside || !outside) throw new Error('no colours');
  expect(colorDistance(inside, outside)).toBeGreaterThan(8);

  // What comes next is as small, also when the view has gone back a little.
  for (const id of ['tool.addSphere', 'tool.addCylinder', 'tool.addCube']) {
    await byId(app, id).click();
  }
  expect(await sizes(app)).toEqual(Array(4).fill([0.05, 0.05, 0.05]));
  await expect(byId(app, 'lastOperation.size')).toHaveValue('5 cm');
  await byId(app, 'tool.addText').click();
  const text = (await getObjects(app)).at(-1);
  expect(text?.size[2]).toBeLessThan(0.05);

  // A new model is as usual again, and the plate is gone.
  await byId(app, 'menu.file').click();
  await byId(app, 'menuItem.newFile').click();
  await byId(app, 'unsaved.discard').click();
  await expect.poll(() => sizes(app)).toEqual([[1, 1, 1]]);
  expect(await getCamera(app)).toMatchObject({ distance: 6, target: [0, 0, 0] });
  await byId(app, 'tool.addCube').click();
  expect(await sizes(app)).toEqual([
    [1, 1, 1],
    [1, 1, 1],
  ]);
});

test('the plate also comes with the question whether the model can be printed', async ({ app }) => {
  const [cube] = await getObjects(app);
  const object = cube?.id ?? 0;
  await execute(app, { name: 'object.setSize', params: { object, size: [0.05, 0.05, 0.05] } });
  await byId(app, 'nav.showAll').click();
  await settle(app);
  expect((await getCamera(app)).distance).toBeLessThan(0.2);

  await app.keyboard.press('F3');
  await byId(app, 'nav.showAll').click();
  await settle(app);
  expect((await getCamera(app)).distance).toBeGreaterThan(0.4);
  const [inside, outside] = await groundAt(app, [onPlate, besidePlate]);
  if (!inside || !outside) throw new Error('no colours');
  expect(colorDistance(inside, outside)).toBeGreaterThan(8);

  await app.keyboard.press('F3');
  await settle(app);
  const [bare] = await groundAt(app, [onPlate]);
  if (!bare) throw new Error('no colours');
  expect(colorDistance(bare, outside)).toBeLessThan(3);
});

test('what was opened can be seen, however small it is', async ({ app }) => {
  const [cube] = await getObjects(app);
  const object = cube?.id ?? 0;
  await execute(app, { name: 'object.setSize', params: { object, size: [0.02, 0.02, 0.02] } });
  const saved = app.waitForEvent('download');
  await app.keyboard.press('Control+KeyS');
  const file = await (await saved).path();
  await app.keyboard.press('Control+Shift+KeyN');
  await expect.poll(() => sizes(app)).toEqual([[0.05, 0.05, 0.05]]);
  await settle(app);

  const chooser = app.waitForEvent('filechooser');
  await app.keyboard.press('Control+KeyO');
  await (await chooser).setFiles(file);
  await expect.poll(() => sizes(app)).toEqual([[0.02, 0.02, 0.02]]);
  await settle(app);
  // Closer than the plate of the last model would need.
  expect((await getCamera(app)).distance).toBeLessThan(0.1);
});

test('has a shortcut and asks about unsaved work first', async ({ app }) => {
  await byId(app, 'tool.addCube').click();
  await app.keyboard.press('Control+Shift+KeyN');
  await expect(byId(app, 'dialog.unsaved')).toBeVisible();
  await app.keyboard.press('Escape');
  expect(await getObjects(app)).toHaveLength(2);
  await app.keyboard.press('Control+Shift+KeyN');
  await byId(app, 'unsaved.discard').click();
  await expect.poll(() => sizes(app)).toEqual([[0.05, 0.05, 0.05]]);
});
