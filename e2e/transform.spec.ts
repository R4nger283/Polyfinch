import type { Page } from '@playwright/test';
import type { ObjectInfo } from '../src/session';
import { byId, execute, getCamera, getObjects, pagePoint, settle, viewFrom } from './app';
import { eyePosition } from '../src/viewport/camera';
import { expect, test } from './test';

/** The starting cube: 1 m, standing on the ground in the middle. */
async function cube(app: Page): Promise<ObjectInfo> {
  const [first] = await getObjects(app);
  if (!first) throw new Error('no object');
  return first;
}
const position = async (app: Page) => (await cube(app)).transform.position;
const near = (values: readonly number[], digits = 1) =>
  values.map((value) => expect.closeTo(value, digits) as unknown);
const label = (app: Page) => byId(app, 'viewport.measure');
const undoIsIdle = (app: Page) => byId(app, 'edit.undo').getAttribute('aria-disabled');

async function selectCube(app: Page) {
  const { id } = await cube(app);
  await execute(app, { name: 'selection.set', params: { objects: [id] } });
  await settle(app);
}

/**
 * Presses at a point of the model. Not in the middle of a side: when the cube is selected, an arrow
 * passes there. Then moves to another point; the button stays down.
 */
async function pull(app: Page, from: number[], to: number[]) {
  const [a, b] = [await pagePoint(app, from), await pagePoint(app, to)];
  await app.mouse.move(a.x, a.y);
  await app.mouse.down();
  await app.mouse.move((a.x + b.x) / 2, (a.y + b.y) / 2, { steps: 3 });
  await app.mouse.move(b.x, b.y);
}

/** Pulls a handle by pixels, starting `length` pixels from the middle along a screen direction. */
async function pullHandle(app: Page, start: [number, number], by: [number, number]) {
  const middle = await pagePoint(app, [0, 0, 0.5]);
  const [x, y] = [middle.x + start[0], middle.y + start[1]];
  await app.mouse.move(x, y);
  await app.mouse.down();
  await app.mouse.move(x + by[0], y + by[1], { steps: 4 });
}

test('an object is dragged along the ground, in one step, also when it was not selected', async ({
  app,
}) => {
  await pull(app, [0, 0, 1], [0.8, -0.6, 1]);
  await expect(label(app)).toContainText('X');
  // WebKit knows only whole pixels, which are 5 mm here.
  await expect(label(app)).toContainText(/\b(79,[5-9]\d*|80(,[0-4]\d*)?) cm/);
  await app.mouse.up();
  await expect(label(app)).toHaveCount(0);
  expect(await position(app)).toEqual(near([0.8, -0.6, 0]));
  expect((await cube(app)).selected).toBe(true);

  await app.keyboard.press('Control+z');
  expect(await position(app)).toEqual([0, 0, 0]);
  await app.keyboard.press('Control+y');
  expect(await position(app)).toEqual(near([0.8, -0.6, 0]));
});

test('Esc, the right button and losing the window cancel without a trace', async ({ app }) => {
  await selectCube(app);
  await app.keyboard.press('Control+z');
  await execute(app, { name: 'selection.set', params: { objects: [(await cube(app)).id] } });
  const { undo } = await app.evaluate(() => {
    const { session } = (window as never as { __polyfinch: { session: never } }).__polyfinch;
    return (session as { history(): { undo: { name: string } | null } }).history();
  });
  expect(undo?.name).toBe('selection.set');

  const cancels = [
    () => app.keyboard.press('Escape'),
    () => app.mouse.down({ button: 'right' }),
    () => app.evaluate(() => window.dispatchEvent(new Event('blur'))),
  ];
  for (const cancel of cancels) {
    await pull(app, [0.3, -0.3, 1], [1.3, 0.7, 1]);
    expect(await position(app)).toEqual(near([1, 1, 0]));
    await cancel();
    expect(await position(app)).toEqual([0, 0, 0]);
    await expect(label(app)).toHaveCount(0);
    await app.mouse.up();
    await app.mouse.up({ button: 'right' });
    expect(await position(app)).toEqual([0, 0, 0]);
  }
  await byId(app, 'edit.undo').click();
  expect((await cube(app)).selected).toBe(false);
  expect(await undoIsIdle(app)).toBe('true');
});

