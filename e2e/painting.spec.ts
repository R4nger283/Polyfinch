import type { Page } from '@playwright/test';
import { byId, execute, getObjects, pagePoint, settle, undo, viewFrom, type Color } from './app';
import { colorsAt, shows } from './looks';
import { expect, test } from './test';

const RED: Color = [210, 67, 60];
const BLUE: Color = [61, 134, 216];
const PLAIN: Color = [204, 204, 204];

/** A sheet on the ground with a point every 5 cm, seen from above, and the brush in the hand. */
async function takeSheet(app: Page): Promise<number> {
  const objects = (await getObjects(app)).map(({ id }) => id);
  await execute(app, { name: 'object.delete', params: { objects } });
  const shape = { kind: 'plane', size: 2, segments: 40 } as const;
  await execute(app, { name: 'object.add', params: { shape, position: [0, 0, 0] } });
  await viewFrom(app, 'top');
  const [sheet] = await getObjects(app);
  if (!sheet) throw new Error('expected a sheet');
  await byId(app, 'tool.paintBrush').click();
  await expect(byId(app, 'tool.paintBrush')).toHaveAttribute('aria-pressed', 'true');
  return sheet.id;
}

async function choose(app: Page, color: string): Promise<void> {
  await byId(app, 'paintBrush.color').click();
  await byId(app, `paintBrush.ready.${color}`).click();
  await app.keyboard.press('Escape');
  await expect(byId(app, `paintBrush.ready.${color}`)).toBeHidden();
}

/** From one place of the model to another. */
async function stroke(app: Page, from: number[], to: number[]): Promise<void> {
  const [start, end] = [await pagePoint(app, from), await pagePoint(app, to)];
  await app.mouse.move(start.x, start.y);
  await app.mouse.down();
  await app.mouse.move(end.x, end.y, { steps: 8 });
  await settle(app);
  await app.mouse.up();
  // The ring around the pointer must not be in the pictures.
  await app.mouse.move(2, 2);
}

test('paints where the brush goes, as one step', async ({ app }) => {
  await takeSheet(app);
  await choose(app, 'red');
  await stroke(app, [-0.6, 0.5, 0], [0.6, 0.5, 0]);
  for (const x of [-0.5, 0, 0.5]) expect(await shows(app, [x, 0.5, 0], RED)).toBe(true);
  expect(await shows(app, [0, -0.5, 0], PLAIN)).toBe(true);

  await choose(app, 'blue');
  await stroke(app, [0, 0.8, 0], [0, 0.2, 0]);
  expect(await shows(app, [0, 0.5, 0], BLUE)).toBe(true);
  expect(await shows(app, [0.5, 0.5, 0], RED)).toBe(true);

  await undo(app);
  expect(await shows(app, [0, 0.5, 0], RED)).toBe(true);
  await undo(app);
  expect(await shows(app, [0, 0.5, 0], PLAIN)).toBe(true);
});

test('takes paint off with the eraser and with Ctrl, down to the colour below', async ({ app }) => {
  const sheet = await takeSheet(app);
  await execute(app, {
    name: 'object.setMaterial',
    params: { objects: [sheet], paint: { change: { color: '#3d86d8' } } },
  });
  await choose(app, 'red');
  await stroke(app, [-0.6, 0, 0], [0.6, 0, 0]);
  expect(await shows(app, [0, 0, 0], RED)).toBe(true);

  await app.keyboard.down('Control');
  await stroke(app, [-0.6, 0, 0], [-0.4, 0, 0]);
  await app.keyboard.up('Control');
  expect(await shows(app, [-0.5, 0, 0], BLUE)).toBe(true);
  expect(await shows(app, [0.3, 0, 0], RED)).toBe(true);

  await byId(app, 'paintBrush.eraser').click();
  await expect(byId(app, 'paintBrush.eraser')).toHaveAttribute('aria-pressed', 'true');
  await stroke(app, [0.2, 0, 0], [0.6, 0, 0]);
  expect(await shows(app, [0.3, 0, 0], BLUE)).toBe(true);

  // Whoever chooses a colour wants to paint again.
  await choose(app, 'red');
  await expect(byId(app, 'paintBrush.eraser')).toHaveAttribute('aria-pressed', 'false');
});

test('Esc while the button is down leaves everything as it was', async ({ app }) => {
  await takeSheet(app);
  await choose(app, 'red');
  const [start, end] = [await pagePoint(app, [-0.5, 0, 0]), await pagePoint(app, [0.5, 0, 0])];
  await app.mouse.move(start.x, start.y);
  await app.mouse.down();
  await app.mouse.move(end.x, end.y, { steps: 5 });
  await settle(app);
  await app.keyboard.press('Escape');
  await app.mouse.up();
  await app.mouse.move(2, 2);
  expect(await shows(app, [0, 0, 0], PLAIN)).toBe(true);
  // The brush is still there.
  await expect(byId(app, 'tool.paintBrush')).toHaveAttribute('aria-pressed', 'true');
});

test('says that a cube has too few points, and divides it with one click', async ({ app }) => {
  // The brush is among the colours, which are there for something selected.
  const objects = (await getObjects(app)).map(({ id }) => id);
  await execute(app, { name: 'selection.set', params: { objects } });
  await viewFrom(app, 'top');
  await byId(app, 'tool.paintBrush').click();
  await choose(app, 'red');
  await stroke(app, [0.1, 0.1, 1], [0.2, 0.1, 1]);
  const refine = byId(app, 'notice.refine');
  await expect(refine).toBeVisible();
  await refine.click();
  await expect(refine).toBeHidden();

  await stroke(app, [-0.2, 0.1, 1], [0.2, 0.1, 1]);
  expect(await shows(app, [0, 0.1, 1], RED)).toBe(true);
  // It stays where the brush has been.
  const [corner] = await colorsAt(app, [[0.4, -0.4, 1]]);
  expect(corner![0] - corner![2]).toBeLessThan(40);
});
