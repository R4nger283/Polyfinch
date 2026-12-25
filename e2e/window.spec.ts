import { byId } from './app';
import { expect, test } from './test';

test('the right button never opens the menu of the browser', async ({ app }) => {
  await app.evaluate(() => {
    document.addEventListener('contextmenu', (event) => {
      document.documentElement.dataset.menu = event.defaultPrevented ? 'blocked' : 'open';
    });
  });
  // Places without a button on them.
  for (const [id, x, y] of [
    ['viewport.canvas', 100, 300],
    ['panel.scene', 20, 20],
  ] as const) {
    await app.evaluate(() => delete document.documentElement.dataset.menu);
    await byId(app, id).click({ button: 'right', position: { x, y } });
    await expect(app.locator('html'), id).toHaveAttribute('data-menu', 'blocked');
  }
});
