import type { Page } from '@playwright/test';
import { byId, execute, getCamera, getEditInfo, pagePoint, settle } from './app';
import { expect, test } from './test';

/** The starting cube: 1 m, standing on the ground in the middle. Its front looks towards -Y. */
const LEFT_EDGE = [-0.5, -0.5, 0.5];
const RIGHT_EDGE = [0.5, -0.5, 0.5];
const WINDOW = [
  [-0.25, -0.5, 0.3],
  [0.2, -0.5, 0.3],
  [0.2, -0.5, 0.7],
  [-0.25, -0.5, 0.7],
];
const WHOLE = { points: 8, edges: 12, faces: 6 };

async function hover(app: Page, point: number[]) {
  const { x, y } = await pagePoint(app, point);
  await app.mouse.move(x, y, { steps: 6 });
  await settle(app);
}

/** With the way to it: the preview follows the pointer all the time. */
async function clickAt(app: Page, ...points: number[][]) {
  for (const point of points) {
    const { x, y } = await pagePoint(app, point);
    await app.mouse.move(x, y, { steps: 6 });
    await app.mouse.click(x, y);
  }
  await settle(app);
}

/** The number of places that are drawn so far. */
const places = (app: Page) => byId(app, 'viewport.knife').locator('.place');
const strip = (app: Page) => app.locator('footer');

test.beforeEach(async ({ app }) => {
  await app.keyboard.press('Tab');
  await app.keyboard.press('k');
  await expect(byId(app, 'tool.knife')).toHaveAttribute('aria-pressed', 'true');
});

test('cuts a face across, and one undo takes it back', async ({ app }) => {
  await expect(strip(app)).toContainText('kesimin başlayacağı yere');
  // Not exactly on the edges: the knife finds them by itself.
  await clickAt(app, [-0.49, -0.5, 0.5]);
  await expect(places(app)).toHaveCount(1);
  await expect(strip(app)).toContainText('sonraki nokta');
  await hover(app, [0.1, -0.5, 0.5]);
  await expect(byId(app, 'viewport.knife').locator('.next')).toHaveCount(1);
  await clickAt(app, [0.49, -0.5, 0.5]);
  await expect(strip(app)).toContainText('çift tık: kes');
  expect(await getEditInfo(app)).toMatchObject(WHOLE);
  await app.keyboard.press('Enter');
  // The new edge is selected, and the knife stays in the hand for the next cut.
  expect(await getEditInfo(app)).toMatchObject({
    faces: 7,
    points: 10,
    kind: 'edges',
    selected: 1,
  });
  await expect(places(app)).toHaveCount(0);
  await expect(byId(app, 'tool.knife')).toHaveAttribute('aria-pressed', 'true');

  await app.keyboard.press('Control+z');
  expect(await getEditInfo(app)).toMatchObject(WHOLE);
  await app.keyboard.press('Control+y');
  expect(await getEditInfo(app)).toMatchObject({ faces: 7 });
});

test('a double click cuts over several faces', async ({ app }) => {
  await clickAt(app, LEFT_EDGE);
  const end = await pagePoint(app, [0.5, 0.5, 0.5]);
  await app.mouse.dblclick(end.x, end.y);
  await settle(app);
  // The front and the right side.
  expect(await getEditInfo(app)).toMatchObject({ faces: 8, openEdges: 0, selected: 2 });
});

test('closes a window inside one face', async ({ app }) => {
  await clickAt(app, ...WINDOW);
  await expect(places(app)).toHaveCount(4);
  await hover(app, WINDOW[0] ?? []);
  await expect(strip(app)).toContainText('çizgiyi kapat ve kes');
  await clickAt(app, WINDOW[0] ?? []);
  // The window and the two faces that are left around it.
  expect(await getEditInfo(app)).toMatchObject({ faces: 8, openEdges: 0, selected: 4 });
  await app.keyboard.press('Control+z');
  expect(await getEditInfo(app)).toMatchObject(WHOLE);
});