test('arrows, X / Y / Z and typed numbers keep to one direction', async ({ app }) => {
  await selectCube(app);
  await byId(app, 'view.front').click();
  await settle(app);

  await pullHandle(app, [80, 0], [60, 45]);
  await app.mouse.up();
  let [x, y, z] = await position(app);
  expect(x).toBeGreaterThan(0.2);
  expect([y, z]).toEqual([0, 0]);
  await app.keyboard.press('Control+z');

  // Seen from the front the free movement goes sideways and up.
  await pull(app, [0.2, -0.5, 0.3], [0.7, -0.5, 0.7]);
  expect(await position(app)).toEqual(near([0.5, 0, 0.4]));
  await app.keyboard.press('z');
  [x, y, z] = await position(app);
  expect([x, y]).toEqual([0, 0]);
  expect(z).toBeCloseTo(0.4, 1);
  await expect(label(app)).toHaveText(/^Z (39|4\d)(,\d+)? cm$/);

  await app.keyboard.press('1');
  await app.keyboard.press(',');
  await app.keyboard.press('2');
  await app.keyboard.press('5');
  await expect(label(app)).toHaveText('Z 1,25 m');
  await app.keyboard.press('Enter');
  expect(await position(app)).toEqual([0, 0, 1.25]);
  await app.mouse.up();
  expect(await position(app)).toEqual([0, 0, 1.25]);

  await app.keyboard.press('g');
  expect(await position(app)).toEqual([0, 0, 0]);
  await byId(app, 'edit.undo').click();
  await byId(app, 'tool.dropToGround').click();
  expect(await position(app)).toEqual([0, 0, 0]);
});

test('other keys and the wheel do nothing in the middle of a drag', async ({ app }) => {
  await selectCube(app);
  const camera = await getCamera(app);
  await pull(app, [0.3, -0.3, 1], [1.3, -0.3, 1]);
  for (const key of ['Delete', 'Control+z', 'Control+d', 'e', 'Shift+Digit1']) {
    await app.keyboard.press(key);
  }
  await app.mouse.wheel(0, 300);
  expect(await getObjects(app)).toHaveLength(1);
  expect(await getCamera(app)).toEqual(camera);
  await app.mouse.up();
  expect(await position(app)).toEqual(near([1, 0, 0]));
  await expect(byId(app, 'tool.move')).toHaveAttribute('aria-pressed', 'true');
  await expect(app.getByRole('status')).toBeEmpty();
});

test('snapping gives round places; Ctrl turns it around for a moment', async ({ app }) => {
  const isRound = (value: number) => Math.abs(value * 100 - Math.round(value * 100)) < 1e-3;
  await pull(app, [0.3, -0.3, 1], [1.077, 0.033, 1]);
  expect((await position(app)).every(isRound)).toBe(false);
  await app.keyboard.down('Control');
  expect((await position(app)).every(isRound)).toBe(true);
  await app.keyboard.up('Control');
  expect((await position(app)).every(isRound)).toBe(false);
  await app.keyboard.press('Escape');
  await app.mouse.up();

  await byId(app, 'tool.snap').click();
  await expect(byId(app, 'tool.snap')).toHaveAttribute('aria-pressed', 'true');
  await pull(app, [0.3, -0.3, 1], [1.077, 0.033, 1]);
  await app.mouse.up();
  const place = await position(app);
  expect(place.every(isRound)).toBe(true);
  expect(place).not.toEqual([0, 0, 0]);
  await app.keyboard.press('s');
  await expect(byId(app, 'tool.snap')).toHaveAttribute('aria-pressed', 'false');
});

test('what is dragged docks at the corners, edges and faces of other things', async ({ app }) => {
  await execute(app, {
    name: 'object.add',
    params: { shape: { kind: 'cube', size: 1 }, position: [3, 0, 0] },
  });
  await execute(app, { name: 'selection.set', params: { objects: [] } });
  const mark = byId(app, 'viewport.dock');
  const drop = async (from: number[], to: number[]) => {
    await pull(app, from, to);
    await expect(mark).toBeVisible();
    await app.mouse.up();
    await expect(mark).toHaveCount(0);
    const place = await position(app);
    await app.keyboard.press('Control+z');
    return place;
  };

  await expect(byId(app, 'snapTo.corner')).toHaveCount(0);
  await app.keyboard.press('s');
  await app.getByText('Köşe', { exact: true }).click();
  // The corner next to the hand comes near to one of the other cube, and jumps onto it.
  expect(await drop([0.4, -0.4, 1], [2.43, -0.38, 1])).toEqual(near([2, 0, 0], 5));
  // Without anything near by it moves freely, not from place to place.
  await pull(app, [0.4, -0.4, 1], [1.4, -1.4, 1]);
  await expect(mark).toHaveCount(0);
  expect(await position(app)).toEqual(near([1, -1, 0]));
  await app.keyboard.press('Escape');
  await app.mouse.up();

  await app.getByText('Kenar', { exact: true }).click();
  // The middle of the front edge at the top.
  expect(await drop([0.4, -0.4, 1], [2.93, -0.38, 1])).toEqual(near([2.5, 0, 0], 5));

  await app.getByText('Yüz', { exact: true }).click();
  // It stands on what is seen where its base would be: here on the other cube.
  const eye = eyePosition(await getCamera(app));
  const onGround = (axis: 0 | 1, over: number) =>
    eye[axis] + ((over - eye[axis]) * eye[2]) / (eye[2] - 1);
  const [x, y] = [onGround(0, 3), onGround(1, 0.1)];
  expect(await drop([0.3, -0.3, 1], [0.3 + x, -0.3 + y, 1])).toEqual(near([3, 0.1, 1], 1));

  // Ctrl lets go of everything for a moment.
  await pull(app, [0.4, -0.4, 1], [2.43, -0.38, 1]);
  await app.keyboard.down('Control');
  await expect(mark).toHaveCount(0);
  await expect(app.locator('footer')).toContainText('yapışmadan');
  await app.keyboard.up('Control');
  await app.keyboard.press('Escape');
  await app.mouse.up();
});

