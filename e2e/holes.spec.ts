import type { Page } from '@playwright/test';
import { byId, chooseFrom, execute, getObjects, pagePoint, settle, undo } from './app';
import { expect, test } from './test';

const row = (app: Page, id: number) => byId(app, `scene.object.${String(id)}`);
const status = (app: Page) => app.getByRole('status');
const get = async (app: Page, id: number) => {
  const found = (await getObjects(app)).find((object) => object.id === id);
  if (!found) throw new Error(`no object ${String(id)}`);
  return found;
};
/** Types into a field of the panel. */
async function enter(app: Page, field: string, value: string) {
  await byId(app, field).fill(value);
  await byId(app, field).press('Enter');
}

/** The first cube and a thin cylinder through it from below to above; answers their ids. */
async function cubeAndRod(app: Page) {
  const cube = (await getObjects(app))[0]?.id ?? 0;
  await byId(app, 'tool.addCylinder').click();
  const rod = (await getObjects(app)).at(-1)?.id ?? 0;
  for (const axis of ['x', 'y']) {
    await enter(app, `object.size.${axis}`, '0,4');
    await enter(app, `object.position.${axis}`, '0');
  }
  await enter(app, 'object.size.z', '2');
  await enter(app, 'object.position.z', '-0,5');
  return { cube, rod };
}
/** As a beginner does it: only with what is on the screen. */
async function pierce(app: Page) {
  const { cube, rod } = await cubeAndRod(app);
  await byId(app, 'tool.makeHole').click();
  await expect(status(app)).toContainText('Grupla');
  await row(app, cube).click({ modifiers: ['Shift'] });
  await byId(app, 'tool.group').click();
  return { cube, rod };
}

test('a cylinder becomes a hole in a cube, and is a cylinder again without the group', async ({
  app,
}) => {
  const { cube, rod } = await pierce(app);
  // The result is seen at once, though both are still selected.
  expect(await get(app, cube)).toMatchObject({ role: 'solid', selected: true, size: [1, 1, 1] });
  expect(await get(app, rod)).toMatchObject({ role: 'tool', selected: true, seen: false });
  expect((await get(app, cube)).faceCount).toBeGreaterThan(30);
  await expect(app.getByRole('definition').filter({ hasText: /^1 m$/ })).toHaveCount(3);

  await execute(app, { name: 'selection.set', params: { objects: [] } });
  await byId(app, 'view.top').click();
  await settle(app);
  const through = await pagePoint(app, [0, 0, 1]);
  await app.mouse.click(through.x, through.y);
  expect((await get(app, cube)).selected).toBe(false);
  const beside = await pagePoint(app, [0.4, 0.4, 1]);
  await app.mouse.click(beside.x, beside.y);
  expect((await get(app, cube)).selected).toBe(true);

  await byId(app, 'tool.ungroup').click();
  expect(await get(app, cube)).toMatchObject({ faceCount: 6, role: 'solid' });
  expect(await get(app, rod)).toMatchObject({ role: 'hole', seen: true });
  await undo(app);
  expect((await get(app, cube)).faceCount).toBeGreaterThan(30);
});

test('a hole that is dragged cuts somewhere else at once', async ({ app }) => {
  const { cube, rod } = await pierce(app);
  await row(app, rod).click();
  await expect(byId(app, 'object.role')).toBeVisible();
  expect((await get(app, rod)).seen).toBe(true);
  await settle(app);
  const before = await get(app, cube);
  const from = await pagePoint(app, [0.05, -0.19, 1.4]);
  const to = await pagePoint(app, [0.55, -0.19, 1.4]);
  await app.mouse.move(from.x, from.y);
  await app.mouse.down();
  await app.mouse.move(to.x, to.y, { steps: 5 });
  await settle(app);
  // Half of it is outside now, so it leaves fewer faces.
  const { faceCount } = await get(app, cube);
  expect(faceCount).toBeLessThan(before.faceCount);
  await app.mouse.up();
  expect((await get(app, cube)).faceCount).toBe(faceCount);
  expect((await get(app, rod)).transform.position[0]).toBeCloseTo(0.5, 1);
  await undo(app);
  expect((await get(app, cube)).faceCount).toBe(before.faceCount);
});

test('it says so when a hole has nothing to cut', async ({ app }) => {
  const { cube, rod } = await cubeAndRod(app);
  await enter(app, 'object.position.x', '5');
  await app.keyboard.press('Control+h');
  await app.keyboard.press('Control+d');
  await row(app, rod).click({ modifiers: ['Shift'] });
  await app.keyboard.press('Control+g');
  await expect(status(app)).toContainText('yalnızca delik');
  await undo(app);
  await row(app, rod).click();
  await row(app, cube).click({ modifiers: ['Shift'] });
  await app.keyboard.press('Control+g');
  await expect(status(app)).toContainText('değmiyor');
  // It is still there to be pulled to the right place.
  expect(await get(app, rod)).toMatchObject({ role: 'tool', seen: true });
  // The same button makes it solid again.
  await row(app, rod).click();
  await app.keyboard.press('Control+h');
  expect(await get(app, rod)).toMatchObject({ hole: false, role: 'solid' });
});

test.describe('with everything on the screen', () => {
  test.use({ settings: { level: 'advanced' } });

  test('an effect cuts, joins and overlaps with another object', async ({ app }) => {
    const { cube, rod } = await cubeAndRod(app);
    await row(app, cube).click({ modifiers: ['Shift'] });
    await byId(app, 'tool.addEffect').click();
    await byId(app, 'menuItem.combineEffect').click();
    // The larger one has the effect now, and is what is selected.
    expect(await get(app, cube)).toMatchObject({ selected: true, size: [1, 1, 1] });
    expect(await get(app, rod)).toMatchObject({ role: 'tool', selected: false, seen: false });
    await expect(byId(app, 'effect.1.partner')).toHaveAttribute('data-value', String(rod));

    await chooseFrom(app, 'effect.1.how', 'join');
    expect((await get(app, cube)).size[2]).toBeCloseTo(2, 3);
    await chooseFrom(app, 'effect.1.how', 'overlap');
    expect((await get(app, cube)).size[0]).toBeCloseTo(0.4, 2);

    await execute(app, { name: 'object.delete', params: { objects: [rod] } });
    await expect(byId(app, 'effect.1.problem')).toContainText('bir nesne daha');
    expect(await get(app, cube)).toMatchObject({ faceCount: 6, size: [1, 1, 1] });
    await undo(app);
    await expect(byId(app, 'effect.1.problem')).toHaveCount(0);
  });

  test('two objects cannot wait for each other', async ({ app }) => {
    const { cube, rod } = await cubeAndRod(app);
    for (const [id, other] of [
      [cube, rod],
      [rod, cube],
    ] as const) {
      await row(app, id).click();
      await byId(app, 'tool.addEffect').click();
      await byId(app, 'menuItem.combineEffect').click();
      await chooseFrom(app, 'effect.1.partner', String(other));
    }
    await expect(status(app)).toContainText('zaten bu nesneye bağlı');
    await expect(byId(app, 'effect.1.partner')).toHaveAttribute('data-value', '');
    expect((await get(app, cube)).faceCount).toBeGreaterThan(30);
  });
});
