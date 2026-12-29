import type { Page } from '@playwright/test';
import { byId, execute, getObjects, settle, type AppWindow } from './app';
import { expect, test } from './test';

const COUNT = 500;

/** So many small cubes, none of them selected; answers their ids from top to bottom. */
async function manyCubes(app: Page): Promise<number[]> {
  await app.evaluate((count) => {
    const { session } = (window as unknown as AppWindow).__polyfinch;
    for (let number = 1; number < count; number += 1) {
      const position: [number, number, number] = [number % 25, Math.floor(number / 25), 0];
      const params = { shape: { kind: 'cube', size: 0.5 } as const, position };
      session.execute({ name: 'object.add', params });
    }
    session.execute({ name: 'selection.set', params: { objects: [] } });
  }, COUNT);
  await settle(app);
  const ids = (await getObjects(app)).map(({ id }) => id);
  expect(ids).toHaveLength(COUNT);
  return ids;
}
const row = (app: Page, id = 0) => byId(app, `scene.object.${String(id)}`);
const list = (app: Page) => app.locator('ul:has(> [data-row])').first();
const scrollTo = (app: Page, part: number) =>
  list(app).evaluate((element, part) => {
    element.scrollTop = element.scrollHeight * part;
  }, part);
const focused = (app: Page) =>
  app.evaluate(() => (document.activeElement as HTMLElement | null)?.dataset['tutorialId']);

test('of a long list only what is seen is on the page, and scrolling shows all of it', async ({
  app,
}) => {
  const ids = await manyCubes(app);
  expect(await app.locator('[data-row]').count()).toBeLessThan(60);
  // The bar at the side is as long as if all rows were there.
  const height = await list(app).evaluate((element) => element.scrollHeight);
  const [first, second] = await Promise.all(
    [ids[0], ids[1]].map(async (id) => (await row(app, id).boundingBox())?.y ?? 0),
  );
  expect(height).toBeCloseTo(((second ?? 0) - (first ?? 0)) * COUNT, -1);

  for (const part of [0.5, 0.25, 0.9]) {
    await scrollTo(app, part);
    await expect(row(app, ids[Math.floor(COUNT * part) + 2])).toBeInViewport();
  }
  await list(app).hover();
  await app.mouse.wheel(0, 100_000);
  await expect(row(app, ids[COUNT - 1])).toBeInViewport();
  // Whoever hears the list instead of seeing it is told how long it is.
  const last = app.locator(`[data-row="${String(ids[COUNT - 1])}"]`);
  await expect(last).toHaveAttribute('aria-posinset', String(COUNT));
  await expect(last).toHaveAttribute('aria-setsize', String(COUNT));
  expect(await app.locator('[data-row]').count()).toBeLessThan(60);
});

test('Tab goes from row to row through a long list, from both ends', async ({ app }) => {
  const ids = await manyCubes(app);
  await row(app, ids[0]).focus();
  for (let number = 0; number < 40; number += 1) {
    expect(await focused(app)).toBe(`scene.object.${String(ids[number])}`);
    await app.keyboard.press('Tab');
    expect(await focused(app)).toBe(`scene.visible.${String(ids[number])}`);
    await app.keyboard.press('Tab');
  }
  await expect(row(app, ids[40])).toBeInViewport();

  // Looking at another place does not lose the way.
  await scrollTo(app, 0.8);
  await expect(row(app, ids[COUNT * 0.8 + 2])).toBeInViewport();
  await app.keyboard.press('Shift+Tab');
  expect(await focused(app)).toBe(`scene.visible.${String(ids[39])}`);
  await expect(row(app, ids[39])).toBeInViewport();

  // Into the list from below: the last row, however far away it is.
  await scrollTo(app, 0);
  await list(app).evaluate((element) => {
    const after = element.nextElementSibling?.querySelector<HTMLElement>('button:not(:disabled)');
    after?.focus();
  });
  await app.keyboard.press('Shift+Tab');
  expect(await focused(app)).toBe(`scene.visible.${String(ids[COUNT - 1])}`);
  await app.keyboard.press('Shift+Tab');
  await app.keyboard.press('Shift+Tab');
  expect(await focused(app)).toBe(`scene.visible.${String(ids[COUNT - 2])}`);
});

test.describe('with the search field', () => {
  test.use({ settings: { level: 'advanced' } });

  test('what is selected, renamed or searched for far down in the list is there', async ({
    app,
  }) => {
    const ids = await manyCubes(app);
    const [far = 0, farther = 0] = [ids[300], ids[444]];
    await execute(app, { name: 'selection.set', params: { objects: [far] } });
    await expect(row(app, far)).toBeInViewport();
    await expect(row(app, far)).toHaveAttribute('aria-pressed', 'true');
    // Going on by hand is not undone by the next change of the scene.
    await scrollTo(app, 0);
    await expect(row(app, ids[2])).toBeInViewport();
    await execute(app, { name: 'object.move', params: { objects: [far], offset: [0, 0, 1] } });
    await settle(app);
    await expect(row(app, ids[2])).toBeInViewport();

    // The field for the name opens where the row is, and stays while the wheel turns.
    await app.keyboard.press('F2');
    await app.keyboard.type('Uzak');
    await scrollTo(app, 0.1);
    await app.keyboard.type('taki');
    await app.keyboard.press('Enter');
    const names = (await getObjects(app)).map(({ name }) => name.custom);
    expect(names[300]).toBe('Uzaktaki');

    await execute(app, { name: 'object.rename', params: { object: farther, text: 'Kayıp' } });
    await byId(app, 'scene.search').fill('kayip');
    await expect(row(app, farther)).toBeInViewport();
    await expect(app.locator('[data-row]')).toHaveCount(1);
    await byId(app, 'scene.search').fill('');
    await row(app, ids[0]).click();
    await expect(row(app, ids[0])).toHaveAttribute('aria-pressed', 'true');
  });
});

test('the bar of a long list does not lie over the eyes', async ({ app }) => {
  const [first, second] = await manyCubes(app);
  // In Linux it only comes when the mouse is there, or when the list moves.
  await row(app, second).hover();
  await app.mouse.wheel(0, 8);
  await app.mouse.wheel(0, -8);
  await expect(row(app, first)).toBeInViewport();
  const eye = await byId(app, `scene.visible.${String(first)}`).boundingBox();
  if (!eye) throw new Error('expected an eye');
  await app.mouse.click(eye.x + eye.width - 5, eye.y + eye.height / 2);
  const isVisible = async () => (await getObjects(app)).find(({ id }) => id === first)?.visible;
  await expect.poll(isVisible).toBe(false);
});
