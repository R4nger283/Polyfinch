import type { Page } from '@playwright/test';
import { byId, chooseFrom, execute, getObjects, pagePoint, settle } from './app';
import { expect, test } from './test';

/** Three cubes in a row, seen from the front, and nothing selected; answers their ids. */
async function threeCubes(app: Page) {
  for (const x of [3, 6]) {
    const position: [number, number, number] = [x, 0, 0];
    const shape = { kind: 'cube', size: 1 } as const;
    await execute(app, { name: 'object.add', params: { shape, position } });
  }
  await execute(app, { name: 'selection.set', params: { objects: [] } });
  await byId(app, 'view.front').click();
  await byId(app, 'nav.showAll').click();
  await settle(app);
  const [a = 0, b = 0, c = 0] = (await getObjects(app)).map(({ id }) => id);
  return [a, b, c] as const;
}
const selected = async (app: Page) =>
  (await getObjects(app)).filter((object) => object.selected).map(({ id }) => id);
const xs = async (app: Page) =>
  (await getObjects(app)).map(({ transform }) => Math.round(transform.position[0] * 100) / 100);
const row = (app: Page, id: number) => byId(app, `scene.object.${String(id)}`);
const status = (app: Page) => app.getByRole('status');

/** Near its left edge, where no handle of the move tool is in the way. */
async function cubeAt(app: Page, x: number) {
  return pagePoint(app, [x - 0.4, -0.5, 0.2]);
}

test('grouped objects are selected, moved, named and hidden as one', async ({ app }) => {
  const [a, b, c] = await threeCubes(app);
  await row(app, a).click();
  await row(app, b).click({ modifiers: ['Shift'] });
  await app.keyboard.press('Control+g');
  const groupRow = app.locator('[data-tutorial-id^="scene.group."]');
  await expect(groupRow).toContainText('Grup');

  await row(app, c).click();
  const point = await cubeAt(app, 3);
  await app.mouse.click(point.x, point.y);
  expect(await selected(app)).toEqual([a, b]);
  await expect(groupRow).toHaveAttribute('aria-pressed', 'true');
  await app.mouse.dblclick(point.x, point.y);
  expect(await selected(app)).toEqual([b]);
  await expect(groupRow).toHaveAttribute('aria-pressed', 'mixed');

  // Dragging a member that is not selected takes the whole group.
  await row(app, c).click();
  await app.mouse.move(point.x, point.y);
  await app.mouse.down();
  await app.mouse.move(point.x - 30, point.y, { steps: 4 });
  await app.mouse.up();
  const [first = 0, second = 0, third] = await xs(app);
  expect(first).toBeLessThan(0);
  expect(second - first).toBeCloseTo(3, 2);
  expect(third).toBe(6);

  await app.keyboard.press('F2');
  await app.keyboard.type('Masa');
  await app.keyboard.press('Enter');
  await expect(groupRow).toContainText('Masa');
  await expect(byId(app, 'group.name')).toHaveValue('Masa');

  await byId(app, `scene.visible.${(await groupId(groupRow)) ?? ''}`).click();
  expect((await getObjects(app)).map(({ visible }) => visible)).toEqual([false, false, true]);
  await byId(app, 'tool.showHidden').click();

  await byId(app, `scene.open.${(await groupId(groupRow)) ?? ''}`).click();
  await expect(row(app, a)).toHaveCount(0);
  await groupRow.click();
  await app.keyboard.press('Control+Shift+g');
  await expect(groupRow).toHaveCount(0);
  await expect(row(app, a)).toBeVisible();
  await app.keyboard.press('Control+Shift+g');
  await expect(status(app)).toContainText('bir grupta değil');
});
const groupId = async (groupRow: ReturnType<Page['locator']>) =>
  (await groupRow.getAttribute('data-tutorial-id'))?.replace('scene.group.', '');

test('copies are pasted, and the last action is done again', async ({ app }) => {
  await app.keyboard.press('Control+v');
  await expect(status(app)).toContainText('Yapıştırılacak bir şey yok');
  const [a, b, c] = await threeCubes(app);
  await row(app, a).click();
  await row(app, b).click({ modifiers: ['Shift'] });
  await app.keyboard.press('Control+g');
  await app.keyboard.press('Control+x');
  expect((await getObjects(app)).map(({ id }) => id)).toEqual([c]);
  await app.keyboard.press('Control+v');
  // Their place is free again.
  expect(await xs(app)).toEqual([6, 0, 3]);
  await expect(app.locator('[data-tutorial-id^="scene.group."]')).toHaveCount(1);

  await row(app, c).click();
  await app.keyboard.press('Control+c');
  await expect(status(app)).toContainText('1 nesne kopyalandı');
  // In a field the same keys belong to the text.
  await byId(app, 'object.name').click();
  await app.keyboard.press('Control+c');
  await app.keyboard.press('Control+v');
  expect(await getObjects(app)).toHaveLength(3);

  await execute(app, { name: 'object.setPosition', params: { object: c, position: [0, 9, 0] } });
  await row(app, c).click();
  const offset: [number, number, number] = [0, 2, 0];
  await execute(app, { name: 'object.duplicate', params: { objects: [c], offset, linked: false } });
  await app.keyboard.press('Shift+r');
  await app.keyboard.press('Shift+r');
  const ys = (await getObjects(app)).map(({ transform }) => transform.position[1]);
  expect(ys).toEqual([9, 0, 0, 11, 13, 15]);
});

