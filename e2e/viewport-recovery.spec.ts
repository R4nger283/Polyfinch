import type { Page } from '@playwright/test';
import { byId, getCamera, settle, waitForApp } from './app';
import { expect, test } from './test';

type Hooked = typeof globalThis & {
  __polyfinch: { whenIdle(): Promise<void>; session: { loadTestGrid(segments: number): void } };
  restoreContext(): void;
  requestedFrames: number;
};

/** As when its driver gives up, or its memory is not enough. */
const loseGraphicsCard = (app: Page) =>
  byId(app, 'viewport.canvas').evaluate(async (canvas: HTMLCanvasElement) => {
    const lose = canvas.getContext('webgl2')?.getExtension('WEBGL_lose_context');
    if (!lose) throw new Error('WEBGL_lose_context is missing');
    const lost = new Promise((resolve) =>
      canvas.addEventListener('webglcontextlost', resolve, { once: true }),
    );
    lose.loseContext();
    await lost;
    (window as unknown as Hooked).restoreContext = () => lose.restoreContext();
  });

async function bringGraphicsCardBack(app: Page) {
  await app.evaluate(async () => {
    const hooked = window as unknown as Hooked;
    hooked.restoreContext();
    await hooked.__polyfinch.whenIdle();
  });
  await settle(app);
}

const picture = async (app: Page) =>
  (await byId(app, 'viewport.canvas').screenshot({ animations: 'disabled' })).toString('base64');

async function middleOf(app: Page) {
  const box = await byId(app, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('the 3D view is not on the screen');
  return { x: box.x + box.width * 0.3, y: box.y + box.height * 0.6 };
}

test('the picture is the same after the graphics card was lost and came back', async ({ app }) => {
  const before = await picture(app);
  await loseGraphicsCard(app);
  await bringGraphicsCardBack(app);
  expect((await picture(app)) === before, 'same picture').toBe(true);
});

test('the 3D view says so when the graphics card does not come back', async ({ app }) => {
  const before = await picture(app);
  const message = byId(app, 'viewport.loss');
  await loseGraphicsCard(app);
  await expect(message).toBeVisible();
  await bringGraphicsCardBack(app);
  await expect(message).toHaveCount(0);
  expect((await picture(app)) === before, 'same picture').toBe(true);
});

test('what the graphics card has twice failed to take is not drawn until it is gone', async ({
  app,
}) => {
  const show = (segments: number) =>
    app.evaluate(async (count) => {
      const { __polyfinch } = window as unknown as Hooked;
      __polyfinch.session.loadTestGrid(count);
      await __polyfinch.whenIdle();
    }, segments);
  const message = byId(app, 'viewport.loss');
  await show(4);
  const before = await picture(app);
  await show(512);
  await loseGraphicsCard(app);
  await bringGraphicsCardBack(app);
  await expect(message).toHaveCount(0);
  await loseGraphicsCard(app);
  await bringGraphicsCardBack(app);
  await expect(message).toBeVisible();
  await show(4);
  await expect(message).toHaveCount(0);
  expect((await picture(app)) === before, 'same picture').toBe(true);
});

test('a drag ends when the window loses the focus', async ({ app }) => {
  const { x, y } = await middleOf(app);
  const start = await getCamera(app);
  await app.mouse.move(x, y);
  await app.mouse.down({ button: 'middle' });
  await app.mouse.move(x + 40, y);
  const dragged = await getCamera(app);
  expect(dragged).not.toEqual(start);

  await app.evaluate(() => window.dispatchEvent(new Event('blur')));
  await app.mouse.move(x + 200, y + 50, { steps: 4 });
  expect(await getCamera(app)).toEqual(dragged);
  await app.mouse.up({ button: 'middle' });
});

test('nothing is drawn while nothing changes', async ({ app }) => {
  await app.evaluate(() => {
    const hooked = window as unknown as Hooked;
    const original = window.requestAnimationFrame.bind(window);
    hooked.requestedFrames = 0;
    window.requestAnimationFrame = (callback) => {
      hooked.requestedFrames += 1;
      return original(callback);
    };
  });
  const frames = () => app.evaluate(() => (window as unknown as Hooked).requestedFrames);

  await app.waitForTimeout(500);
  expect(await frames(), 'frames while idle').toBe(0);

  // Proves that the counter would have noticed one.
  const { x, y } = await middleOf(app);
  await app.mouse.move(x, y);
  await app.mouse.wheel(0, -100);
  await expect.poll(frames).toBeGreaterThan(0);
});

test.describe('on a very dense screen', () => {
  test.use({ deviceScaleFactor: 3 });

  test('the 3D view stops at two pixels per point', async ({ app }) => {
    await waitForApp(app);
    const canvas = byId(app, 'viewport.canvas');
    const ratio = await canvas.evaluate(
      (element: HTMLCanvasElement) => element.width / element.getBoundingClientRect().width,
    );
    expect(ratio).toBeCloseTo(2, 1);
  });
});
