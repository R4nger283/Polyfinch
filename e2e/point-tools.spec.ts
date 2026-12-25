/** Tools that work on single points and on what lies between them, and taking cuts out again. */
import type { Page } from '@playwright/test';
import type { EditInfo } from '../src/session';
import { byId, execute, getCamera, getEditInfo, getObjects, pagePoint, settle } from './app';
import { expect, test } from './test';

async function edited(app: Page): Promise<EditInfo> {
  const info = await getEditInfo(app);
  if (!info) throw new Error('nothing is being edited');
  return info;
}
const near = (values: readonly number[], digits = 2) =>
  values.map((value) => expect.closeTo(value, digits) as unknown);

async function clickAt(app: Page, point: number[]) {
  const { x, y } = await pagePoint(app, point);
  await app.mouse.click(x, y);
  await settle(app);
}

/** The button stays down. */
async function drag(app: Page, from: number[], to: number[]) {
  const [a, b] = [await pagePoint(app, from), await pagePoint(app, to)];
  await app.mouse.move(a.x, a.y);
  await app.mouse.down();
  await app.mouse.move(b.x, b.y, { steps: 5 });
  await settle(app);
}
async function letGo(app: Page) {
  await app.mouse.up();
  await settle(app);
}

/** A level sheet of 4 × 4 faces, 2 m wide, instead of the cube. */
async function sheet(app: Page) {
  const [cube] = await getObjects(app);
  await execute(app, { name: 'object.delete', params: { objects: [cube?.id ?? 0] } });
  const shape = { kind: 'plane', size: 2, segments: 4 } as const;
  await execute(app, { name: 'object.add', params: { shape, position: [0, 0, 0] } });
}

/** Upper corners of the starting cube. */
const [LEFT, RIGHT, BACK] = [
  [-0.5, -0.5, 1],
  [0.5, -0.5, 1],
  [0.5, 0.5, 1],
];

test.describe('taking cuts out again', () => {
  test('brings back what was there before it was divided', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await app.keyboard.press('Control+a');
    await byId(app, 'tool.subdivide').click();
    const cuts = byId(app, 'lastOperation.cuts');
    await cuts.fill('3');
    await cuts.press('Enter');
    expect((await edited(app)).faces).toBe(96);

    await byId(app, 'tool.unsubdivide').click();
    expect(await edited(app)).toMatchObject({ faces: 24, selected: 24, openEdges: 0 });
    await cuts.fill('3');
    await cuts.press('Enter');
    expect(await edited(app)).toMatchObject({ faces: 6, points: 8 });
    await app.keyboard.press('Control+z');
    expect((await edited(app)).faces).toBe(96);
  });

  test('says so when there is nothing to take out', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await app.keyboard.press('Control+Shift+x');
    await expect(app.getByRole('status')).toContainText('en az bir yüz seç');
    await app.keyboard.press('Control+a');
    await app.keyboard.press('Control+Shift+x');
    await expect(app.getByRole('status')).toContainText('düzgün bölünmüş değil');
    expect((await edited(app)).faces).toBe(6);
  });
});

test('a point slides along the edge that the pointer goes along', async ({ app }) => {
  await app.keyboard.press('1');
  await byId(app, 'tool.slide').click();
  await drag(app, RIGHT, [0.2, -0.5, 1]);
  await expect(byId(app, 'viewport.measure')).toHaveText(/^%(29|30|31)$/);
  expect((await edited(app)).middle).toEqual(near([0.2, -0.5, 1], 1));
  // Another edge at the same point, in the same drag; and not beyond its end.
  const below = await pagePoint(app, [0.5, -0.5, -0.4]);
  await app.mouse.move(below.x, below.y, { steps: 5 });
  await settle(app);
  await expect(byId(app, 'viewport.measure')).toHaveText('%100');
  expect((await edited(app)).middle).toEqual(near([0.5, -0.5, 0]));
  await app.keyboard.type('25');
  await app.keyboard.press('Enter');
  await letGo(app);
  expect((await edited(app)).middle).toEqual(near([0.5, -0.5, 0.75]));

  const amount = byId(app, 'lastOperation.slide');
  await amount.fill('50');
  await amount.press('Enter');
  expect((await edited(app)).middle).toEqual(near([0.5, -0.5, 0.5]));
  await app.keyboard.press('Control+z');
  expect((await edited(app)).middle).toEqual(near(RIGHT));
});

test.describe('for the advanced', () => {
  test.use({ settings: { level: 'advanced' } });

  test('a point is pulled onto another one', async ({ app }) => {
    await app.keyboard.press('3');
    await byId(app, 'tool.weld').click();
    await drag(app, RIGHT, [0.1, -0.5, 1.1]);
    await expect(byId(app, 'viewport.dock')).toHaveCount(0);
    const target = await pagePoint(app, LEFT);
    await app.mouse.move(target.x + 5, target.y - 4, { steps: 3 });
    await settle(app);
    // The target shows itself before anything has changed.
    await expect(byId(app, 'viewport.dock')).toBeVisible();
    await expect(byId(app, 'viewport.measure')).toBeHidden(); // There is nothing to measure.
    expect((await edited(app)).points).toBe(8);
    await app.keyboard.press('Escape');
    await app.mouse.up();
    await expect(byId(app, 'viewport.dock')).toHaveCount(0);
    expect(await edited(app)).toMatchObject({ kind: 'points', points: 8, selected: 1 });

    await drag(app, RIGHT, LEFT);
    await letGo(app);
    const welded = await edited(app);
    expect(welded).toMatchObject({ points: 7, faces: 6, selected: 1, openEdges: 0 });
    expect(welded.middle).toEqual(near(LEFT));
    await app.keyboard.press('Control+z');
    expect((await edited(app)).points).toBe(8);

    // Let go beside every point: nothing happens, and an empty spot draws a box as always.
    await drag(app, BACK, [0.2, 0.2, 1]);
    await letGo(app);
    expect((await edited(app)).points).toBe(8);
  });

  test('the surface tears along edges and at a point', async ({ app }) => {
    await sheet(app);
    await app.keyboard.press('2');
    await byId(app, 'tool.rip').click();
    await clickAt(app, [0, 0.25, 0]);
    expect((await edited(app)).selected).toBe(1);
    const camera = await getCamera(app);
    await drag(app, [0, 0.25, 0], [0.2, 0.25, 0]);
    expect(await edited(app)).toMatchObject({ points: 27, openEdges: 16 + 6, selected: 1 });
    await app.keyboard.press('x');
    await app.keyboard.type('0,1');
    await app.keyboard.press('Enter');
    await letGo(app);
    expect((await edited(app)).middle).toEqual(near([0.1, 0.25, 0]));
    // Changed afterwards, also to the other side.
    const x = byId(app, 'lastOperation.x');
    await x.fill('-20 cm');
    await x.press('Enter');
    expect((await edited(app)).middle).toEqual(near([-0.2, 0.25, 0]));
    await app.keyboard.press('Control+z');
    expect(await edited(app)).toMatchObject({ points: 25, openEdges: 16 });
    expect(await getCamera(app)).toEqual(camera);

    await app.keyboard.press('1');
    await drag(app, [0.5, 0, 0], [0.7, 0, 0]);
    await letGo(app);
    expect(await edited(app)).toMatchObject({ points: 26, openEdges: 16 + 4, selected: 1 });

    // A corner of the sheet belongs to one face only.
    await drag(app, [-1, -1, 0], [-1.2, -1.2, 0]);
    await letGo(app);
    await expect(app.getByRole('status')).toContainText('yırtılamaz');
    expect((await edited(app)).points).toBe(26);
  });
});
