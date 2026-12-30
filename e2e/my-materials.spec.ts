import type { Page } from '@playwright/test';
import {
  byId,
  execute,
  getEditInfo,
  getObjects,
  getPlatform,
  pagePoint,
  settle,
  undo,
  viewFrom,
  waitForApp,
} from './app';
import { expect, test } from './test';

const kept = (app: Page) => byId(app, 'myMaterials.paint');
const nameField = (app: Page) => byId(app, 'myMaterials.name');
const status = (app: Page) => app.getByRole('status');
const names = (app: Page) =>
  app.evaluate(() =>
    window.__polyfinch!.session.materials().map(({ name }) => name.custom ?? name.key),
  );
const looks = (app: Page) =>
  app.evaluate(() =>
    window.__polyfinch!.session.materials().map(({ look: { color, texture } }) => ({
      color,
      width: texture && Math.round(texture.size[0] * 1000) / 1000,
    })),
  );
const steps = (app: Page) => app.evaluate(() => window.__polyfinch!.session.steps().done.length);

async function select(app: Page, objects: number[]) {
  await execute(app, { name: 'selection.set', params: { objects } });
}
async function first(app: Page): Promise<number> {
  const [object] = await getObjects(app);
  if (!object) throw new Error('No object');
  return object.id;
}

/** Keeps the material of the first object under this name. */
async function keep(app: Page, name: string) {
  await select(app, [await first(app)]);
  await byId(app, 'tool.keepMaterial').click();
  await nameField(app).fill(name);
  await app.keyboard.press('Enter');
  await expect(kept(app).filter({ hasText: name }).first()).toBeVisible();
}

async function paintRed(app: Page) {
  const objects = [await first(app)];
  await execute(app, {
    name: 'object.setMaterial',
    params: { objects, paint: { change: { color: '#c0392b', roughness: 0.9 } } },
  });
}
async function paintBrick(app: Page) {
  const objects = [await first(app)];
  await execute(app, {
    name: 'object.setMaterial',
    params: { objects, paint: { pattern: 'brick' } },
  });
}

/** Another project, in which nothing is painted. */
async function restart(app: Page) {
  app.once('dialog', (dialog) => void dialog.accept());
  await app.reload();
  await waitForApp(app);
  // It asks about the work that was left; deleting it takes two clicks.
  await byId(app, 'recovery.remove').click();
  await byId(app, 'recovery.remove').click();
  await expect(byId(app, 'dialog.recovery')).toHaveCount(0);
}

/** Whether the small picture shows something in its middle and nothing in its corner. */
const opacity = (picture: ReturnType<typeof byId>) =>
  picture.evaluate((image: HTMLImageElement) => {
    const canvas = document.createElement('canvas');
    canvas.width = image.naturalWidth;
    canvas.height = image.naturalHeight;
    const context = canvas.getContext('2d');
    context?.drawImage(image, 0, 0);
    const at = (x: number, y: number) => context?.getImageData(x, y, 1, 1).data[3];
    return [canvas.width, at(canvas.width / 2, canvas.height / 2), at(0, 0)];
  });

test('a material with a picture comes into another project in one step', async ({ app }) => {
  await paintBrick(app);
  const before = await looks(app);
  await select(app, [await first(app)]);
  await byId(app, 'tool.keepMaterial').click();
  await expect(status(app)).toContainText("artık Malzemelerim'de");
  await expect(nameField(app)).toBeFocused();
  await app.keyboard.type('Bahçe duvarı');
  await app.keyboard.press('Enter');
  await expect(kept(app)).toHaveText(['Bahçe duvarı']);

  await restart(app);
  expect(await names(app)).toEqual([]);
  await select(app, [await first(app)]);
  await expect(kept(app)).toHaveText(['Bahçe duvarı']);
  await expect(kept(app).locator('img')).toBeVisible();
  expect(await opacity(kept(app).locator('img'))).toEqual([64, 255, 0]);

  const old = await steps(app);
  await kept(app).click();
  await expect.poll(() => names(app)).toEqual(['Bahçe duvarı']);
  expect(await looks(app)).toEqual(before);
  expect(await steps(app)).toBe(old + 1);
  await expect(kept(app)).toHaveAttribute('aria-pressed', 'true');
  await undo(app);
  expect(await names(app)).toEqual([]);
});

