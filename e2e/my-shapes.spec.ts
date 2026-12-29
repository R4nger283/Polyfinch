import type { Page } from '@playwright/test';
import { byId, execute, getObjects, getPlatform, settle, undo, waitForApp } from './app';
import { expect, test } from './test';

const names = async (app: Page) =>
  (await getObjects(app)).map(({ name }) => name.custom ?? name.key);
const selectAll = async (app: Page) => {
  const objects = (await getObjects(app)).map(({ id }) => id);
  await execute(app, { name: 'selection.set', params: { objects } });
};
const shapes = (app: Page) => byId(app, 'myShapes.add');
const nameField = (app: Page) => byId(app, 'myShapes.name');

/** After the start the window shows what comes with the program. */
async function openMine(app: Page) {
  await byId(app, 'tool.moreShapes').click();
  await app.getByText('Şekillerim', { exact: true }).click();
}

/** Keeps everything in the scene as one shape of this name. */
async function keep(app: Page, name: string) {
  await selectAll(app);
  await app.keyboard.press('Control+Digit0');
  await nameField(app).fill(name);
  await app.keyboard.press('Enter');
  await expect(shapes(app).filter({ hasText: name }).first()).toBeVisible();
}

async function restart(app: Page) {
  app.once('dialog', (dialog) => void dialog.accept());
  await app.reload();
  await waitForApp(app);
}

/** How opaque the picture is in its middle and in its corner, from 0 to 255. */
const opacity = (picture: ReturnType<typeof byId>) =>
  picture.evaluate((image: HTMLImageElement) => {
    const canvas = document.createElement('canvas');
    canvas.width = image.naturalWidth;
    canvas.height = image.naturalHeight;
    const context = canvas.getContext('2d');
    context?.drawImage(image, 0, 0);
    const at = (x: number, y: number) => context?.getImageData(x, y, 1, 1).data[3];
    return [at(canvas.width / 2, canvas.height / 2), at(0, 0)];
  });

test('a shape that was kept is there in every project and comes with one click', async ({
  app,
}) => {
  await openMine(app);
  await expect(byId(app, 'popover.shapes')).toContainText('Yine kullanmak istediğin bir nesneyi');
  // It is not dead: it says what is missing.
  await expect(byId(app, 'myShapes.keep')).toHaveAttribute('aria-disabled', 'true');
  await byId(app, 'myShapes.keep').click({ force: true });
  await expect(app.getByRole('status')).toContainText('Önce bir nesne seç');

  await selectAll(app);
  await byId(app, 'myShapes.keep').click();
  await expect(app.getByRole('status')).toContainText('"Küp" artık Şekillerim\'de');
  await expect(nameField(app)).toBeFocused();
  await app.keyboard.type('Masa ayağı');
  await app.keyboard.press('Enter');
  await expect(shapes(app)).toHaveText(['Masa ayağı']);

  await restart(app);
  await openMine(app);
  await expect(shapes(app)).toHaveText(['Masa ayağı']);
  await expect(shapes(app).locator('img')).toBeVisible();
  expect(await opacity(shapes(app).locator('img'))).toEqual([255, 0]);

  // Many people click twice.
  await shapes(app).dblclick();
  await expect(byId(app, 'popover.shapes')).toHaveCount(0);
  await settle(app);
  expect(await names(app)).toEqual(['shape.cube', 'Masa ayağı']);
  const [cube, added] = await getObjects(app);
  expect(added?.boundsMin[2]).toBe(0);
  const beside = [0, 1].some(
    (axis) =>
      (added?.boundsMin[axis] ?? 0) >= (cube?.boundsMax[axis] ?? 0) ||
      (added?.boundsMax[axis] ?? 0) <= (cube?.boundsMin[axis] ?? 0),
  );
  expect(beside).toBe(true);

  await undo(app);
  expect(await names(app)).toEqual(['shape.cube']);
});

test('a group comes back as a group, with its hole', async ({ app }) => {
  await execute(app, {
    name: 'object.add',
    params: {
      shape: { kind: 'cylinder', radius: 0.3, height: 3, segments: 24 },
      position: [0, 0, -1],
    },
  });
  const [cube, cylinder] = (await getObjects(app)).map(({ id }) => id);
  if (cube === undefined || cylinder === undefined) throw new Error('Two objects expected');
  await execute(app, { name: 'object.setHole', params: { objects: [cylinder], hole: true } });
  await execute(app, {
    name: 'group.create',
    params: { objects: [cube, cylinder], text: 'Somun' },
  });
  await selectAll(app);

  await app.keyboard.press('Control+Digit0');
  await expect(nameField(app)).toHaveValue('Somun');
  await app.keyboard.press('Enter');
  await shapes(app).click();
  await expect(byId(app, 'popover.shapes')).toHaveCount(0);
  await settle(app);
  const all = await getObjects(app);
  expect(all.map(({ hole }) => hole)).toEqual([false, true, false, true]);
  expect(new Set(all.map(({ group }) => group)).size).toBe(2);
  await expect(byId(app, 'panel.scene').getByText('Somun')).toHaveCount(2);
});

