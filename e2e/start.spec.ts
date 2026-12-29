import { byId, switchLanguage, watchProblems } from './app';
import { expect, test } from './test';

/** Lessons and these tests find elements by these names; renaming one breaks both. */
const tutorialIds = [
  ...['menu.file', 'menu.edit', 'menu.help', 'mode.object', 'mode.edit', 'edit.undo', 'edit.redo'],
  ...['level.switch', 'theme.switch', 'toolbar', 'viewport.canvas'],
  ...['nav.orbit', 'nav.pan', 'nav.zoom', 'nav.showAll', 'nav.focus', 'nav.flat', 'nav.device'],
  ...['view.front', 'view.back', 'view.left', 'view.right', 'view.top', 'view.bottom'],
  ...['panel.scene', 'panel.properties', 'panel.lastOperation', 'tool.lessons'],
];

test('opens without errors and with every element that lessons refer to', async ({ app }) => {
  await expect(app).toHaveTitle(/Polyfinch/);
  for (const id of tutorialIds) await expect.soft(byId(app, id), id).toHaveCount(1);
});

test('works without any stored settings, in the language of the system', async ({ page }) => {
  const problems = watchProblems(page);
  await page.goto('/');
  await expect(byId(page, 'panel.scene')).toContainText('Sahne Listesi');
  await expect(page.locator('html')).toHaveAttribute('lang', 'tr');
  expect(problems).toEqual([]);
});

test('sends nothing to other servers while it is being used', async ({ app }) => {
  // The `app` fixture watches the requests of every test; this one walks through the controls.
  await switchLanguage(app, 'en');
  for (const id of ['theme.switch', 'level.switch', 'nav.device', 'view.top']) {
    await byId(app, id).click();
  }
  await byId(app, 'nav.showAll').click();
  await app.waitForLoadState('networkidle');
});

test.describe('without WebGL 2', () => {
  for (const [language, text] of [
    ['tr', '3D görünüm bu bilgisayarda açılamadı'],
    ['en', 'graphics'],
  ] as const) {
    test(`explains what to do (${language})`, async ({ page }) => {
      const problems = watchProblems(page);
      await page.addInitScript((lang) => {
        localStorage.setItem('polyfinch.settings', JSON.stringify({ version: 1, language: lang }));
        const nothing = () => null;
        HTMLCanvasElement.prototype.getContext = nothing;
        OffscreenCanvas.prototype.getContext = nothing;
      }, language);
      await page.goto('/');
      await expect(byId(page, 'screen.error')).toBeVisible();
      await expect(byId(page, 'screen.error')).toContainText(text);
      // The app may report the cause to the console, but nothing may be left uncaught.
      expect(problems.filter((problem) => problem.startsWith('hata:'))).toEqual([]);
    });
  }
});
