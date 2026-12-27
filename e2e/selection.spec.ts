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
  await expect(box).toBeHidden();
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

// The tests run with "reduced motion", where the box once stood still for as long as the pointer moved.
test('the box is drawn in the same frame as the pointer, and ends where it stops', async ({
  app,
}) => {
  await threeCubes(app);
  const point = await pagePoint(app, [-3.2, -0.5, 1.3]);
  const [x, y] = [Math.round(point.x), Math.round(point.y)];
  await app.mouse.move(x, y);
  await app.mouse.down();
  await app.mouse.move(x + 10, y + 10);
  await app.evaluate(() => {
    const counted = window as unknown as { moves: number; late: number };
    Object.assign(counted, { moves: 0, late: 0 });
    window.addEventListener('pointermove', ({ clientX }) => {
      const box = document.querySelector('.selection-box')?.getBoundingClientRect();
      counted.moves += 1;
      if (Math.abs((box?.right ?? 0) - clientX) > 1) counted.late += 1;
    });
  });
  // One for each frame, as a real pointer does: WebKit would take them all in two frames, and one
  // of those may be left out.
  for (let step = 1; step <= 40; step += 1) {
    await app.mouse.move(x + 10 + step * 5, y + 10 + step * 2);
    await app.evaluate(() => new Promise(requestAnimationFrame));
  }
  const { moves, late } = await app.evaluate(() => {
    const counted = window as unknown as { moves: number; late: number };
    return { moves: counted.moves, late: counted.late };
  });
  expect(moves).toBeGreaterThan(20);
  expect(late, 'some are left out on purpose, see followPointer.ts').toBeLessThan(moves / 4);

  for (const steps of [1, 2, 3, 9, 10, 11]) {
    const [width, height] = [210 + steps * 9, 110 + steps * 7];
    await app.mouse.move(x + width, y + height, { steps });
    const box = app.locator('.selection-box');
    const near = (value: number): unknown => expect.closeTo(value, 0);
    await expect
      .poll(() => box.boundingBox())
      .toEqual({ x: near(x), y: near(y), width: near(width), height: near(height) });
  }
  await app.mouse.up();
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
    await expect(box).toBeHidden();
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
