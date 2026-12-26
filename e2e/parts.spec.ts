import type { Page } from '@playwright/test';
import { byId, getObjects } from './app';
import { expect, test } from './test';

const names = async (app: Page) => (await getObjects(app)).map(({ name }) => name.key);
const field = (app: Page, id: string) => byId(app, `lastOperation.${id}`);

/** Opens the window of further shapes, and takes one. */
async function choose(app: Page, name: string) {
  await byId(app, 'tool.moreShapes').click();
  await byId(app, `tool.add${name}`).click();
  // It would lie over what has just been added.
  await expect(byId(app, 'popover.shapes')).toHaveCount(0);
}

test('a nut fits the screw before it, also after that has been changed', async ({ app }) => {
  await choose(app, 'Screw');
  expect(await names(app)).toEqual(['shape.cube', 'shape.screw']);
  await field(app, 'radius').fill('30 cm');
  await field(app, 'radius').press('Enter');
  await field(app, 'pitch').fill('12 cm');
  await field(app, 'pitch').press('Enter');
  await expect(field(app, 'pitch')).toHaveValue('12 cm');

  await choose(app, 'Nut');
  await expect(field(app, 'screwRadius')).toHaveValue('30 cm');
  await expect(field(app, 'pitch')).toHaveValue('12 cm');
  await expect(byId(app, 'panel.scene')).toContainText('Somun');
  const [, screw, nut] = await getObjects(app);
  if (!screw || !nut) throw new Error('something is missing');
  // Around the thread there is a wall: as wide as the head of the screw.
  expect(nut.size[0]).toBeCloseTo(screw.size[0], 4);
  expect(nut.size[2]).toBeLessThan(screw.size[2]);
});

test('gears and stars change with their numbers, in numbers that suit a printer', async ({
  app,
}) => {
  await app.keyboard.press('Control+Shift+KeyN');
  await expect.poll(async () => (await getObjects(app))[0]?.size[0]).toBeLessThan(0.06);

  await choose(app, 'Gear');
  await expect(field(app, 'toothSize')).toHaveValue('3 mm');
  await field(app, 'teeth').fill('20');
  await field(app, 'teeth').press('Enter');
  const gear = (await getObjects(app)).at(-1);
  // From tip to tip: the size of a tooth times two more than there are teeth.
  expect(gear?.size[0]).toBeCloseTo(0.066, 3);
  await field(app, 'teeth').fill('3');
  await field(app, 'teeth').press('Enter');
  await expect(app.getByRole('status')).toContainText('6 ile 200 arasında');
  await expect(field(app, 'teeth')).toHaveValue('20');

  await app.keyboard.press('Control+Digit1');
  await expect(field(app, 'points')).toHaveValue('5');
  await app.getByRole('button', { name: 'Uç sayısı: artır' }).click();
  await expect(field(app, 'points')).toHaveValue('6');
  expect(await names(app)).toEqual(['shape.cube', 'shape.gear', 'shape.star']);
});
