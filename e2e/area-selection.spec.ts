import type { Page } from '@playwright/test';
import {
  byId,
  execute,
  getCamera,
  getEditInfo,
  getObjects,
  pagePoint,
  settle,
  undo,
  type AppWindow,
} from './app';
import { expect, test } from './test';

test.use({ settings: { level: 'advanced' } });

const outline = (app: Page) => byId(app, 'viewport.outline');
const brush = (app: Page) => byId(app, 'viewport.brush');

/** Three cubes in a row, seen from the front; the middle one is the one the app starts with. */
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

const parts = async (app: Page) => (await getEditInfo(app))?.selected;
const steps = (app: Page) =>
  app.evaluate(() => (window as unknown as AppWindow).__polyfinch.session.steps().done.length);

/** Goes through places of the model with the button down. */
async function draw(app: Page, places: number[][], finish = true) {
  for (const [index, place] of places.entries()) {
    const { x, y } = await pagePoint(app, place);
    await app.mouse.move(x, y, { steps: index === 0 ? 1 : 4 });
    if (index === 0) await app.mouse.down();
  }
  if (finish) await app.mouse.up();
  await settle(app);
}

/** A bent line around the cube at `x`, as seen from the front. */
const around = (x: number) =>
  [
    [-0.9, -0.3],
    [-0.8, 1.3],
    [0.1, 1.6],
    [0.9, 1.2],
    [0.8, -0.4],
  ].map(([aside = 0, up = 0]) => [x + aside, -0.5, up]);

async function withKey(app: Page, key: 'Shift' | 'Control', action: () => Promise<void>) {
  await app.keyboard.down(key);
  await action();
  await app.keyboard.up(key);
  await settle(app);
}

test('a drawn line selects the object that it goes around', async ({ app }) => {
  await threeCubes(app);
  await app.keyboard.press('z');
  await expect(byId(app, 'tool.lassoSelect')).toHaveAttribute('aria-pressed', 'true');
  await expect(byId(app, 'tool.select')).toHaveAttribute('aria-pressed', 'true');

  await draw(app, around(-3), false);
  await expect(outline(app)).toBeVisible();
  expect(await selected(app)).toEqual([]);
  await app.mouse.up();
  await expect(outline(app)).toHaveCount(0);
  expect(await selected(app)).toEqual([-3]);

  await withKey(app, 'Shift', () => draw(app, around(3)));
  expect(await selected(app)).toEqual([-3, 3]);
  await withKey(app, 'Control', () => draw(app, around(-3)));
  expect(await selected(app)).toEqual([3]);

  // A click still selects what is under the pointer, and the same key goes back to the box.
  const middle = await pagePoint(app, [0.2, -0.5, 0.4]);
  await app.mouse.click(middle.x, middle.y);
  expect(await selected(app)).toEqual([0]);
  await app.keyboard.press('z');
  await draw(app, around(3), false);
  await expect(outline(app)).toHaveCount(0);
  await expect(app.locator('.selection-box')).toBeVisible();
  await app.mouse.up();
});

test('the brush selects whatever it is moved over, in one step', async ({ app }) => {
  await threeCubes(app);
  await app.keyboard.press('Shift+Z');
  const before = await steps(app);
  const way = [
    [-3, -0.5, 0.5],
    [-1.5, -0.5, 0.6],
    [0, -0.5, 0.5],
  ];
  await draw(app, way, false);
  await expect(brush(app)).toHaveAttribute('data-pressed', 'true');
  // Seen while it is still pressed.
  expect(await selected(app)).toEqual([-3, 0]);
  await app.mouse.up();
  expect(await selected(app)).toEqual([-3, 0]);
  expect(await steps(app)).toBeLessThanOrEqual(before + 1);

  await withKey(app, 'Control', () => draw(app, [[-3, -0.5, 0.5]]));
  expect(await selected(app)).toEqual([0]);
  await withKey(app, 'Shift', () => draw(app, [[3, -0.5, 0.5]]));
  expect(await selected(app)).toEqual([0, 3]);
  // Beside everything it lets go.
  await draw(app, [[1.5, -0.5, 1.6]]);
  expect(await selected(app)).toEqual([]);
});

test('Esc, the right button and losing the window bring the selection back', async ({ app }) => {
  await threeCubes(app);
  const middle = await pagePoint(app, [0.2, -0.5, 0.4]);
  await app.mouse.click(middle.x, middle.y);
  const cancels = [
    () => app.keyboard.press('Escape'),
    () => app.mouse.down({ button: 'right' }),
    () => app.evaluate(() => window.dispatchEvent(new Event('blur'))),
  ];
  for (const key of ['z', 'Shift+Z']) {
    await app.keyboard.press(key);
    for (const cancel of cancels) {
      await draw(app, [...around(3), [3, -0.5, 0.5]], false);
      if (key !== 'z') expect(await selected(app)).toEqual([3]);
      await cancel();
      await app.mouse.up();
      await app.mouse.up({ button: 'right' });
      await settle(app);
      await expect(outline(app)).toHaveCount(0);
      expect(await selected(app)).toEqual([0]);
    }
  }
});