test('the Edit menu has the basic tools and hides the advanced ones', async ({ app }) => {
  await byId(app, 'menu.edit').click();
  await expect(byId(app, 'menuItem.paste')).toContainText('Ctrl + V');
  await expect(byId(app, 'menuItem.group')).toBeVisible();
  await expect(byId(app, 'menuItem.attach')).toHaveCount(0);
});

test.describe('advanced', () => {
  test.use({ settings: { level: 'advanced' } });

  test('an attached object follows the other one', async ({ app }) => {
    const [a, b, c] = await threeCubes(app);
    await row(app, b).click();
    await app.keyboard.press('Control+p');
    const field = byId(app, 'object.follows');
    await expect(field).toBeFocused();
    // By keyboard: the first letters find the name, and the focus comes back afterwards.
    await app.keyboard.press('Enter');
    await app.keyboard.press('ArrowDown');
    await expect(app.getByRole('menuitemradio', { name: 'Küp', exact: true })).toBeFocused();
    await app.keyboard.press('Enter');
    await expect(field).toBeFocused();
    await expect(row(app, b).getByRole('img', { name: 'Bağlı: Küp' })).toBeVisible();
    // The leader cannot follow its own follower.
    await row(app, a).click();
    await field.click();
    await expect(byId(app, `object.follows.${String(b)}`)).toHaveCount(0);
    await expect(byId(app, `object.follows.${String(c)}`)).toHaveCount(1);
    await app.keyboard.press('Escape');

    await byId(app, 'object.position.x').fill('-2');
    await byId(app, 'object.position.x').press('Enter');
    expect(await xs(app)).toEqual([-2, 1, 6]);
    await row(app, b).click();
    await app.keyboard.press('Control+Shift+p');
    await expect(field).toHaveAttribute('data-value', '');
    await app.keyboard.press('Control+Shift+p');
    await expect(status(app)).toContainText('hiçbir nesneye bağlı değil');
  });

  test('the history goes back and forth by several steps', async ({ app }) => {
    const [, , c] = await threeCubes(app);
    const panel = byId(app, 'panel.history');
    await expect(byId(app, 'history.0')).toHaveCount(0);
    await panel.getByRole('button', { name: 'Geçmiş' }).click();
    await expect(byId(app, 'history.0')).toHaveText('Başlangıç');
    await execute(app, { name: 'object.move', params: { objects: [c], offset: [1, 0, 0] } });
    const now = panel.locator('[aria-current="step"]');
    await expect(now).toHaveText('Taşıma');
    await byId(app, 'history.1').click();
    await expect(now).toHaveText('Şekil ekleme');
    expect(await getObjects(app)).toHaveLength(2);
    await panel.getByRole('button', { name: 'Taşıma' }).click();
    expect(await xs(app)).toEqual([0, 3, 7]);
  });

  test('the scene list can be filtered', async ({ app }) => {
    const [a, b, c] = await threeCubes(app);
    await execute(app, { name: 'object.rename', params: { object: b, text: 'IŞIK' } });
    await execute(app, { name: 'object.setVisible', params: { objects: [c], visible: false } });
    await execute(app, { name: 'group.create', params: { objects: [a, b], text: 'Oda' } });
    await byId(app, 'scene.search').fill('ışı');
    await expect(row(app, b)).toBeVisible();
    await expect(row(app, a)).toHaveCount(0);
    await byId(app, 'scene.search').fill('oda');
    await expect(row(app, a)).toBeVisible();
    await expect(row(app, c)).toHaveCount(0);
    await byId(app, 'scene.search').press('Escape');
    await chooseFrom(app, 'scene.filter', 'hidden');
    await expect(row(app, c)).toBeVisible();
    await expect(row(app, a)).toHaveCount(0);
    await chooseFrom(app, 'scene.filter', 'selected');
    await expect(byId(app, 'panel.scene')).toContainText('uyan nesne yok');
  });
});
