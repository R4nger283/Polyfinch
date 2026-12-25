import type { Page } from '@playwright/test';
import {
  byId,
  colorDistance,
  getCamera,
  getObjects,
  pagePoint,
  setCamera,
  settle,
  viewColors,
  viewFrom,
  type Color,
} from './app';
import { expect, test } from './test';

const near = (values: readonly number[]) =>
  values.map((value) => expect.closeTo(value, 2) as unknown);

/** The middle of the picture, away from edges and axes, and an empty place beside it. */
async function middleAndEmpty(app: Page): Promise<[Color, Color]> {
  await settle(app);
  const [middle, empty] = await viewColors(app, [
    { x: 0.53, y: 0.47 },
    { x: 0.12, y: 0.35 },
  ]);
  if (!middle || !empty) throw new Error('missing colours');
  return [middle, empty];
}
async function lookFrom(app: Page, side: 'front' | 'bottom') {
  await viewFrom(app, side);
  await byId(app, 'nav.showAll').click();
  await settle(app);
}

test('wireframe and X-ray let the background through', async ({ app }) => {
  await lookFrom(app, 'front');
  const [solid, background] = await middleAndEmpty(app);
  expect(colorDistance(solid, background)).toBeGreaterThan(80);

  await app.keyboard.press('t');
  await expect(byId(app, 'tool.wireframe')).toHaveAttribute('aria-pressed', 'true');
  const [wire] = await middleAndEmpty(app);
  expect(colorDistance(wire, background)).toBeLessThan(15);

  await app.keyboard.press('x');
  await expect(byId(app, 'tool.wireframe')).toHaveAttribute('aria-pressed', 'false');
  const [glass] = await middleAndEmpty(app);
  expect(colorDistance(glass, background)).toBeGreaterThan(25);
  expect(colorDistance(glass, solid)).toBeGreaterThan(25);

  await byId(app, 'tool.xray').click();
  const [again] = await middleAndEmpty(app);
  expect(colorDistance(again, solid)).toBeLessThan(3);
});

test('a face seen from its wrong side warns in every view mode', async ({ app }) => {
  await app.keyboard.press('Control+a');
  await app.keyboard.press('Delete');
  await byId(app, 'tool.addPlane').click();
  await app.keyboard.press('q');
  await lookFrom(app, 'bottom');
  const [solid, background] = await middleAndEmpty(app);
  expect(colorDistance(solid, background)).toBeGreaterThan(40);
  await byId(app, 'tool.wireframe').click();
  const [wire] = await middleAndEmpty(app);
  expect(colorDistance(wire, solid)).toBeLessThan(3);
});

test('objects can be picked and moved in the flat view', async ({ app }) => {
  await lookFrom(app, 'front');
  await byId(app, 'nav.flat').click();
  expect((await getCamera(app)).flat).toBe(true);
  // An equal step to the right and up on the screen, wherever the object is in depth.
  const [from, to] = [await pagePoint(app, [0.4, 5, 0.8]), await pagePoint(app, [1.4, -5, 1.3])];
  await app.mouse.move(from.x, from.y);
  await app.mouse.down();
  await app.mouse.move(to.x, to.y, { steps: 6 });
  await app.mouse.up();
  const [cube] = await getObjects(app);
  expect(cube?.selected).toBe(true);
  expect(cube?.transform.position).toEqual(near([1, 0, 0.5]));

  // A box around it finds it as well.
  await app.keyboard.press('q');
  await app.mouse.click(from.x - 150, from.y);
  expect((await getObjects(app))[0]?.selected).toBe(false);
  const [corner, opposite] = [
    await pagePoint(app, [0.2, 0, 0.2]),
    await pagePoint(app, [1.1, 0, 1]),
  ];
  await app.mouse.move(corner.x, corner.y);
  await app.mouse.down();
  await app.mouse.move(opposite.x, opposite.y, { steps: 4 });
  await app.mouse.up();
  expect((await getObjects(app))[0]?.selected).toBe(true);

  await app.keyboard.press('p');
  expect((await getCamera(app)).flat).toBe(false);
});

test('focusing brings the selected object to the middle', async ({ app }) => {
  await app.keyboard.press('f');
  await expect(app.getByRole('status')).toContainText('Önce');
  await byId(app, 'tool.addTorus').click();
  const torus = (await getObjects(app))[1];
  const before = await getCamera(app);
  await app.keyboard.press('f');
  await settle(app);
  const { target, distance } = await getCamera(app);
  const [x, y] = torus?.transform.position ?? [NaN, NaN];
  expect(target).toEqual(near([x, y, 0.125]));
  expect(distance).toBeLessThan(before.distance);
  await app.keyboard.press('Home');
  await settle(app);
  expect((await getCamera(app)).distance).toBeGreaterThan(distance);
});

test('one object can be looked at alone', async ({ app }) => {
  await byId(app, 'tool.addSphere').click();
  await byId(app, 'tool.addCone').click();
  const visible = async () => (await getObjects(app)).map((object) => object.visible);
  await app.keyboard.press('i');
  expect(await visible()).toEqual([false, false, true]);
  await expect(byId(app, 'tool.showHidden')).toHaveText('2 nesne gizli');
  await app.keyboard.press('i');
  expect(await visible()).toEqual([true, true, true]);
});

test('the squares of the grid follow the zoom and say how long they are', async ({ app }) => {
  const scale = byId(app, 'viewport.gridScale');
  await expect(scale).toHaveText('Bir kare: 1 m');
  await setCamera(app, { ...(await getCamera(app)), distance: 0.5 });
  await expect(scale).toHaveText('Bir kare: 10 cm');
  await setCamera(app, { ...(await getCamera(app)), distance: 90 });
  await expect(scale).toHaveText('Bir kare: 10 m');
});