test('the brush is seen before it is pressed; the wheel and a field change it', async ({ app }) => {
  await byId(app, 'tool.select').click();
  const button = byId(app, 'tool.brushSelect');
  const place = await button.boundingBox();
  await button.click();
  // The field that appears must not push the button away from the pointer.
  await expect(byId(app, 'brush.size')).toBeVisible();
  expect((await button.boundingBox())?.y).toBe(place?.y);
  const canvas = await byId(app, 'viewport.canvas').boundingBox();
  if (!canvas) throw new Error('no view');
  await app.mouse.move(canvas.x + 300, canvas.y + 300);
  const circle = brush(app).locator('circle').last();
  await expect(circle).toHaveAttribute('r', '30');
  await expect(circle).toHaveAttribute('cx', '300');
  await expect(brush(app)).toHaveAttribute('data-pressed', 'false');

  const camera = await getCamera(app);
  await app.mouse.wheel(0, -100);
  await expect(byId(app, 'brush.size')).toHaveValue('70 px');
  expect(await getCamera(app)).toEqual(camera);
  // With Ctrl the wheel still brings the model closer.
  await withKey(app, 'Control', () => app.mouse.wheel(0, -100));
  expect((await getCamera(app)).distance).toBeLessThan(camera.distance);

  await byId(app, 'brush.size').fill('120');
  await app.keyboard.press('Enter');
  await app.mouse.move(canvas.x + 300, canvas.y + 300);
  await expect(circle).toHaveAttribute('r', '60');
  await byId(app, 'brush.size').fill('9999');
  await app.keyboard.press('Enter');
  await expect(byId(app, 'brush.size')).toHaveValue('500 px');

  // Kept for the next time.
  await expect
    .poll(() => app.evaluate(() => localStorage.getItem('polyfinch.settings')))
    .toContain('"brushSize": 500');
});

test.describe('parts of an object', () => {
  const all = [
    [-1.2, -1.2, -0.6],
    [1.2, -1.2, -0.6],
    [1.2, 1.2, 1.6],
    [-1.2, 1.2, 1.6],
  ];

  test('the line takes what is seen, and with X-ray also what is hidden', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await app.keyboard.press('z');
    await draw(app, all);
    expect(await parts(app)).toBe(3);
    await app.keyboard.press('x');
    await draw(app, all);
    expect(await parts(app)).toBe(6);
    await app.keyboard.press('x');
    // Beside the object: nothing.
    const place = await pagePoint(app, [0, 0, 0.5]);
    await app.mouse.move(place.x + 160, place.y - 180);
    await app.mouse.down();
    await app.mouse.move(place.x + 200, place.y - 180);
    await app.mouse.move(place.x + 200, place.y - 160);
    await app.mouse.up();
    expect(await parts(app)).toBe(0);
  });

  test('the brush takes faces, adds, takes away and is undone in one step', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await app.keyboard.press('Shift+Z');
    const [front, right, top] = [
      [0.1, -0.5, 0.4],
      [0.5, 0.1, 0.4],
      [0.1, 0.1, 1],
    ] as const;
    await draw(app, [[...front]]);
    expect(await parts(app)).toBe(1);
    await draw(app, [[...front], [...right]]);
    expect(await parts(app)).toBe(2);
    await withKey(app, 'Shift', () => draw(app, [[...top]]));
    expect(await parts(app)).toBe(3);
    await withKey(app, 'Control', () => draw(app, [[...right], [...top]]));
    expect(await parts(app)).toBe(1);

    // Strokes are selections: one step together, like clicks and boxes.
    await undo(app);
    expect(await parts(app)).toBe(0);
  });

  test('the brush also works on points and edges, and looks through with X-ray', async ({
    app,
  }) => {
    await app.keyboard.press('1');
    await app.keyboard.press('Shift+Z');
    const corner = [0.5, -0.5, 1];
    const hidden = [-0.5, 0.5, 0];
    await draw(app, [corner]);
    expect(await parts(app)).toBe(1);
    await draw(app, [hidden]);
    expect(await parts(app)).toBe(0);
    await app.keyboard.press('x');
    await draw(app, [hidden]);
    expect(await parts(app)).toBe(1);
    await app.keyboard.press('x');

    await app.keyboard.press('2');
    await app.keyboard.press('Shift+Z');
    await app.keyboard.press('Shift+Z');
    await draw(app, [corner]);
    expect(await parts(app)).toBe(3);
  });
});

