import type { Page } from '@playwright/test';
import { byId, switchLanguage, viewColors, waitForApp } from './app';
import { expect, test } from './test';

/** Reloads at once, on purpose: a change must survive closing the window right after it. */
async function reload(app: Page) {
  await app.reload();
  await waitForApp(app);
}

test('switching the language changes the texts and html lang, and is remembered', async ({
  app,
}) => {
  const html = app.locator('html');
  const scene = byId(app, 'panel.scene');
  await expect(html).toHaveAttribute('lang', 'tr');
  await expect(scene).toContainText('Sahne Listesi');
  await expect(scene).toContainText('Küp');

  await switchLanguage(app, 'en');
  await expect(html).toHaveAttribute('lang', 'en');
  await expect(scene).toContainText('Scene List');
  await expect(scene).toContainText('Cube');

  await reload(app);
  await expect(html).toHaveAttribute('lang', 'en');
  await expect(scene).toContainText('Scene List');

  await switchLanguage(app, 'tr');
  await expect(html).toHaveAttribute('lang', 'tr');
  await expect(scene).toContainText('Sahne Listesi');
});

test('the language is in the settings, which are found by its name in both languages', async ({
  app,
}) => {
  // It is set once: the top bar keeps its room for what is used all the time.
  await expect(app.locator('header')).not.toContainText('EN');
  await app.keyboard.press('Space');
  await app.keyboard.type('language');
  await app.keyboard.press('Enter');
  await expect(byId(app, 'dialog.settings')).toContainText('Dil (Language)');
  await byId(app, 'settings.language.en').locator('..').click();
  await expect(byId(app, 'dialog.settings')).toContainText('Language (Dil)');
});

test('the theme colours the interface and the 3D view, and is remembered', async ({ app }) => {
  const brightness = async () => {
    const panel = await byId(app, 'panel.scene').evaluate((element) => {
      // The panel itself may be transparent; take the first colour behind it.
      for (let node: Element | null = element; node; node = node.parentElement) {
        const color = getComputedStyle(node).backgroundColor;
        if (!/^(transparent|rgba\(.*, 0\))$/.test(color)) {
          const context = new OffscreenCanvas(1, 1).getContext('2d');
          if (!context) throw new Error('no 2D canvas');
          context.fillStyle = color;
          context.fillRect(0, 0, 1, 1);
          return Math.max(...context.getImageData(0, 0, 1, 1).data.slice(0, 3));
        }
      }
      return -1;
    });
    const [corner] = await viewColors(app, [{ x: 0.03, y: 0.5 }]);
    return { panel, view: Math.max(...(corner ?? [])) };
  };

  const dark = await brightness();
  expect(dark.panel).toBeLessThan(110);
  expect(dark.view).toBeLessThan(140);

  await byId(app, 'theme.switch').click();
  await expect.poll(async () => (await brightness()).panel).toBeGreaterThan(200);
  await expect.poll(async () => (await brightness()).view).toBeGreaterThan(dark.view + 40);

  await reload(app);
  expect((await brightness()).panel).toBeGreaterThan(200);
});

test('advanced mode shows the Blender names, and is remembered', async ({ app }) => {
  const scene = byId(app, 'panel.scene');
  await expect(scene).not.toContainText('Outliner');
  await byId(app, 'level.switch').click();
  await expect(scene).toContainText('Outliner');
  await reload(app);
  await expect(scene).toContainText('Outliner');
});

test('the choice between mouse and touchpad is remembered', async ({ app }) => {
  const stored = () =>
    app.evaluate(() => {
      const contents = localStorage.getItem('polyfinch.settings') ?? '{}';
      return (JSON.parse(contents) as { navigation?: string }).navigation;
    });
  const device = byId(app, 'nav.device');
  const before = await device.innerHTML();
  await device.click();
  await expect.poll(stored).toBe('touchpad');
  await expect.poll(() => device.innerHTML()).not.toBe(before);
  const after = await device.innerHTML();

  await reload(app);
  expect(await stored()).toBe('touchpad');
  expect(await device.innerHTML()).toBe(after);
});