test('pulled onto the model it paints what it is dropped on', async ({ app }) => {
  await paintRed(app);
  await keep(app, 'Kiremit');
  const objects = [await first(app)];
  await execute(app, { name: 'object.setMaterial', params: { objects, paint: 'plain' } });
  expect(await names(app)).toEqual([]);
  await viewFrom(app, 'top');
  const pull = async () => {
    const row = (await kept(app).boundingBox())!;
    await app.mouse.move(row.x + 40, row.y + row.height / 2);
    await app.mouse.down();
    const { x, y } = await pagePoint(app, [0.3, 0.3, 1]);
    await app.mouse.move(x, y, { steps: 6 });
  };
  await pull();
  // It can be seen before the button is let go.
  await expect.poll(() => names(app)).toEqual(['Kiremit']);
  await app.keyboard.press('Escape');
  await settle(app);
  expect(await names(app)).toEqual([]);
  await app.mouse.up();

  await pull();
  await app.mouse.up();
  await expect.poll(() => names(app)).toEqual(['Kiremit']);
  expect((await looks(app))[0]?.color).toBe('#c0392b');
  await undo(app);
  expect(await names(app)).toEqual([]);
});

test('without a material of its own there is nothing to keep, and it says so', async ({ app }) => {
  await select(app, [await first(app)]);
  await app.keyboard.press('Control+F3');
  await expect(status(app)).toContainText('Saklanacak bir malzeme yok');
  await select(app, []);
  await app.keyboard.press('Control+F3');
  await expect(status(app)).toContainText('Önce bir nesne seç');
});

test('gets another name, and is deleted only after a question', async ({ app }) => {
  await paintRed(app);
  await keep(app, 'Kiremit');
  await keep(app, 'Kiremit');
  await expect(kept(app)).toHaveText(['Kiremit', 'Kiremit 2']);

  await byId(app, 'myMaterials.rename').last().click();
  await nameField(app).fill('Yanlış');
  await app.keyboard.press('Escape');
  await expect(kept(app)).toHaveText(['Kiremit', 'Kiremit 2']);
  await byId(app, 'myMaterials.rename').last().click();
  await nameField(app).fill('Çatı');
  await app.keyboard.press('Enter');
  await expect(kept(app)).toHaveText(['Çatı', 'Kiremit']);

  // With the mouse the focus never stays on a button.
  await byId(app, 'myMaterials.remove').first().press('Enter');
  await expect(byId(app, 'myMaterials.remove.no')).toBeFocused();
  await app.keyboard.press('Enter');
  await expect(kept(app)).toHaveText(['Çatı', 'Kiremit']);
  await byId(app, 'myMaterials.remove').first().click();
  await byId(app, 'myMaterials.remove.yes').click();
  await expect(kept(app)).toHaveText(['Kiremit']);
  // What is painted with it stays as it is.
  expect((await looks(app))[0]?.color).toBe('#c0392b');
});

test('a damaged file says so and does not break the window', async ({ app }) => {
  const platform = await getPlatform(app);
  await platform.evaluate(({ savedMaterials }) =>
    savedMaterials.add('Bozuk', new Uint8Array([80, 75, 3, 4, 9])),
  );
  await paintRed(app);
  await keep(app, 'Sağlam');
  await expect(kept(app)).toHaveText(['BozukAçılamıyor', 'Sağlam']);
  await kept(app).first().click();
  await expect(status(app)).toContainText('"Bozuk" açılamadı');
  await kept(app).last().click();
  await expect.poll(() => names(app)).toContain('Sağlam');
});

test.describe('in the advanced mode, in English', () => {
  test.use({ settings: { level: 'advanced', language: 'en' } });

  test('the selected faces get it while an object is edited', async ({ app }) => {
    await paintRed(app);
    await keep(app, 'Tile');
    const object = await first(app);
    await execute(app, {
      name: 'object.setMaterial',
      params: { objects: [object], paint: 'plain' },
    });
    await execute(app, { name: 'edit.start', params: { object, kind: 'faces' } });
    await execute(app, { name: 'edit.select', params: { elements: { faces: [0, 1] } } });
    await kept(app).click();
    await expect.poll(() => names(app)).toEqual(['Tile']);
    expect((await getEditInfo(app))?.materials).toHaveLength(1);
    const [cube] = await getObjects(app);
    expect(cube?.materials).toHaveLength(2);
  });
});