test('Esc, the right button and undo take back one point each', async ({ app }) => {
  await clickAt(app, ...WINDOW);
  await app.keyboard.press('Escape');
  await expect(places(app)).toHaveCount(3);
  await app.keyboard.press('Control+z');
  await expect(places(app)).toHaveCount(2);
  const { x, y } = await pagePoint(app, [0, -0.5, 0.5]);
  await app.mouse.click(x, y, { button: 'right' });
  await expect(places(app)).toHaveCount(1);
  await expect(byId(app, 'roundMenu')).toHaveCount(0);
  await app.keyboard.press('Backspace');
  await expect(places(app)).toHaveCount(0);
  await expect(byId(app, 'tool.knife')).toHaveAttribute('aria-pressed', 'true');
  // With none left Esc puts the knife away.
  await app.keyboard.press('Escape');
  await expect(byId(app, 'tool.move')).toHaveAttribute('aria-pressed', 'true');
  await expect(byId(app, 'viewport.knife')).toHaveCount(0);
  expect(await getEditInfo(app)).toMatchObject(WHOLE);
});

test.describe('while a button has the focus', () => {
  /** Something is selected, so that a Delete that goes astray removes it. */
  async function drawOverSelected(app: Page) {
    await execute(app, { name: 'edit.selectBy', params: { by: 'all' } });
    await clickAt(app, LEFT_EDGE, [0, -0.5, 0.6], RIGHT_EDGE);
    await expect(places(app)).toHaveCount(3);
  }

  test('after a click on Undo, Delete and Enter belong to the cut', async ({ app }) => {
    await drawOverSelected(app);
    await byId(app, 'edit.undo').click();
    await expect(places(app)).toHaveCount(2);
    await app.keyboard.press('Delete');
    await expect(places(app)).toHaveCount(1);
    expect(await getEditInfo(app)).toMatchObject(WHOLE);
    await clickAt(app, RIGHT_EDGE);
    await byId(app, 'edit.undo').click();
    await clickAt(app, RIGHT_EDGE);
    await app.keyboard.press('Enter');
    expect(await getEditInfo(app)).toMatchObject({ faces: 7 });
  });

  test('a window that closes may leave it there', async ({ app }) => {
    await drawOverSelected(app);
    await byId(app, 'edit.undo').focus();
    await app.keyboard.press('Delete');
    await expect(places(app)).toHaveCount(2);
    expect(await getEditInfo(app)).toMatchObject(WHOLE);
    await app.keyboard.press('Escape');
    await expect(places(app)).toHaveCount(1);
    await clickAt(app, RIGHT_EDGE);
    await byId(app, 'edit.undo').focus();
    await app.keyboard.press('Enter');
    expect(await getEditInfo(app)).toMatchObject({ faces: 7 });
  });
});

test('a double click that is refused or misses does not cut', async ({ app }) => {
  await clickAt(app, LEFT_EDGE, RIGHT_EDGE);
  const beside = await pagePoint(app, [-1.2, -0.5, 0.5]);
  await app.mouse.dblclick(beside.x, beside.y);
  await settle(app);
  await expect(app.getByRole('status')).toContainText('Burada model yok');
  expect(await getEditInfo(app)).toMatchObject(WHOLE);
  await expect(places(app)).toHaveCount(2);
  // Through its own line back to the first place: closing is refused, and the reason stays.
  await clickAt(app, [0.1, -0.5, 0.99], [0.1, -0.5, 0.3]);
  await expect(places(app)).toHaveCount(4);
  const first = await pagePoint(app, LEFT_EDGE);
  await app.mouse.dblclick(first.x, first.y);
  await settle(app);
  await expect(app.getByRole('status')).toContainText('kendini kesiyor');
  expect(await getEditInfo(app)).toMatchObject(WHOLE);
  await expect(places(app)).toHaveCount(4);
});

test('the path stays while something else is selected or the mirror is turned', async ({ app }) => {
  await clickAt(app, [0.3, -0.5, 0.99], [0.3, -0.5, 0.01]);
  await app.keyboard.press('1');
  await app.keyboard.press('Control+a');
  expect(await getEditInfo(app)).toMatchObject({ kind: 'points', selected: 8 });
  await expect(places(app)).toHaveCount(2);
  const pieces = async () => {
    const line = byId(app, 'viewport.knife').locator('path.cut');
    return ((await line.getAttribute('d')) ?? '').match(/M/g)?.length;
  };
  expect(await pieces()).toBe(1);
  await app.keyboard.press('a');
  await expect.poll(pieces).toBe(2);
  await app.keyboard.press('Enter');
  expect(await getEditInfo(app)).toMatchObject({ faces: 8 });
});