test('the rings turn the object around its middle', async ({ app }) => {
  await selectCube(app);
  await app.keyboard.press('e');
  await byId(app, 'view.top').click();
  await settle(app);
  // A quarter of the ring, from the lower right to the upper right: counter-clockwise. Exactly to
  // the right the other two rings, seen from the side, would be just as near.
  await pullHandle(app, [55, 55], [0, -110]);
  await expect(label(app)).toHaveText(/^Z (89|90|91)(,\d)?°$/);
  await app.keyboard.press('4');
  await app.keyboard.press('5');
  await app.mouse.up();
  const { transform, boundsMin, boundsMax } = await cube(app);
  expect(transform.rotation).toEqual(near([0, 0, Math.sin(Math.PI / 8), Math.cos(Math.PI / 8)], 5));
  expect([boundsMin[2], boundsMax[2]]).toEqual(near([0, 1], 5));
  expect(boundsMax[0]).toBeCloseTo(Math.SQRT1_2, 4);
});

test('the cubes change the size, and the object stays on the ground', async ({ app }) => {
  await selectCube(app);
  await byId(app, 'tool.resize').click();
  await byId(app, 'view.front').click();
  await settle(app);
  await pullHandle(app, [0, 0], [60, -60]);
  await expect(label(app)).toHaveText(/^X .*Y .*Z /);
  await app.mouse.up();
  const { size, boundsMin } = await cube(app);
  expect(size[0]).toBeGreaterThan(1.5);
  expect(size[1]).toBeCloseTo(size[0], 5);
  expect(boundsMin[2]).toBeCloseTo(0, 6);

  await app.keyboard.press('Control+z');
  await pullHandle(app, [86, 0], [30, 0]);
  for (const key of ['2', '.', '5']) await app.keyboard.press(key);
  await app.mouse.up();
  expect((await cube(app)).size).toEqual(near([2.5, 1, 1], 5));
});

test('the select tool shows no handles and never moves anything', async ({ app }) => {
  await selectCube(app);
  await app.keyboard.press('q');
  await pull(app, [0.3, -0.3, 1], [1.3, 0.7, 1]);
  await expect(app.locator('.selection-box')).toBeVisible();
  await app.mouse.up();
  expect(await position(app)).toEqual([0, 0, 0]);
});

test('the strip at the bottom names the keys that work during a drag', async ({ app }) => {
  const strip = app.locator('footer');
  await expect(strip).toContainText('bir oku sürükle');
  await pull(app, [0.3, -0.3, 1], [1.3, -0.3, 1]);
  await expect(strip).toContainText('vazgeç');
  await expect(strip).toContainText('kilitle');
  await app.mouse.up();
  await expect(strip).toContainText('bir oku sürükle');
});

test('a click on a handle selects what is behind it, and nothing gets lost by it', async ({
  app,
}) => {
  const behind = await cube(app);
  const shape = { kind: 'cube', size: 0.2 } as const;
  await execute(app, { name: 'object.add', params: { shape, position: [2, -2, 0.3] } });
  await viewFrom(app, 'front');
  const selected = async () =>
    (await getObjects(app)).filter((object) => object.selected).map(({ id }) => id);
  const [small] = await selected();
  /** On the arrow that points upwards, above the small cube. */
  const clickOnArrow = async (x: number) => {
    const middle = await pagePoint(app, [x, -2, 0.4]);
    await app.mouse.click(middle.x, middle.y - 50);
  };
  await clickOnArrow(2);
  expect(await selected()).toEqual([small]);

  const offset = [-1.9, 0, 0] as [number, number, number];
  await execute(app, { name: 'object.move', params: { objects: [small!], offset } });
  await settle(app);
  await clickOnArrow(0.1);
  expect(await selected()).toEqual([behind.id]);
});
