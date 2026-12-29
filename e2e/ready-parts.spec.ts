import type { Page } from '@playwright/test';
import { byId, getObjects, settle, undo } from './app';
import { expect, test } from './test';

const popover = (app: Page) => byId(app, 'popover.shapes');
const tiles = (app: Page) => popover(app).locator('[data-tutorial-id^="readyParts."]');

test('a ready part comes with one click, as a group that can be taken apart', async ({ app }) => {
  await byId(app, 'tool.moreShapes').click();
  await expect(tiles(app)).toHaveCount(9);
  // A picture that is missing would be an empty tile.
  for (const picture of await tiles(app).locator('img').all()) {
    await expect(picture).toHaveJSProperty('complete', true);
    expect(await picture.evaluate((image: HTMLImageElement) => image.naturalWidth)).toBe(208);
  }
  // Many people click twice.
  await byId(app, 'readyParts.chair').dblclick();
  await expect(popover(app)).toHaveCount(0);
  await settle(app);
  const objects = await getObjects(app);
  expect(objects).toHaveLength(11);
  const chair = objects.slice(1);
  expect(new Set(chair.map(({ group }) => group)).size).toBe(1);
  expect(chair.every(({ selected }) => selected)).toBe(true);
  expect(Math.min(...chair.map(({ boundsMin }) => boundsMin[2]))).toBeCloseTo(0, 4);
  const [cube] = objects;
  const isBeside = [0, 1].some(
    (axis) =>
      Math.min(...chair.map((it) => it.boundsMin[axis] ?? 0)) >= (cube?.boundsMax[axis] ?? 0) ||
      Math.max(...chair.map((it) => it.boundsMax[axis] ?? 0)) <= (cube?.boundsMin[axis] ?? 0),
  );
  expect(isBeside).toBe(true);
  await expect(byId(app, 'panel.scene').getByText('Sandalye', { exact: true })).toBeVisible();
  await expect(byId(app, 'panel.scene').getByText('Minder', { exact: true })).toBeVisible();

  await undo(app);
  expect(await getObjects(app)).toHaveLength(1);
});

test('the window opens again at the section that was left', async ({ app }) => {
  await byId(app, 'tool.moreShapes').click();
  await app.getByText('Şehir', { exact: true }).click();
  await expect(byId(app, 'readyParts.neonSign')).toBeVisible();
  await expect(byId(app, 'readyParts.chair')).toHaveCount(0);
  await app.keyboard.press('Escape');
  await byId(app, 'tool.moreShapes').click();
  await expect(byId(app, 'readyParts.neonSign')).toBeVisible();
  // The arrow keys go from one section to the next.
  await byId(app, 'shapeSections.city').focus();
  await app.keyboard.press('ArrowLeft');
  await expect(byId(app, 'readyParts.tree')).toBeVisible();
});

test.describe('in English, in a small window', () => {
  test.use({
    settings: { level: 'advanced', language: 'en' },
    viewport: { width: 1280, height: 720 },
  });

  test('every part can be reached, and is called in English', async ({ app }) => {
    await byId(app, 'tool.moreShapes').click();
    await app.getByText('City', { exact: true }).click();
    const sections = await app.getByRole('radiogroup', { name: 'Ready parts' }).boundingBox();
    const window = await popover(app).boundingBox();
    if (!sections || !window) throw new Error('nothing to measure');
    // Four words beside each other, in the longer language too.
    expect(sections.x + sections.width).toBeLessThanOrEqual(window.x + window.width);
    expect(sections.height).toBeLessThan(48);
    await tiles(app).last().click();
    await settle(app);
    await expect(byId(app, 'panel.scene')).toContainText('Satellite dish');
  });
});