test('the view stands still until the cut is done, and says why', async ({ app }) => {
  const before = await getCamera(app);
  await clickAt(app, LEFT_EDGE);
  await app.mouse.wheel(0, 300);
  await expect(app.getByRole('status')).toContainText('görünüm sabit durur');
  await app.mouse.down({ button: 'middle' });
  await app.mouse.move(400, 300, { steps: 3 });
  await app.mouse.up({ button: 'middle' });
  await settle(app);
  expect(await getCamera(app)).toEqual(before);
  await clickAt(app, RIGHT_EDGE);
  await app.keyboard.press('Enter');
  expect(await getEditInfo(app)).toMatchObject({ faces: 7 });
  await app.mouse.wheel(0, 300);
  await expect.poll(async () => (await getCamera(app)).distance).not.toBe(before.distance);
});

test('says why it does not cut', async ({ app }) => {
  // One line inside a face, a click beside the model, and only one point.
  await clickAt(app, WINDOW[0] ?? [], WINDOW[1] ?? []);
  await app.keyboard.press('Enter');
  await expect(app.getByRole('status')).toContainText('hiçbir yüzü kesmiyor');
  await expect(places(app)).toHaveCount(2);
  await clickAt(app, [-1.2, -0.5, 0.5]);
  await expect(app.getByRole('status')).toContainText('Burada model yok');
  await expect(places(app)).toHaveCount(2);
  await clickAt(app, WINDOW[2] ?? []);
  await expect(app.getByRole('status')).toHaveText('');
  await expect(places(app)).toHaveCount(3);
});

test('another tool or mode forgets the points', async ({ app }) => {
  await clickAt(app, LEFT_EDGE);
  await app.keyboard.press('w');
  await expect(byId(app, 'viewport.knife')).toHaveCount(0);
  await app.keyboard.press('k');
  await expect(places(app)).toHaveCount(0);
  await clickAt(app, LEFT_EDGE);
  await app.keyboard.press('Tab');
  expect(await getEditInfo(app)).toBeNull();
  await expect(byId(app, 'viewport.knife')).toHaveCount(0);
  // Outside of the editing mode there is nothing to cut.
  await app.keyboard.press('k');
  await expect(byId(app, 'notice.switchMode')).toBeVisible();
});

test('a stroke draws both ends, and Esc in between takes back the stroke', async ({ app }) => {
  const [from, to] = [await pagePoint(app, LEFT_EDGE), await pagePoint(app, RIGHT_EDGE)];
  await app.mouse.move(from.x, from.y);
  await app.mouse.down();
  await app.mouse.move(to.x, to.y, { steps: 5 });
  await app.keyboard.press('Escape');
  await expect(places(app)).toHaveCount(0);
  await app.mouse.up();
  await expect(byId(app, 'tool.knife')).toHaveAttribute('aria-pressed', 'true');
  await app.mouse.move(from.x, from.y);
  await app.mouse.down();
  await app.mouse.move(to.x, to.y, { steps: 5 });
  await app.mouse.up();
  await expect(places(app)).toHaveCount(2);
  await app.keyboard.press('Enter');
  expect(await getEditInfo(app)).toMatchObject({ faces: 7 });
});

test('refuses a place without a way to it, and shows that before the click', async ({ app }) => {
  // A second body in the same object, with a gap in between.
  await app.keyboard.press('Tab');
  const shape = { kind: 'cube', size: 0.5 } as const;
  await execute(app, { name: 'object.add', params: { shape, position: [1.1, 0, 0] } });
  await app.keyboard.press('Control+a');
  await app.keyboard.press('Control+j');
  await app.keyboard.press('Tab');
  await app.keyboard.press('k');
  const there = [1.1, -0.25, 0.2];
  await clickAt(app, [0, -0.5, 0.4]);
  await hover(app, there);
  await expect(byId(app, 'viewport.knife').locator('path.refused')).toHaveCount(2);
  await expect(strip(app)).toContainText('tek anlama gelmiyor');
  await clickAt(app, there);
  await expect(app.getByRole('status')).toContainText('tek anlama gelmiyor');
  await expect(places(app)).toHaveCount(1);
  // Everything goes on from the last good place.
  await clickAt(app, [0.49, -0.5, 0.4]);
  await expect(places(app)).toHaveCount(2);
  await expect(app.getByRole('status')).toHaveText('');
});

test('with mirror editing it shows and cuts both sides', async ({ app }) => {
  await app.keyboard.press('a');
  await clickAt(app, [0.3, -0.5, 0.99], [0.3, -0.5, 0.01]);
  const line = byId(app, 'viewport.knife').locator('path.cut');
  expect(((await line.getAttribute('d')) ?? '').match(/M/g)).toHaveLength(2);
  await app.keyboard.press('Enter');
  expect(await getEditInfo(app)).toMatchObject({ faces: 8, openEdges: 0, selected: 2 });
  await app.keyboard.press('Control+z');
  expect(await getEditInfo(app)).toMatchObject(WHOLE);
});

