import type { Page } from '@playwright/test';
import { byId, settle } from './app';
import { expect, test } from './test';

const view = async (app: Page) => (await byId(app, 'viewport.canvas').boundingBox())!;

test.describe('the room for the model', () => {
  test('is most of the smallest window, and nothing large lies over it', async ({ app }) => {
    const { width, height } = await view(app);
    expect((width * height) / (1280 * 720)).toBeGreaterThan(0.58);
    const pad = (await app.getByRole('group', { name: 'Görünümde gezinme' }).boundingBox())!;
    const device = (await byId(app, 'nav.device').boundingBox())!;
    expect(pad.height).toBeLessThan(110);
    expect(device.width).toBeLessThan(90);
  });

  test('gets the panels at the right as well, until something is needed there', async ({ app }) => {
    const before = await view(app);
    const side = byId(app, 'panel.scene');
    const button = byId(app, 'tool.sidePanels');
    await expect(button).toHaveAttribute('aria-pressed', 'true');
    await button.click();
    await expect(side).toBeHidden();
    await expect(button).toHaveAttribute('aria-pressed', 'false');
    await expect.poll(async () => (await view(app)).width).toBeGreaterThan(before.width + 250);

    // The name is typed in the scene list.
    await byId(app, 'viewport.canvas').hover({ position: { x: 20, y: 200 } });
    await app.keyboard.press('Control+a');
    await app.keyboard.press('F2');
    await expect(side).toBeVisible();
    await app.keyboard.press('Escape');
    await expect.poll(() => view(app)).toEqual(before);

    await app.keyboard.press('Shift+F7');
    await expect(side).toBeHidden();
    await app.keyboard.press('Shift+F7');
    await expect(side).toBeVisible();
    await settle(app);
  });
});
