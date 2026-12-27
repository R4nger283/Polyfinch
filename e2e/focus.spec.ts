import type { Page } from '@playwright/test';
import { type AppWindow, byId, execute, getObjects, settle } from './app';
import { expect, test } from './test';

/** What the focus is on, how far the page has moved, and whether the user can see it. */
const lookAtFocus = (app: Page) =>
  app.evaluate(() => {
    const element = document.activeElement;
    if (!element || element === document.body) return null;
    // A choice shows its label; the input in it is hidden.
    const shown = element.closest('label') ?? element;
    const { left, right, top, bottom } = shown.getBoundingClientRect();
    const [x, y] = [(left + right) / 2, (top + bottom) / 2];
    let isInSight = x > 0 && x < innerWidth && y > 0 && y < innerHeight;
    for (let box = shown.parentElement; box && isInSight; box = box.parentElement) {
      if (getComputedStyle(box).overflowY === 'visible') continue;
      const frame = box.getBoundingClientRect();
      isInSight = y > frame.top && y < frame.bottom;
    }
    const root = document.getElementById('root');
    const moved = [document.documentElement, document.body, root].map((box) => box?.scrollTop);
    const name = element.getAttribute('data-tutorial-id') ?? element.outerHTML.slice(0, 120);
    const isNew = !element.hasAttribute('data-was-here');
    element.setAttribute('data-was-here', '');
    return { name, isNew, isInSight, moved: Math.max(...moved.map((top) => top ?? 0)) };
  });

/** Presses Tab until the focus is where it was before, or leaves the page. */
async function expectAllInSight(app: Page, first: string): Promise<string[]> {
  await app.evaluate(() => {
    document.querySelectorAll('[data-was-here]').forEach((element) => {
      element.removeAttribute('data-was-here');
    });
  });
  await byId(app, first).focus();
  const names: string[] = [];
  for (;;) {
    const focus = await lookAtFocus(app);
    if (!focus?.isNew) return names;
    names.push(focus.name);
    // WebKit scrolls a frame or two later.
    await expect
      .poll(async () => focus.isInSight || (await lookAtFocus(app))?.isInSight, {
        message: `${focus.name}, after ${String(names.length)} x Tab`,
        intervals: [20, 50, 100],
        timeout: 1000,
      })
      .toBe(true);
    expect(focus.moved).toBe(0);
    await app.keyboard.press('Tab');
  }
}

test.use({ settings: { level: 'advanced' } });

test('the focus goes through the panels, and the page stays where it is', async ({ app }) => {
  // The properties of a picture are long and end with choices.
  await app.evaluate(async () => {
    const canvas = new OffscreenCanvas(8, 8);
    canvas.getContext('2d');
    const file = new Uint8Array(await (await canvas.convertToBlob()).arrayBuffer());
    const { session } = (window as unknown as AppWindow).__polyfinch;
    session.addImage(file, { text: 'Plan', position: [0, 0, 1], width: 1 });
  });
  await settle(app);
  const seen = await expectAllInSight(app, 'mode.object');
  expect(seen).toContain('picture.depth.scene');
  expect(seen).toContain('picture.locked');

  // The arrow keys choose, and they move the focus too.
  await byId(app, 'picture.depth.scene').focus();
  await app.keyboard.press('ArrowRight');
  const next = { name: 'picture.depth.front', isInSight: true, moved: 0 };
  expect(await lookAtFocus(app)).toMatchObject(next);

  const [cube] = await getObjects(app);
  await execute(app, { name: 'edit.start', params: { object: cube?.id ?? 0, kind: 'faces' } });
  await expectAllInSight(app, 'mode.object');
});

for (const [name, key, first, last] of [
  ['settings', 'F9', 'settings.language.tr', 'settings.lengthUnit.auto'],
  ['export', 'Control+e', 'export.target.print', 'export.write'],
] as const) {
  test(`the focus goes through the ${name} window`, async ({ app }) => {
    await app.keyboard.press('Control+a');
    await app.keyboard.press(key);
    expect(await expectAllInSight(app, first)).toContain(last);
  });
}
