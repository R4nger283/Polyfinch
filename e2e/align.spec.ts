import type { Page } from '@playwright/test';
import { byId, execute, getObjects } from './app';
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