test('with mirror editing a window needs the middle line first, and it says so', async ({
  app,
}) => {
  await app.keyboard.press('a');
  const beside = [
    [0.12, -0.5, 0.3],
    [0.38, -0.5, 0.3],
    [0.38, -0.5, 0.7],
    [0.12, -0.5, 0.7],
  ];
  await clickAt(app, ...beside, beside[0]!);
  await expect(app.getByRole('status')).toContainText('tam ortasından kes');
  expect(await getEditInfo(app)).toMatchObject(WHOLE);
  for (let left = beside.length; left > 0; left--) await app.keyboard.press('Escape');
  await expect(places(app)).toHaveCount(0);
  await clickAt(app, [0, -0.5, 0.995], [0, -0.5, 0.005]);
  await app.keyboard.press('Enter');
  expect(await getEditInfo(app)).toMatchObject({ faces: 7 });
  await clickAt(app, ...beside, beside[0]!);
  expect(await getEditInfo(app)).toMatchObject({ faces: 11, openEdges: 0 });
});

test('the points outlive another window and a lost graphics card', async ({ app }) => {
  await clickAt(app, LEFT_EDGE);
  const { x, y } = await pagePoint(app, [0, -0.5, 0.5]);
  await app.mouse.move(x, y);
  await app.mouse.down();
  await app.mouse.move(x + 60, y, { steps: 4 });
  // The stroke that was not finished is gone, everything before it stays.
  await app.evaluate(() => window.dispatchEvent(new Event('blur')));
  await app.mouse.up();
  await expect(places(app)).toHaveCount(1);

  const canvas = byId(app, 'viewport.canvas');
  const card = await canvas.evaluateHandle(async (element: HTMLCanvasElement) => {
    const extension = element.getContext('webgl2')?.getExtension('WEBGL_lose_context');
    if (!extension) throw new Error('WEBGL_lose_context is missing');
    const lost = new Promise((resolve) => element.addEventListener('webglcontextlost', resolve));
    extension.loseContext();
    await lost;
    return extension;
  });
  // Not before the event is over: until then the browser refuses to give the card back.
  await card.evaluate((extension) => {
    extension.restoreContext();
  });
  await settle(app);
  await clickAt(app, RIGHT_EDGE);
  await app.keyboard.press('Enter');
  expect(await getEditInfo(app)).toMatchObject({ faces: 7 });
});

test.describe('with a touchpad', () => {
  test.use({ settings: { navigation: 'touchpad' } });

  test('two fingers do not turn the view either', async ({ app }) => {
    await clickAt(app, LEFT_EDGE);
    const before = await getCamera(app);
    await app.mouse.wheel(40, 60);
    await expect(app.getByRole('status')).toContainText('görünüm sabit durur');
    expect(await getCamera(app)).toEqual(before);
    await app.keyboard.press('Escape');
    await app.mouse.wheel(40, 60);
    await expect.poll(async () => (await getCamera(app)).yaw).not.toBe(before.yaw);
  });
});

test.describe('with the menu of the right button', () => {
  // Only there it opens while the button is held down.
  test.use({ settings: { level: 'advanced' } });

  test('the right button takes back a point, and opens the menu once there is none', async ({
    app,
  }) => {
    const { x, y } = await pagePoint(app, [0, -0.5, 0.5]);
    await clickAt(app, LEFT_EDGE);
    await app.mouse.click(x, y, { button: 'right' });
    await expect(places(app)).toHaveCount(0);
    await expect(byId(app, 'roundMenu')).toHaveCount(0);
    // Held down it opens the menu; Esc closes only that.
    await app.mouse.move(x, y);
    await app.mouse.down({ button: 'right' });
    await expect(byId(app, 'roundMenu')).toHaveCount(1);
    await app.keyboard.press('Escape');
    await app.mouse.up({ button: 'right' });
    await expect(byId(app, 'roundMenu')).toHaveCount(0);
    await expect(byId(app, 'tool.knife')).toHaveAttribute('aria-pressed', 'true');
    await app.mouse.click(x, y, { button: 'right' });
    await expect(byId(app, 'roundMenu')).toHaveCount(1);
  });
});
