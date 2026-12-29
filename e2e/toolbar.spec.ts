import { byId, settle } from './app';
import { expect, test } from './test';

/** The smallest window is the one that `playwright.config.ts` opens. */
test.describe('the toolbar in object mode', () => {
  for (const language of ['tr', 'en'] as const) {
    for (const level of ['basic', 'advanced'] as const) {
      test.describe(`${language}, ${level}`, () => {
        test.use({ settings: { language, level } });

        test('shows every tool without scrolling', async ({ app }) => {
          await byId(app, 'tool.rotate').click();
          const tooMuch = await byId(app, 'toolbar').evaluate((nav) => [
            nav.scrollWidth - nav.clientWidth,
            nav.scrollHeight - nav.clientHeight,
          ]);
          expect(tooMuch).toEqual([0, 0]);
        });
      });
    }
  }
});

test.describe('the menus of the simple mode', () => {
  for (const language of ['tr', 'en'] as const) {
    test.describe(language, () => {
      test.use({ settings: { language } });

      test('show every entry without scrolling', async ({ app }) => {
        for (const menu of ['menu.file', 'menu.edit', 'menu.help']) {
          await byId(app, menu).click();
          const tooMuch = await app
            .getByRole('menu')
            .evaluate((list) => list.scrollHeight - list.clientHeight);
          expect(tooMuch, menu).toBe(0);
          await app.keyboard.press('Escape');
        }
      });
    });
  }
});

test.describe('the toolbar while editing', () => {
  for (const language of ['tr', 'en'] as const) {
    test.describe(language, () => {
      test.use({ settings: { language } });

      test('shows every tool in the smallest window, whichever is active', async ({ app }) => {
        await byId(app, 'mode.edit').click();
        const bar = byId(app, 'toolbar');
        /** What does not fit: pixels to scroll, and the names that are wider than their button. */
        const tooMuch = () =>
          bar.evaluate((nav) => ({
            pixels: nav.scrollHeight - nav.clientHeight,
            names: [...nav.querySelectorAll('button')]
              .filter(({ scrollWidth, clientWidth }) => scrollWidth > clientWidth)
              .map(({ textContent }) => textContent),
          }));
        const everything = { pixels: 0, names: [] };
        expect(await tooMuch()).toEqual(everything);
        // The name of an active tool is bold, so it may need a second line.
        for (const tool of await bar.locator('[aria-pressed="false"]').all()) {
          await tool.click();
          await settle(app);
          expect(await tooMuch(), await tool.innerText()).toEqual(everything);
        }
      });
    });
  }
});
