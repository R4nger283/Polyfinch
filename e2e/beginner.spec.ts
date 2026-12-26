/** What somebody meets who tries things out without a lesson, in the smallest window. */
import type { Page } from '@playwright/test';
import { byId, getEditInfo, getObjects, pagePoint, settle } from './app';
import { begin, inSight, onArrow } from './guide';
import { expect, test } from './test';

async function clickOn(app: Page, point: readonly number[]): Promise<void> {
  const { x, y } = await inSight(app, point);
  await app.mouse.click(x, y);
  await settle(app);
}
/** The widest part of the strip at the bottom; more than the window is cut off. */
const stripEnd = (app: Page) =>
  app
    .locator('footer')
    .evaluate((strip) =>
      Math.max(
        ...[...strip.querySelectorAll('*')].map((part) => part.getBoundingClientRect().right),
      ),
    );
const triangle = 'v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n';
async function drop(app: Page, name: string, content: string): Promise<void> {
  const dataTransfer = await app.evaluateHandle(
    ([name, content]) => {
      const transfer = new DataTransfer();
      transfer.items.add(new File([content], name));
      return transfer;
    },
    [name, content] as const,
  );
  for (const event of ['dragenter', 'dragover', 'drop']) {
    await app.dispatchEvent('body', event, { dataTransfer });
  }
}

test('a length with its unit can be typed while dragging', async ({ app }) => {
  await clickOn(app, [0, -0.5, 0.5]);
  await byId(app, 'tool.resize').click();
  const cube = (await getObjects(app))[0]!;
  const from = await onArrow(app, cube, 2, 88);
  await app.mouse.move(from.x, from.y);
  await app.mouse.down();
  await app.mouse.move(from.x, from.y + 20, { steps: 4 });
  await expect(app.locator('footer')).toContainText('30 cm');
  await app.keyboard.type('56 cm');
  await app.mouse.up();
  await settle(app);
  expect((await getObjects(app))[0]!.size[2]).toBeCloseTo(0.56, 5);
});

for (const view of ['view.front', null]) {
  test(`a new shape can be reached at once (${view ?? 'at the start'})`, async ({ app }) => {
    if (view) await byId(app, view).click();
    await byId(app, 'tool.addCylinder').click();
    await settle(app);
    const { boundsMin, boundsMax } = (await getObjects(app))[1]!;
    const middle = boundsMin.map((low, axis) => (low + boundsMax[axis]!) / 2);
    const ends = [boundsMin[0], boundsMax[0]].map((x) => [x, middle[1]!, middle[2]!]);
    // `inSight` fails if anything lies over them.
    for (const end of ends) await inSight(app, end);
  });
}

test('during a lesson, "show all" keeps the model beside the panel', async ({ app }) => {
  await begin(app, '02-masa');
  await byId(app, 'view.front').click();
  await byId(app, 'nav.showAll').click();
  await settle(app);
  for (const x of [-0.5, 0.5]) await inSight(app, [x, -0.5, 0.5]);
  // Without the panel the model stands in the middle again.
  await byId(app, 'lesson.leave').click();
  await byId(app, 'nav.showAll').click();
  await settle(app);
  const box = (await byId(app, 'viewport.canvas').boundingBox())!;
  expect((await pagePoint(app, [0, 0, 0.5])).x).toBeCloseTo(box.x + box.width / 2, 0);
});

test('the menus fit into the window', async ({ app }) => {
  for (const mode of ['object', 'edit']) {
    await byId(app, `mode.${mode}`).click();
    for (const menu of ['file', 'edit', 'help']) {
      await byId(app, `menu.${menu}`).click();
      const hidden = await app
        .getByRole('menu')
        .evaluate(({ scrollHeight, clientHeight }) => scrollHeight - clientHeight);
      expect(hidden, `${mode}, ${menu}`).toBe(0);
      await app.keyboard.press('Escape');
    }
  }
});

test('the side that moves under the pointer does not look switched on', async ({ app }) => {
  const colour = (id: string) =>
    byId(app, id).evaluate((button) => getComputedStyle(button).backgroundColor);
  await byId(app, 'view.back').hover();
  expect(await colour('view.back')).not.toBe(await colour('tool.move'));
});

test('a long place can be read as a whole', async ({ app }) => {
  await clickOn(app, [0, -0.5, 0.5]);
  for (const side of ['x', 'y', 'z']) {
    await byId(app, `object.size.${side}`).fill('50 cm');
    await byId(app, `object.size.${side}`).press('Enter');
  }
  const place = byId(app, 'object.position.x');
  await place.fill('-209,62 cm');
  await place.press('Enter');
  await expect(place).toHaveValue('-209,62');
  const cutOff = await place.evaluate((field) => field.scrollWidth - field.clientWidth);
  expect(cutOff).toBe(0);
});

test('a file that is dropped while editing says that editing has ended', async ({ app }) => {
  await byId(app, 'mode.edit').click();
  await drop(app, 'kaide.obj', triangle);
  await byId(app, 'import.keep').click();
  await expect(app.getByRole('status')).toContainText('Düzenleme bitti');
  expect(await getEditInfo(app)).toBeNull();
  // One step back leads to where the user was.
  await byId(app, 'edit.undo').click();
  expect(await getEditInfo(app)).not.toBeNull();
  await byId(app, 'mode.object').click();
  await drop(app, 'kaide.obj', triangle);
  await expect(byId(app, 'import.keep')).toBeVisible();
  await expect(app.getByText('Düzenleme bitti')).toHaveCount(0);
});

test('a button that cannot be pressed looks like it', async ({ app }) => {
  await app.keyboard.press('Control+e');
  const write = app.locator('.button-main');
  const colour = () => write.evaluate((button) => getComputedStyle(button).backgroundColor);
  const usual = await colour();
  await app.keyboard.press('Escape');
  await app.keyboard.press('Control+a');
  await app.keyboard.press('Delete');
  await app.keyboard.press('Control+e');
  await expect(write).toBeDisabled();
  expect(await colour()).not.toBe(usual);
});

for (const language of ['tr', 'en'] as const) {
  test.describe(`in ${language}`, () => {
    test.use({ settings: { language } });

    test('what a tool says about selected faces fits into the strip', async ({ app }) => {
      await byId(app, 'mode.edit').click();
      await clickOn(app, [0, -0.5, 0.5]);
      for (const tool of ['move', 'rotate', 'resize', 'extrude', 'inset', 'bevel', 'bisect']) {
        await byId(app, `tool.${tool}`).click();
        await settle(app);
        expect(await stripEnd(app), tool).toBeLessThanOrEqual(1280);
      }
    });

    test('what the pencil says fits into the strip at every step', async ({ app }) => {
      const canvas = byId(app, 'viewport.canvas');
      const fits = async (step: string) => {
        await settle(app);
        expect(await stripEnd(app), step).toBeLessThanOrEqual(1280);
      };
      await byId(app, 'tool.sketch').click();
      for (const body of ['thick', 'turned']) {
        await byId(app, `sketchBody.${body}`).click({ force: true });
        await fits(`${body}: nothing yet`);
        for (const [x, y] of [
          [500, 300],
          [600, 300],
          [600, 200],
          [540, 150],
        ] as const) {
          await canvas.click({ position: { x, y } });
          await canvas.hover({ position: { x: x - 30, y: y - 30 } });
          await fits(`${body}: a corner at ${String(x)}, ${String(y)}`);
        }
        await app.keyboard.type('12');
        await fits(`${body}: a length`);
      }
    });
  });
}