for (const language of ['tr', 'en'] as const) {
  test.describe(`in the smallest window, ${language}`, () => {
    test.use({ settings: { level: 'advanced', language } });

    test('the brush has room below the view and above it', async ({ app }) => {
      // The longest lines of hints.
      const hintsFit = async () => {
        const last = await app.locator('footer li').last().boundingBox();
        expect((last?.x ?? 1280) + (last?.width ?? 0)).toBeLessThanOrEqual(1280);
      };
      await app.keyboard.press('Shift+F6');
      await expect(byId(app, 'paintBrush.color')).toBeVisible();
      await hintsFit();
      await byId(app, 'mode.edit').click();
      await app.keyboard.press('Shift+Z');
      await hintsFit();
      // Two rows of switches: a third one would cover the model.
      const view = await byId(app, 'viewport.canvas').boundingBox();
      const field = await byId(app, 'brush.size').boundingBox();
      const bottom = (field?.y ?? 720) + (field?.height ?? 0) - (view?.y ?? 0);
      expect(bottom).toBeLessThan(120);
    });
  });
}

test('a click that slips is a click, and a straight line takes what it crosses', async ({
  app,
}) => {
  await threeCubes(app);
  await app.keyboard.press('z');
  const [left, right] = [
    await pagePoint(app, [-3, -0.5, 0.5]),
    await pagePoint(app, [3, -0.5, 0.5]),
  ];
  // Past the slack of a click, in a single movement.
  await app.mouse.move(left.x, left.y);
  await app.mouse.down();
  await app.mouse.move(left.x + 7, left.y);
  await app.mouse.up();
  await settle(app);
  expect(await selected(app)).toEqual([-3]);

  // Exactly level, from beside the middle cube through the right one.
  const start = (left.x + 3 * right.x) / 4;
  await app.mouse.move(start, right.y);
  await app.mouse.down();
  await app.mouse.move(right.x, right.y);
  await app.mouse.up();
  await settle(app);
  expect(await selected(app)).toEqual([3]);
});

test('the brush is nowhere while something else is done with the pointer', async ({ app }) => {
  await app.keyboard.press('Shift+Z');
  const { x, y } = await pagePoint(app, [0, 0, 0.5]);
  const place = { x: Math.round(x), y: Math.round(y) };
  const moveBy = async (x: number) => {
    await app.mouse.move(place.x + x, place.y + 150);
    await settle(app);
  };
  await moveBy(0);
  await expect(brush(app)).toBeVisible();
  await app.mouse.down({ button: 'middle' });
  await moveBy(40);
  await expect(brush(app)).toHaveCount(0);
  await app.mouse.up({ button: 'middle' });
  // Back as soon as the button is up, and where the pointer is.
  const view = await byId(app, 'viewport.canvas').boundingBox();
  const circle = brush(app).locator('circle').last();
  await expect(circle).toHaveAttribute('cx', String(place.x + 40 - (view?.x ?? 0)));

  await app.mouse.down();
  await app.keyboard.press('Escape');
  await moveBy(80);
  await expect(brush(app)).toHaveCount(0);
  await app.mouse.up();
  await expect(circle).toHaveAttribute('cx', String(place.x + 80 - (view?.x ?? 0)));
});

test.describe('beginners', () => {
  test.use({ settings: { level: 'basic' } });

  test('see the box only, until they find the brush in the search', async ({ app }) => {
    const buttons = [byId(app, 'tool.lassoSelect'), byId(app, 'tool.brushSelect')] as const;
    await byId(app, 'tool.select').click();
    await expect(buttons[1]).toHaveCount(0);

    await app.keyboard.press('Space');
    await byId(app, 'commands.query').fill('fırça');
    await app.keyboard.press('Enter');
    await expect(buttons[1]).toHaveAttribute('aria-pressed', 'true');
    await expect(buttons[0]).toBeVisible();
    await expect(byId(app, 'brush.size')).toBeVisible();
    await draw(app, [[0.2, -0.5, 0.4]]);
    expect(await selected(app)).toEqual([0]);

    // Another level changes nothing in the hand, and the way back is always there.
    await byId(app, 'level.switch').click();
    await expect(buttons[1]).toHaveAttribute('aria-pressed', 'true');
    await byId(app, 'level.switch').click();
    await buttons[1].click();
    await expect(buttons[1]).toHaveCount(0);
    await expect(byId(app, 'brush.size')).toHaveCount(0);
    await expect(byId(app, 'tool.select')).toHaveAttribute('aria-pressed', 'true');
  });
});
