import type { Page } from '@playwright/test';
import {
  byId,
  colorDistance,
  execute,
  getCamera,
  getObjects,
  pagePoint,
  settle,
  undo,
  viewColors,
  waitForApp,
} from './app';
import { expect, test } from './test';

const panel = (app: Page) => byId(app, 'panel.printCheck');
const verdict = (app: Page) => byId(app, 'print.verdict');
const row = (app: Page, flaw: string) => byId(app, `print.${flaw}`);
const isReady = (app: Page) => expect(verdict(app)).toHaveAttribute('data-verdict', 'ready');
const widthOf = async (app: Page) => {
  const [first] = await getObjects(app);
  return (first?.boundsMax[0] ?? 0) - (first?.boundsMin[0] ?? 0);
};

/** Instead of everything else a small box whose side is missing on the left. */
async function openBox(app: Page) {
  const objects = (await getObjects(app)).map(({ id }) => id);
  await execute(app, { name: 'object.delete', params: { objects } });
  const shape = { kind: 'cube', size: 0.05 } as const;
  await execute(app, { name: 'object.add', params: { shape, position: [0, 0, 0] } });
  const [box] = await getObjects(app);
  if (!box) throw new Error('There is a box');
  await execute(app, { name: 'edit.start', params: { object: box.id, kind: 'faces' } });
  await execute(app, { name: 'edit.select', params: { elements: { faces: [5] } } });
  await execute(app, { name: 'mesh.delete', params: {} });
  await execute(app, { name: 'edit.stop', params: {} });
  await app.keyboard.press('Home');
  await settle(app);
}

/** Of the lower and the upper edge of the opening. */
async function rimColors(app: Page) {
  const box = await byId(app, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('There is a 3D view');
  const places = [];
  for (const point of [
    [-0.025, -0.012, 0],
    [-0.025, 0.012, 0.05],
  ]) {
    const { x, y } = await pagePoint(app, point);
    places.push({ x: (x - box.x) / box.width, y: (y - box.y) / box.height });
  }
  return viewColors(app, places);
}

test('what is too large is made to fit and goes to the printer', async ({ app }) => {
  await byId(app, 'menu.file').click();
  await byId(app, 'menuItem.printCheck').click();
  await expect(verdict(app)).toHaveText('Henüz hazır değil');
  await expect(row(app, 'tooLarge')).toContainText('Model 100 × 100 × 100 cm');
  // Everything else is fine and says so.
  await expect(row(app, 'thin')).toHaveAttribute('data-state', 'fine');
  await expect(panel(app).locator('li')).toHaveCount(6);

  await byId(app, 'print.repair.shrink').click();
  await expect(verdict(app)).toHaveText('Baskıya hazır');
  expect(await widthOf(app)).toBeCloseTo(0.2, 5);
  await expect(row(app, 'tooLarge')).toContainText('20 × 20 × 20 cm');
  await expect(byId(app, 'print.repair.shrink')).toHaveCount(0);

  await byId(app, 'print.export').click();
  await expect(byId(app, 'export.format.3mf')).toBeChecked();
  // Whoever comes from there needs no way back.
  await expect(byId(app, 'export.checkPrint')).toHaveCount(0);
  await app.keyboard.press('Escape');

  // It was one step.
  await undo(app);
  expect(await widthOf(app)).toBeCloseTo(1, 5);
  await expect(verdict(app)).toHaveText('Henüz hazır değil');
});

test('a hole glows, the view turns to it, and one click closes it', async ({ app }) => {
  await openBox(app);
  const before = await getCamera(app);
  await app.keyboard.press('F3');
  await expect(row(app, 'open')).toContainText('1 açık yeri var');
  // Nobody can say how thick the walls of something open are.
  await expect(row(app, 'thin')).toHaveAttribute('data-state', 'unknown');

  const show = byId(app, 'print.open.show');
  await show.click();
  await expect(show).toHaveAttribute('aria-pressed', 'true');
  await expect(show).toHaveText('Gizle');
  await settle(app);
  expect((await getCamera(app)).yaw).not.toBeCloseTo(before.yaw, 1);
  const shown = await rimColors(app);
  await show.click();
  await settle(app);
  const hidden = await rimColors(app);
  expect(shown).toHaveLength(2);
  shown.forEach((color, index) => {
    expect(colorDistance(color, hidden[index] ?? color)).toBeGreaterThan(25);
  });
  await expect(show).toHaveText('Göster');

  await byId(app, 'print.repair.thicken').click();
  await expect(row(app, 'open')).toHaveAttribute('data-state', 'fine');
  await expect(row(app, 'thin')).toContainText('en ince 2 mm');
  // The box lies on its side, so its upper wall needs a support: no reason not to print.
  await expect(verdict(app)).toHaveText('Basılır, ama şunlara bir bak');
  expect((await getObjects(app))[0]?.modifiers).toHaveLength(1);
  // The settings of the new effect are further down, but the panel stays where it is.
  await expect(verdict(app)).toBeInViewport();
});

test('it follows what is done meanwhile, also when nothing is left', async ({ app }) => {
  await app.keyboard.press('F3');
  await expect(row(app, 'tooLarge')).toHaveAttribute('data-state', 'problem');
  await byId(app, 'tool.select').click();
  await app.keyboard.press('Control+KeyA');
  await app.keyboard.press('Delete');
  await expect(byId(app, 'print.nothing')).toContainText('Basılacak bir şey yok');
  await undo(app);
  await expect(row(app, 'tooLarge')).toHaveAttribute('data-state', 'problem');
  await app.keyboard.press('F3');
  await expect(panel(app)).toHaveCount(0);
});

test('the keyboard is enough', async ({ app }) => {
  await app.keyboard.press('F3');
  await expect(panel(app)).toBeFocused();
  await expect(verdict(app)).toBeVisible();
  await app.keyboard.press('Tab');
  await expect(byId(app, 'print.close')).toBeFocused();
  await app.keyboard.press('Tab');
  await expect(byId(app, 'print.repair.shrink')).toBeFocused();
  await app.keyboard.press('Enter');
  await isReady(app);
  // The button is gone, but the focus has not left with it.
  await expect(panel(app)).toBeFocused();
  await app.keyboard.press('Escape');
  await expect(panel(app)).toHaveCount(0);
});

test('the printer of the user is remembered', async ({ app }) => {
  await app.keyboard.press('F3');
  await expect(panel(app)).toContainText('Yazıcın: 22 × 22 × 25 cm');
  await byId(app, 'print.plate').click();
  for (const side of ['width', 'depth', 'height']) {
    const field = byId(app, `print.plate.${side}`);
    await field.fill('1,2 m');
    await field.press('Enter');
  }
  await isReady(app);
  await expect(panel(app)).toContainText('Yazıcın: 1,2 × 1,2 × 1,2 m');
  await byId(app, 'print.plate').click();
  await expect(byId(app, 'print.plate.width')).toBeHidden();

  app.once('dialog', (dialog) => void dialog.accept());
  await app.reload();
  await waitForApp(app);
  await app.keyboard.press('F3');
  await isReady(app);
});

test('the export for printers leads to it', async ({ app }) => {
  await app.keyboard.press('Control+KeyE');
  await byId(app, 'export.target.game').check({ force: true });
  await expect(byId(app, 'export.checkPrint')).toHaveCount(0);
  await byId(app, 'export.target.print').check({ force: true });
  await byId(app, 'export.checkPrint').click();
  await expect(app.getByRole('dialog')).toHaveCount(0);
  await expect(panel(app)).toBeFocused();
  await expect(verdict(app)).toBeVisible();
});
