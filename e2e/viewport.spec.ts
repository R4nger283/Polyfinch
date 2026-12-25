import type { Page } from '@playwright/test';
import type { CameraState, ViewSide } from '../src/viewport/types';
import { byId, colorDistance, getCamera, getObjects, setCamera, settle, viewColors } from './app';
import { expect, test } from './test';

const sides: Record<ViewSide, { yaw?: number; pitch: number }> = {
  front: { yaw: 0, pitch: 0 },
  right: { yaw: Math.PI / 2, pitch: 0 },
  back: { yaw: Math.PI, pitch: 0 },
  left: { yaw: -Math.PI / 2, pitch: 0 },
  top: { pitch: Math.PI / 2 },
  bottom: { pitch: -Math.PI / 2 },
};

/** The smallest turn between two angles. */
const angleBetween = (a: number, b: number) =>
  Math.abs(Math.atan2(Math.sin(a - b), Math.cos(a - b)));

async function drag(app: Page, id: string, dx: number, dy: number, button?: 'middle') {
  const box = await byId(app, id).boundingBox();
  if (!box) throw new Error(`${id} is not on the screen`);
  // Canvas drags start away from the middle, where overlays never are.
  const start =
    id === 'viewport.canvas'
      ? { x: box.x + box.width * 0.3, y: box.y + box.height * 0.6 }
      : { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  await app.mouse.move(start.x, start.y);
  await app.mouse.down({ button });
  await app.mouse.move(start.x + dx, start.y + dy, { steps: 8 });
  await app.mouse.up({ button });
  await settle(app);
}

async function wheel(app: Page, dx: number, dy: number) {
  const box = await byId(app, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('the 3D view is not on the screen');
  await app.mouse.move(box.x + box.width * 0.3, box.y + box.height * 0.6);
  await app.mouse.wheel(dx, dy);
}

const turned = (from: CameraState, to: CameraState) =>
  angleBetween(from.yaw, to.yaw) + Math.abs(from.pitch - to.pitch);
const moved = (from: CameraState, to: CameraState) =>
  Math.hypot(...from.target.map((value, axis) => value - (to.target[axis] ?? 0)));

test('the scene list shows the cube that the core made', async ({ app }) => {
  const objects = await getObjects(app);
  expect(objects).toHaveLength(1);
  expect(objects[0]).toMatchObject({
    name: { key: 'shape.cube' },
    faceCount: 6,
    triangleCount: 12,
  });
  await expect(byId(app, 'panel.scene')).toContainText('Küp');
});

test('the cube is drawn in the middle of the 3D view', async ({ app }) => {
  await byId(app, 'view.front').click();
  await byId(app, 'nav.showAll').click();
  await settle(app);
  const [middle, nearMiddle, left, right] = await viewColors(app, [
    { x: 0.5, y: 0.5 },
    { x: 0.53, y: 0.47 },
    { x: 0.06, y: 0.35 },
    { x: 0.94, y: 0.65 },
  ]);
  if (!middle || !nearMiddle || !left || !right) throw new Error('missing colours');
  // One flat face in front, the background on both sides. Loose on purpose.
  expect(colorDistance(middle, nearMiddle)).toBeLessThan(25);
  expect(colorDistance(middle, left)).toBeGreaterThan(40);
  expect(colorDistance(middle, right)).toBeGreaterThan(40);
});

async function expectViewFrom(app: Page, side: ViewSide) {
  await settle(app);
  const { yaw, pitch } = await getCamera(app);
  const expected = sides[side];
  expect(Math.abs(pitch - expected.pitch), `${side}: pitch ${pitch}`).toBeLessThan(0.02);
  if (expected.yaw === undefined) return;
  expect(angleBetween(yaw, expected.yaw), `${side}: yaw ${yaw}`).toBeLessThan(0.02);
}

const everySide = Object.keys(sides) as ViewSide[];

test('one click leads from every side to the next one', async ({ app }) => {
  // Without turning the view in between: a side that faces away must stay within reach.
  for (const side of everySide) {
    await byId(app, `view.${side}`).click({ timeout: 5000 });
    await expectViewFrom(app, side);
  }
});

test('the view buttons work with the keyboard', async ({ app }) => {
  for (const side of everySide) {
    await byId(app, `view.${side}`).press('Enter');
    await expectViewFrom(app, side);
  }
});

test('"show all" brings a lost model back', async ({ app }) => {
  await byId(app, 'nav.showAll').click();
  await settle(app);
  const framed = await getCamera(app);

  await setCamera(app, { ...framed, target: [40, -25, 10], distance: 200 });
  await byId(app, 'nav.showAll').click();
  await settle(app);
  const camera = await getCamera(app);
  expect(moved(framed, camera)).toBeLessThan(0.01);
  expect(camera.distance).toBeCloseTo(framed.distance, 1);

  const [cube] = await getObjects(app);
  if (!cube) throw new Error('no cube');
  cube.boundsMin.forEach((min, axis) => {
    const middle = (min + (cube.boundsMax[axis] ?? 0)) / 2;
    expect(Math.abs((camera.target[axis] ?? NaN) - middle), `axis ${axis}`).toBeLessThan(0.01);
  });
});

test('the navigation buttons turn, move and zoom while they are dragged', async ({ app }) => {
  const start = await getCamera(app);
  await drag(app, 'nav.orbit', 90, 40);
  const afterOrbit = await getCamera(app);
  expect(turned(start, afterOrbit)).toBeGreaterThan(0.1);
  expect(afterOrbit.distance).toBeCloseTo(start.distance, 3);
  expect(moved(start, afterOrbit)).toBeLessThan(0.001);

  await drag(app, 'nav.pan', 90, 40);
  const afterPan = await getCamera(app);
  expect(moved(afterOrbit, afterPan)).toBeGreaterThan(0.05);
  expect(turned(afterOrbit, afterPan)).toBeLessThan(0.001);

  await drag(app, 'nav.zoom', 0, -90);
  expect((await getCamera(app)).distance).toBeLessThan(afterPan.distance * 0.95);
});

test.describe('with a mouse', () => {
  test('the wheel zooms, up is closer', async ({ app }) => {
    const start = await getCamera(app);
    await wheel(app, 0, -300);
    await expect
      .poll(async () => (await getCamera(app)).distance)
      .toBeLessThan(start.distance * 0.97);
    const closer = await getCamera(app);
    expect(turned(start, closer)).toBeLessThan(0.001);
    await wheel(app, 0, 600);
    await expect.poll(async () => (await getCamera(app)).distance).toBeGreaterThan(start.distance);
  });

  test('the middle button turns, with Shift it moves', async ({ app }) => {
    const start = await getCamera(app);
    await drag(app, 'viewport.canvas', 120, 40, 'middle');
    const afterOrbit = await getCamera(app);
    expect(turned(start, afterOrbit)).toBeGreaterThan(0.1);
    expect(moved(start, afterOrbit)).toBeLessThan(0.001);

    await app.keyboard.down('Shift');
    await drag(app, 'viewport.canvas', 120, 40, 'middle');
    await app.keyboard.up('Shift');
    const afterPan = await getCamera(app);
    expect(moved(afterOrbit, afterPan)).toBeGreaterThan(0.05);
    expect(turned(afterOrbit, afterPan)).toBeLessThan(0.001);
  });
});

test.describe('with a touchpad', () => {
  test.use({ settings: { navigation: 'touchpad' } });

  test('two fingers turn, a pinch zooms', async ({ app }) => {
    const start = await getCamera(app);
    await wheel(app, 120, 60);
    await expect.poll(async () => turned(start, await getCamera(app))).toBeGreaterThan(0.1);
    const afterOrbit = await getCamera(app);
    expect(afterOrbit.distance).toBeCloseTo(start.distance, 3);

    // Browsers report a pinch as a wheel turn with Ctrl held down.
    await app.keyboard.down('Control');
    await wheel(app, 0, -100);
    await app.keyboard.up('Control');
    await expect
      .poll(async () => (await getCamera(app)).distance)
      .toBeLessThan(afterOrbit.distance * 0.99);
  });
});
