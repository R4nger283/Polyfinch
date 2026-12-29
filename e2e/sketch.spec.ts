import { readFile } from 'node:fs/promises';
import type { Page } from '@playwright/test';
import { byId, chooseFrom, getCamera, getObjects, pagePoint, settle, viewFrom } from './app';
import { expect, test } from './test';

type Place = readonly [number, number, number];

/** On whole pixels, like a real mouse. */
async function goTo(app: Page, place: Place) {
  const found = await pagePoint(app, place);
  const { x, y } = { x: Math.round(found.x), y: Math.round(found.y) };
  await app.mouse.move(x, y, { steps: 4 });
  await settle(app);
  return { x, y };
}
async function clickAt(app: Page, ...places: Place[]) {
  for (const place of places) {
    const { x, y } = await goTo(app, place);
    await app.mouse.click(x, y);
  }
  await settle(app);
}
const corners = (app: Page) => byId(app, 'viewport.sketch').locator('.place');
const strip = (app: Page) => app.locator('footer');
const drawing = async (app: Page) => {
  const objects = await getObjects(app);
  const found = objects.find(({ name }) => name.key === 'shape.drawn');
  if (!found) throw new Error('nothing was drawn');
  return found;
};
const near = (found: readonly number[], wanted: readonly number[], by = 0.03) => {
  wanted.forEach((value, index) => {
    expect(Math.abs((found[index] ?? Infinity) - value), `${String(found)}`).toBeLessThan(by);
  });
};
/** A step beside the starting cube, seen from above: 2 m wide and 1 m deep. */
const STEPS: Place[] = [
  [-2.8, -0.5, 0],
  [-0.8, -0.5, 0],
  [-0.8, 0, 0],
  [-1.8, 0, 0],
  [-1.8, 0.5, 0],
  [-2.8, 0.5, 0],
];

test('a shape is drawn corner by corner, gets its thickness and stays in the file', async ({
  app,
}) => {
  const before = await getCamera(app);
  await byId(app, 'tool.sketch').click();
  await settle(app);
  await expect(byId(app, 'tool.sketch')).toHaveAttribute('aria-pressed', 'true');
  await expect(byId(app, 'sketchBody.thick')).toBeChecked();
  await expect(strip(app)).toContainText('köşelere tıkla');
  // From above, which is where a plan is drawn.
  expect((await getCamera(app)).pitch).toBeCloseTo(Math.PI / 2, 3);

  await clickAt(app, ...STEPS);
  await expect(corners(app)).toHaveCount(6);
  await expect(strip(app)).toContainText('İlk köşeye tıkla: bitir');
  expect(await getObjects(app)).toHaveLength(1);
  await clickAt(app, STEPS[0] as Place);

  const made = await drawing(app);
  near(made.size, [2, 1, 0.2]);
  near(made.boundsMin, [-2.8, -0.5, 0]);
  expect(made).toMatchObject({ selected: true });
  // The view is as it was, and the pencil out of the hand.
  await expect(byId(app, 'tool.move')).toHaveAttribute('aria-pressed', 'true');
  await expect(byId(app, 'viewport.sketch')).toHaveCount(0);
  const after = await getCamera(app);
  expect([after.yaw, after.pitch]).toEqual([before.yaw, before.pitch]);
  await expect(byId(app, 'panel.scene')).toContainText('Çizim');

  const thickness = byId(app, 'lastOperation.thickness');
  await thickness.fill('75 cm');
  await thickness.press('Enter');
  await settle(app);
  near((await drawing(app)).size, [2, 1, 0.75]);

  const saved = app.waitForEvent('download');
  await app.keyboard.press('Control+s');
  const buffer = await readFile(await (await saved).path());
  await byId(app, 'edit.undo').click();
  expect(await getObjects(app)).toHaveLength(1);
  await byId(app, 'edit.redo').click();
  near((await drawing(app)).size, [2, 1, 0.75]);
  await byId(app, 'edit.undo').click();

  const chooser = app.waitForEvent('filechooser');
  await byId(app, 'menu.file').click();
  await byId(app, 'menuItem.openFile').click();
  await byId(app, 'unsaved.discard').click();
  const file = { name: 'basamak.polyfinch', mimeType: 'application/zip', buffer };
  await (await chooser).setFiles(file);
  await expect(byId(app, 'project.name')).toHaveText('basamak');
  near((await drawing(app)).size, [2, 1, 0.75]);
});

test('one half becomes a vase, solid or hollow', async ({ app }) => {
  await byId(app, 'tool.sketch').click();
  await app.getByText('Vazo gibi').click();
  await settle(app);
  await expect(strip(app)).toContainText('kesikli çizginin bir yanına yarısını çiz');
  await expect(byId(app, 'viewport.sketchBack').locator('.axis')).toHaveCount(1);
  expect((await getCamera(app)).pitch).toBe(0);

  await clickAt(app, [0, 0, 0], [0.4, 0, 0], [0.3, 0, 0.5]);
  await goTo(app, [0.6, 0, 1.2]);
  await expect(strip(app)).toContainText('Kesikli çizgiye tıkla: bitir');
  // The other half is shown while one is drawn.
  await expect(byId(app, 'viewport.sketchBack').locator('.mirrored')).toHaveAttribute('d', /L/);
  await clickAt(app, [0.6, 0, 1.2]);
  await goTo(app, [0, 0, 1.2]);
  await expect(strip(app)).toContainText('şekli bitir');
  await clickAt(app, [0, 0, 1.2]);

  const vase = await drawing(app);
  near(vase.size, [1.2, 1.2, 1.2]);
  // Beside the cube that stood in its place, and on the ground.
  expect(vase.boundsMin[0]).toBeGreaterThan(0.5);
  expect(vase.boundsMin[2]).toBe(0);

  await expect(byId(app, 'lastOperation.wall')).toHaveCount(0);
  await chooseFrom(app, 'lastOperation.inside', 'hollow');
  await settle(app);
  await expect(byId(app, 'lastOperation.wall')).toHaveValue('5 cm');
  near((await drawing(app)).size, [1.2, 1.2, 1.2]);
  expect((await drawing(app)).faceCount).toBeGreaterThan(vase.faceCount);
  await app.keyboard.press('Control+z');
  expect(await getObjects(app)).toHaveLength(1);

  // It remembers what was drawn last.
  await byId(app, 'tool.sketch').click();
  await expect(byId(app, 'sketchBody.turned')).toBeChecked();
});

