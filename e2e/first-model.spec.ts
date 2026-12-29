import { readFile } from 'node:fs/promises';
import type { Page } from '@playwright/test';
import { byId, getObjects, settle, viewColors } from './app';
import { expect, test } from './test';

/**
 * The first goal of the program: a table and a chair out of basic shapes, saved
 * and opened again. Only with what is on the screen, no commands behind its back.
 */
type Vector = readonly [number, number, number];

async function type(app: Page, id: string, text: string) {
  await byId(app, id).fill(text);
  await byId(app, id).press('Enter');
}
/** Gives the only selected object its size and place, in centimetres. */
async function shape(app: Page, size: Vector, place: Vector) {
  for (const [index, axis] of (['x', 'y', 'z'] as const).entries()) {
    await type(app, `object.size.${axis}`, `${String(size[index])} cm`);
  }
  for (const [index, axis] of (['x', 'y', 'z'] as const).entries()) {
    await type(app, `object.position.${axis}`, `${String(place[index])} cm`);
  }
}
async function add(app: Page, tool: string, size: Vector, place: Vector) {
  await byId(app, `tool.${tool}`).click();
  await shape(app, size, place);
}
async function legs(app: Page, [x, y]: readonly [number, number], height: number, at = 0) {
  for (const [side, front] of [
    [-1, -1],
    [1, -1],
    [-1, 1],
    [1, 1],
  ] as const) {
    await add(app, 'addCylinder', [5, 5, height], [at + side * x, front * y, 0]);
  }
}
/** Groups everything that stands alone in the list, from the first row to the last one. */
async function group(app: Page, from: number, name: string) {
  const ids = (await getObjects(app)).slice(from).map(({ id }) => id);
  for (const [index, id] of ids.entries()) {
    const modifiers = index === 0 ? [] : (['Shift'] as const);
    await byId(app, `scene.object.${String(id)}`).click({ modifiers: [...modifiers] });
  }
  await app.keyboard.press('Control+g');
  await type(app, 'group.name', name);
}
const choose = async (app: Page, entry: string) => {
  await byId(app, 'menu.file').click();
  await byId(app, `menuItem.${entry}`).click();
};
const listed = (app: Page) => byId(app, 'panel.scene').locator('.list-row').allInnerTexts();
/** Without the selection, which may differ after opening a file. */
const scene = async (app: Page) =>
  (await getObjects(app)).map((object) => ({ ...object, selected: false }));

test('a table and a chair are built, undone, saved, opened and exported', async ({ app }) => {
  test.slow();
  const start = await scene(app);
  const [cube] = await getObjects(app);
  await byId(app, `scene.object.${String(cube?.id)}`).click();
  await type(app, 'object.name', 'Tabla');
  await shape(app, [120, 70, 4], [0, 0, 71]);
  await legs(app, [55, 30], 71);
  await group(app, 0, 'Masa');

  await add(app, 'addCube', [45, 45, 4], [100, 0, 41]);
  await add(app, 'addCube', [4, 45, 45], [120.5, 0, 45]);
  await legs(app, [19, 19], 41, 100);
  await group(app, 5, 'Sandalye');
  await byId(app, 'nav.showAll').click();
  await settle(app);

  const built = await scene(app);
  expect(built).toHaveLength(11);
  expect(await listed(app)).toEqual(expect.arrayContaining(['Masa\n5', 'Sandalye\n6', 'Tabla']));
  const [middle, sky] = await viewColors(app, [
    // The top of the table, and the ground in front of it.
    { x: 0.45, y: 0.38 },
    { x: 0.45, y: 0.97 },
  ]);
  expect(middle).not.toEqual(sky);

  // Everything can be taken back, down to the first cube, and done again.
  const undoButton = byId(app, 'edit.undo');
  let steps = 0;
  while ((await undoButton.getAttribute('aria-disabled')) !== 'true') {
    await undoButton.click();
    steps += 1;
    expect(steps).toBeLessThan(200);
  }
  expect(await scene(app)).toEqual(start);
  for (let step = 0; step < steps; step += 1) await byId(app, 'edit.redo').click();
  expect(await scene(app)).toEqual(built);

  const saved = app.waitForEvent('download');
  await app.keyboard.press('Control+s');
  const buffer = await readFile(await (await saved).path());
  await choose(app, 'newFile');
  await expect.poll(async () => (await getObjects(app)).length).toBe(1);
  const chooser = app.waitForEvent('filechooser');
  await choose(app, 'openFile');
  const file = { name: 'oda.polyfinch', mimeType: 'application/zip', buffer };
  await (await chooser).setFiles(file);
  await expect(byId(app, 'project.name')).toHaveText('oda');
  expect(await scene(app)).toEqual(built);
  expect(await listed(app)).toEqual(expect.arrayContaining(['Masa\n5', 'Sandalye\n6', 'Tabla']));

  await choose(app, 'exportFile');
  await expect(byId(app, 'export.size')).toHaveText(
    'Modelin 1,825 m genişliğinde, 70 cm derinliğinde ve 90 cm yüksekliğinde.',
  );
  await byId(app, 'export.target.program').check({ force: true });
  await expect(byId(app, 'export.format.gltf')).toBeChecked();
  const exported = app.waitForEvent('download');
  await byId(app, 'export.write').click();
  // Kept for a look with another program.
  await (await exported).saveAs(test.info().outputPath('oda.glb'));
  await app.screenshot({ path: test.info().outputPath('oda.png') });
});
