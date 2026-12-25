import type { Page } from '@playwright/test';
import { byId, execute, getObjects, pagePoint } from './app';
import { expect, test } from './test';

async function measure(app: Page, from: number[], to: number[]) {
  const [a, b] = [await pagePoint(app, from), await pagePoint(app, to)];
  await app.mouse.move(a.x, a.y);
  await app.mouse.down();
  await app.mouse.move(b.x, b.y, { steps: 5 });
  await app.mouse.up();
}

test('measures between two corners of the model and changes nothing', async ({ app }) => {
  const label = byId(app, 'viewport.distance');
  await app.keyboard.press('m');
  // A little inside the front face; the corners are taken by themselves.
  await measure(app, [-0.48, -0.5, 0.02], [0.48, -0.5, 0.98]);
  await expect(label).toHaveText('1,414 m');
  const before = await label.boundingBox();
  await app.mouse.wheel(0, 300);
  await expect.poll(async () => (await label.boundingBox())?.x).not.toBe(before?.x);
  const [cube] = await getObjects(app);
  expect([cube?.selected, cube?.transform.position]).toEqual([false, [0, 0, 0]]);

  await byId(app, 'level.switch').click();
  await expect(label).toHaveText(/1,414 m\s*X 1 m\s*Y 0 m\s*Z 1 m/);

  // A changed model makes the line meaningless.
  await execute(app, {
    name: 'object.move',
    params: { objects: [cube?.id ?? 0], offset: [1, 0, 0] },
  });
  await expect(label).toHaveCount(0);
});

test('Esc and another tool take the line away', async ({ app }) => {
  const label = byId(app, 'viewport.distance');
  await byId(app, 'tool.measure').click();
  await measure(app, [-0.48, -0.5, 0.02], [0.2, -1.2, 0]);
  await expect(label).toBeVisible();
  await app.keyboard.press('q');
  await expect(label).toHaveCount(0);
  await app.keyboard.press('m');
  const [a, b] = [await pagePoint(app, [0, -0.5, 0.5]), await pagePoint(app, [0.3, -0.5, 0.5])];
  await app.mouse.move(a.x, a.y);
  await app.mouse.down();
  await app.mouse.move(b.x, b.y, { steps: 3 });
  await expect(label).toBeVisible();
  await app.keyboard.press('Escape');
  await app.mouse.up();
  await expect(label).toHaveCount(0);
});