test('one stroke by hand is enough', async ({ app }) => {
  await byId(app, 'tool.sketch').click();
  await settle(app);
  const middle = await pagePoint(app, [-1.8, 0, 0]);
  const at = (part: number) => {
    const angle = part * 2 * Math.PI;
    return [middle.x + 70 * Math.cos(angle), middle.y + 70 * Math.sin(angle)] as const;
  };
  await app.mouse.move(...at(0));
  await app.mouse.down();
  for (let step = 1; step <= 40; step += 1) await app.mouse.move(...at((step / 40) * 0.95));
  await expect(strip(app)).toContainText('Başladığın yere dönüp bırakırsan şekil biter');
  await app.mouse.up();
  await settle(app);
  const { size, faceCount } = await drawing(app);
  expect(Math.abs(size[0] - size[1])).toBeLessThan(0.05 * size[0]);
  // Round, but not a face for every place that the hand has passed.
  expect(faceCount).toBeGreaterThan(14);
  expect(faceCount).toBeLessThan(60);
});

test('a length is typed, and steps are taken back one by one', async ({ app }) => {
  await app.keyboard.press('Shift+Digit9');
  await settle(app);
  await clickAt(app, [-2.6, -1, 0]);
  await goTo(app, [-1, -1, 0]);
  await app.keyboard.type('80 cm');
  await expect(byId(app, 'viewport.sketchLength')).toHaveText('80 cm');
  await app.keyboard.press('Enter');
  await expect(corners(app)).toHaveCount(2);
  await clickAt(app, [-1.2, 1, 0], [-2.2, 1, 0]);
  await app.keyboard.press('Escape');
  await expect(corners(app)).toHaveCount(3);
  // There is nothing else to undo, but this last corner.
  await expect(byId(app, 'edit.undo')).toHaveAttribute('aria-disabled', 'false');
  await byId(app, 'edit.undo').click();
  await expect(corners(app)).toHaveCount(2);
  // What was taken back of a line does not come again, and the model stays as it is.
  await app.keyboard.press('Control+y');
  await expect(app.getByRole('status')).toHaveText('Yinelenecek bir şey yok.');
  // Straight above the end of the typed piece.
  await clickAt(app, [-1.79, -0.4, 0]);
  await app.keyboard.press('Enter');
  near((await drawing(app)).size, [0.8, 0.6]);

  await byId(app, 'tool.sketch').click();
  await settle(app);
  await clickAt(app, [-2.6, 1, 0]);
  await app.keyboard.press('Escape');
  await expect(corners(app)).toHaveCount(0);
  await expect(byId(app, 'tool.sketch')).toHaveAttribute('aria-pressed', 'true');
  await app.keyboard.press('Escape');
  await expect(byId(app, 'tool.move')).toHaveAttribute('aria-pressed', 'true');
});

test('draws on a face, and says why a line without an area is nothing', async ({ app }) => {
  await viewFrom(app, 'front');
  await byId(app, 'tool.sketch').click();
  await settle(app);
  // Whoever looks at a wall wants to draw there.
  expect((await getCamera(app)).pitch).toBe(0);
  await goTo(app, [0.2, -0.5, 0.3]);
  await expect(byId(app, 'viewport.sketchBack').locator('.patch')).toHaveCount(1);
  await clickAt(app, [-0.3, -0.5, 0.3], [0.3, -0.5, 0.3]);
  await app.keyboard.press('Enter');
  await expect(app.getByRole('status')).toContainText('hiçbir alanın çevresini dolanmıyor');
  await expect(corners(app)).toHaveCount(2);
  const end = await goTo(app, [0, -0.5, 0.8]);
  await app.mouse.dblclick(end.x, end.y);
  await settle(app);
  const made = await drawing(app);
  near(made.boundsMin, [-0.3, -0.6, 0.3]);
  near(made.boundsMax, [0.3, -0.5, 0.8]);
});

test('a line that jumps is painted whole', async ({ app, browserName }) => {
  await byId(app, 'tool.sketch').click();
  await settle(app);
  const color = () => byId(app, 'viewport.sketchBack').evaluate((it: SVGElement) => it.style.color);
  const seen: string[] = [];
  for (const step of STEPS.slice(0, 3)) {
    await clickAt(app, step);
    seen.push(await color());
  }
  // No picture shows it here: taking one has WebKit paint everything. So this asks for the reason.
  if (browserName === 'webkit') expect(new Set(seen).size).toBe(3);
  else expect(seen).toEqual(['', '', '']);
});

test('the pencil is only for whole objects', async ({ app }) => {
  await byId(app, 'tool.sketch').click();
  await expect(byId(app, 'sketchBody.thick')).toHaveCount(1);
  await byId(app, 'mode.edit').click();
  await expect(byId(app, 'sketchBody.thick')).toHaveCount(0);
  await expect(byId(app, 'viewport.sketch')).toHaveCount(0);
  await expect(byId(app, 'tool.move')).toHaveAttribute('aria-pressed', 'true');
});