test('a name counts as soon as it is typed, and Escape takes it back', async ({ app }) => {
  await selectAll(app);
  await app.keyboard.press('Control+Digit0');
  await nameField(app).fill('Tekerlek');
  // Beside the window, without Enter.
  await byId(app, 'viewport.canvas').click({ position: { x: 600, y: 560 } });
  await expect(byId(app, 'popover.shapes')).toHaveCount(0);

  await app.keyboard.press('Shift+Digit0');
  await expect(shapes(app)).toHaveText(['Tekerlek']);
  await shapes(app).hover();
  await byId(app, 'myShapes.rename').click();
  await nameField(app).fill('Yanlış');
  await app.keyboard.press('Escape');
  await expect(shapes(app)).toHaveText(['Tekerlek']);
  await app.keyboard.press('Escape');
  await expect(byId(app, 'popover.shapes')).toHaveCount(0);
});

test('two shapes of the same name do not get into each other’s way', async ({ app }) => {
  await keep(app, 'Vida');
  await keep(app, 'Vida');
  await expect(shapes(app)).toHaveText(['Vida', 'Vida 2']);
});

test('deletes a shape only after a question', async ({ app }) => {
  await keep(app, 'Vida');
  await keep(app, 'Dişli');
  await shapes(app).filter({ hasText: 'Dişli' }).hover();
  await byId(app, 'myShapes.remove').first().click();
  await expect(byId(app, 'myShapes.remove.no')).toBeFocused();
  await app.keyboard.press('Enter');
  await expect(shapes(app)).toHaveText(['Dişli', 'Vida']);

  await shapes(app).filter({ hasText: 'Dişli' }).hover();
  await byId(app, 'myShapes.remove').first().click();
  await byId(app, 'myShapes.remove.yes').click();
  // The question stays until the file is gone.
  await expect(byId(app, 'myShapes.remove.yes')).toHaveCount(0);
  await expect(shapes(app)).toHaveText(['Vida']);

  await restart(app);
  await openMine(app);
  await expect(shapes(app)).toHaveText(['Vida']);
});

test('a damaged file says so and does not get in the way of the others', async ({ app }) => {
  await (
    await getPlatform(app)
  ).evaluate(({ savedShapes }) => savedShapes.add('Bozuk', new Uint8Array([80, 75, 3, 4, 9])));
  await keep(app, 'Sağlam');
  await expect(shapes(app)).toHaveText(['BozukAçılamıyor', 'Sağlam']);
  await shapes(app).first().click();
  await expect(app.getByRole('status')).toContainText('"Bozuk" açılamadı');
  expect(await names(app)).toEqual(['shape.cube']);

  await shapes(app).last().click();
  await expect.poll(() => names(app)).toEqual(['shape.cube', 'Sağlam']);
});

test('works with the keyboard alone', async ({ app }) => {
  await keep(app, 'Vida');
  await app.keyboard.press('Escape');
  await app.keyboard.press('Shift+Digit0');
  await expect(byId(app, 'popover.shapes')).toBeFocused();
  for (const id of ['addStar', 'addGear', 'addScrew', 'addNut'].map((tool) => `tool.${tool}`)) {
    await app.keyboard.press('Tab');
    await expect(byId(app, id)).toBeFocused();
  }
  // The window opens where it was left.
  await app.keyboard.press('Tab');
  await expect(byId(app, 'shapeSections.mine')).toBeFocused();
  await app.keyboard.press('Tab');
  await expect(byId(app, 'myShapes.keep')).toBeFocused();
  await app.keyboard.press('Tab');
  await expect(shapes(app)).toBeFocused();
  await app.keyboard.press('Enter');
  await expect.poll(() => names(app)).toEqual(['shape.cube', 'Vida']);

  await app.keyboard.press('Shift+Digit0');
  await expect(byId(app, 'popover.shapes')).toBeVisible();
  await app.keyboard.press('Shift+Digit0');
  await expect(byId(app, 'popover.shapes')).toHaveCount(0);
});

test.describe('with many shapes, in a small window', () => {
  test.use({
    settings: { level: 'advanced', language: 'en' },
    viewport: { width: 1280, height: 720 },
  });

  test('the window leaves the strip at the bottom free and can be scrolled', async ({ app }) => {
    await keep(app, 'Screw 10');
    const platform = await getPlatform(app);
    await platform.evaluate(async (platform) => {
      const [screw] = await platform.savedShapes.list();
      if (!screw) throw new Error('No shape');
      const { bytes } = await platform.readFile(screw);
      for (let number = 1; number < 10; number += 1) {
        await platform.savedShapes.add(`Screw ${String(number)}`, bytes);
      }
    });
    await app.keyboard.press('Escape');
    await byId(app, 'tool.moreShapes').click();
    // In the order in which people count.
    await expect(shapes(app)).toHaveText(
      Array.from({ length: 10 }, (_, index) => `Screw ${String(index + 1)}`),
    );
    await expect(shapes(app).last().locator('img')).toBeAttached();
    const place = await byId(app, 'popover.shapes').boundingBox();
    const strip = await app.getByRole('contentinfo').boundingBox();
    expect(place && place.y >= 0).toBe(true);
    expect(place && strip && place.y + place.height <= strip.y).toBe(true);

    await shapes(app).last().click();
    await expect.poll(() => names(app)).toEqual(['shape.cube', 'Screw 10']);
  });
});
