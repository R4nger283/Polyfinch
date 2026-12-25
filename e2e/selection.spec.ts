import type { Page } from '@playwright/test';
import { byId, colorDistance, execute, getObjects, pagePoint, settle, viewColors } from './app';
import { expect, test } from './test';

/** Three cubes in a row, seen from the front; 1 is the one the app starts with. */
async function threeCubes(app: Page) {
  for (const x of [-3, 3]) {
    const position: [number, number, number] = [x, 0, 0];
    await execute(app, {
      name: 'object.add',
      params: { shape: { kind: 'cube', size: 1 }, position },
    });
  }
  await execute(app, { name: 'selection.set', params: { objects: [] } });
  await byId(app, 'view.front').click();
  await byId(app, 'nav.showAll').click();
  await settle(app);
}

/** x of every selected cube, from left to right. */
const selected = async (app: Page) =>
  (await getObjects(app))
    .filter((object) => object.selected)
    .map((object) => object.transform.position[0])
    .sort((a, b) => a - b);

async function clickAt(app: Page, at: number[], modifiers: ('Shift' | 'Control')[] = []) {
  const { x, y } = await pagePoint(app, at);
  for (const key of modifiers) await app.keyboard.down(key);
  await app.mouse.click(x, y);
  for (const key of modifiers) await app.keyboard.up(key);
}

async function drawBox(app: Page, from: number[], to: number[], finish = true) {
  const [a, b] = [await pagePoint(app, from), await pagePoint(app, to)];
  await app.mouse.move(a.x, a.y);
  await app.mouse.down();
  await app.mouse.move(b.x, b.y, { steps: 5 });
  if (finish) await app.mouse.up();
}

test('a click selects exactly what is under the pointer', async ({ app }) => {
  await threeCubes(app);
  await clickAt(app, [0, -0.5, 0.5]);
  expect(await selected(app)).toEqual([0]);
  // Just inside and just outside of the outer edge of the left cube.
  await clickAt(app, [-3.45, -0.5, 0.5]);
  expect(await selected(app)).toEqual([-3]);
  await clickAt(app, [-3.55, -0.5, 0.5]);
  expect(await selected(app)).toEqual([]);

  await clickAt(app, [3, -0.5, 0.5]);
  await clickAt(app, [0, -0.5, 0.5], ['Shift']);
  await clickAt(app, [-3, -0.5, 0.5], ['Control']);
  expect(await selected(app)).toEqual([-3, 0, 3]);
  await clickAt(app, [0, -0.5, 0.5], ['Shift']);
  expect(await selected(app)).toEqual([-3, 3]);
  // Missing with Shift held must not lose the selection.
  await clickAt(app, [1.5, -0.5, 0.5], ['Shift']);
  expect(await selected(app)).toEqual([-3, 3]);
});

test('the nearer of two objects behind each other is selected', async ({ app }) => {
  await threeCubes(app);
  await byId(app, 'view.right').click();
  await settle(app);
  await clickAt(app, [3.5, 0, 0.5]);
  expect(await selected(app)).toEqual([3]);
});

test('a box selects what it touches; Shift adds and Ctrl removes', async ({ app }) => {
  await threeCubes(app);
  const box = app.locator('.selection-box');
  await drawBox(app, [-3.2, -0.5, 1.3], [0.1, -0.5, 0.6], false);
  await expect(box).toBeVisible();
  await app.mouse.up();
  await expect(box).toHaveCount(0);
  expect(await selected(app)).toEqual([-3, 0]);

  await app.keyboard.down('Shift');
  await drawBox(app, [2, -0.5, 0.2], [2.8, -0.5, 0.7]);
  await app.keyboard.up('Shift');
  expect(await selected(app)).toEqual([-3, 0, 3]);
  await app.keyboard.down('Control');
  await drawBox(app, [-1, -0.5, 1.3], [1, -0.5, 0.7]);
  await app.keyboard.up('Control');
  expect(await selected(app)).toEqual([-3, 3]);

  await drawBox(app, [1, -0.5, 1.3], [2, -0.5, 0.2]);
  expect(await selected(app)).toEqual([]);
});

test('Esc, the right button and losing the window cancel the box', async ({ app }) => {
  await threeCubes(app);
  await clickAt(app, [0, -0.5, 0.5]);
  const box = app.locator('.selection-box');
  const cancels = [
    () => app.keyboard.press('Escape'),
    () => app.mouse.down({ button: 'right' }),
    () => app.evaluate(() => window.dispatchEvent(new Event('blur'))),
  ];
  for (const cancel of cancels) {
    await drawBox(app, [2, -0.5, 1.3], [4, -0.5, 0.2], false);
    await expect(box).toBeVisible();
    await cancel();
    await expect(box).toHaveCount(0);
    await app.mouse.up();
    await app.mouse.up({ button: 'right' });
    expect(await selected(app)).toEqual([0]);
  }
});

test('the scene list selects, too, and shows what is selected', async ({ app }) => {
  await threeCubes(app);
  const rows = byId(app, 'panel.scene').locator('li .list-row');
  await rows.nth(1).click();
  expect(await selected(app)).toEqual([-3]);
  await rows.nth(0).click({ modifiers: ['Shift'] });
  expect(await selected(app)).toEqual([-3, 0]);
  await expect(byId(app, 'panel.scene').locator('[aria-pressed="true"]')).toHaveCount(2);
  await expect(byId(app, 'panel.properties')).toContainText('2 nesne seçili');
  await rows.nth(1).click({ modifiers: ['Control'] });
  await rows.nth(0).click();
  expect(await selected(app)).toEqual([0]);

  // Not between the cubes: an arrow of the selected one is there.
  await clickAt(app, [1.5, -0.5, 1.2]);
  await expect(byId(app, 'panel.properties')).toContainText('bir nesne seç');
});

test('a selected object has an outline', async ({ app }) => {
  await threeCubes(app);
  const edge = async () => {
    const box = await byId(app, 'viewport.canvas').boundingBox();
    const { x, y } = await pagePoint(app, [-0.5, -0.5, 0.5]);
    if (!box) throw new Error('no 3D view');
    // Two pixels to the left of the middle cube's left edge.
    const place = { x: (x - box.x - 1) / box.width, y: (y - box.y) / box.height };
    const [color] = await viewColors(app, [place]);
    return color ?? ([0, 0, 0] as const);
  };
  const before = await edge();
  await clickAt(app, [0, -0.5, 0.5]);
  await settle(app);
  const [red, green, blue] = await edge();
  expect(colorDistance([...before], [red, green, blue])).toBeGreaterThan(30);
  // Orange: much red, little blue.
  expect(red - blue).toBeGreaterThan(50);
  expect(red).toBeGreaterThan(green);
});
