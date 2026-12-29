import type { Page } from '@playwright/test';
import { byId, execute, getEditInfo, getObjects, pagePoint, settle, undo, viewFrom } from './app';
import { expect, test } from './test';

const select = (app: Page, ...objects: number[]) =>
  execute(app, { name: 'selection.set', params: { objects } });
const looks = (app: Page) =>
  app.evaluate(() => window.__polyfinch!.session.materials().map(({ look }) => look));
const materialsOf = async (app: Page) => (await getObjects(app)).map(({ materials }) => materials);
const addCube = (app: Page, x: number) =>
  execute(app, {
    name: 'object.add',
    params: { shape: { kind: 'cube', size: 1 }, position: [x, 0, 0] },
  });
/** Only the cube that is there from the beginning, selected. */
async function takeCube(app: Page): Promise<number> {
  const [cube] = await getObjects(app);
  if (!cube) throw new Error('expected a cube');
  await select(app, cube.id);
  return cube.id;
}
/** From the middle of a button to a place on the model; the mouse button stays down. */
async function pull(app: Page, id: string, point: readonly number[]) {
  const button = byId(app, id);
  await button.scrollIntoViewIfNeeded();
  const box = (await button.boundingBox())!;
  await app.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await app.mouse.down();
  const { x, y } = await pagePoint(app, point);
  await app.mouse.move(x, y, { steps: 6 });
}

test('a click makes the selected object of a ready material', async ({ app }) => {
  await takeCube(app);
  await byId(app, 'color.ready.red').click();
  await expect(byId(app, 'tool.material')).toHaveAttribute('aria-pressed', 'false');
  await byId(app, 'material.gold').click();
  await expect(byId(app, 'material.gold')).toHaveAttribute('aria-pressed', 'true');
  // In the solid view it would look like yellow paint.
  await expect(byId(app, 'tool.material')).toHaveAttribute('aria-pressed', 'true');
  expect(await looks(app)).toMatchObject([{ metallic: 1, color: '#ffcb57' }]);
  // It is gold already, but nobody could see that.
  await byId(app, 'tool.material').click();
  await byId(app, 'material.gold').click();
  await expect(byId(app, 'tool.material')).toHaveAttribute('aria-pressed', 'true');

  // Plastic comes in every colour, also in the one that is there.
  await byId(app, 'color.ready.red').click();
  expect(await looks(app)).toMatchObject([{ metallic: 1, color: '#d2433c' }]);
  await byId(app, 'material.plastic').click();
  expect(await looks(app)).toMatchObject([{ metallic: 0, color: '#d2433c' }]);
  for (let step = 0; step < 4; step += 1) await undo(app);
  expect(await materialsOf(app)).toEqual([[]]);
});

test('every ready material has a picture', async ({ app }) => {
  await takeCube(app);
  const pictures = app.locator('[data-tutorial-id^="material."] img');
  await expect(pictures).toHaveCount(24);
  const missing = () =>
    pictures.evaluateAll(
      (all) => all.filter((it) => (it as HTMLImageElement).naturalWidth === 0).length,
    );
  await expect.poll(missing).toBe(0);
});

test('a click covers the selected object with bricks', async ({ app }) => {
  await takeCube(app);
  const brick = byId(app, 'material.brick');
  await brick.click();
  await expect(brick).toHaveAttribute('aria-pressed', 'true');
  // Bumps and gloss are only there in this view.
  await expect(byId(app, 'tool.material')).toHaveAttribute('aria-pressed', 'true');
  const patterns = () =>
    app.evaluate(() => window.__polyfinch!.session.materials().map(({ pattern }) => pattern));
  expect(await patterns()).toEqual(['brick']);

  // A colour tints them, and pressed once more they are as they were.
  await byId(app, 'color.ready.blue').click();
  await expect(brick).toHaveAttribute('aria-pressed', 'true');
  expect(await looks(app)).toMatchObject([{ color: '#3d86d8' }]);
  await brick.click();
  await expect.poll(() => looks(app)).toMatchObject([{ color: '#ffffff' }]);

  await byId(app, 'material.gold').click();
  await expect(brick).toHaveAttribute('aria-pressed', 'false');
  const [gold] = await looks(app);
  expect(gold).toMatchObject({ metallic: 1, color: '#ffcb57' });
  expect(gold).not.toHaveProperty('texture');
  for (let step = 0; step < 4; step += 1) await undo(app);
  expect(await materialsOf(app)).toEqual([[]]);
});

test('a material is dragged onto an object that is not selected', async ({ app }) => {
  const cube = await takeCube(app);
  await addCube(app, 3);
  await select(app, cube);
  await viewFrom(app, 'top');
  await byId(app, 'nav.showAll').click();
  await settle(app);
  await pull(app, 'material.copper', [3, 0, 1]);
  // It can be seen before the button is let go.
  expect((await materialsOf(app)).map((it) => it.length)).toEqual([0, 1]);
  await app.keyboard.press('Escape');
  expect(await materialsOf(app)).toEqual([[], []]);
  await expect(byId(app, 'tool.material')).toHaveAttribute('aria-pressed', 'false');
  await app.mouse.up();

  await pull(app, 'material.copper', [3, 0, 1]);
  await app.mouse.up();
  expect((await materialsOf(app)).map((it) => it.length)).toEqual([0, 1]);
  await undo(app);
  expect(await materialsOf(app)).toEqual([[], []]);

  // Metal plates go the same way.
  await pull(app, 'material.panel', [3, 0, 1]);
  await app.mouse.up();
  expect(await looks(app)).toMatchObject([{ color: '#ffffff', texture: {} }]);
  await undo(app);

  // So does a colour.
  await pull(app, 'color.ready.blue', [3, 0, 1]);
  await app.mouse.up();
  expect(await looks(app)).toMatchObject([{ color: '#3d86d8' }]);
});

test('in the middle of editing one face gets it', async ({ app }) => {
  const cube = await takeCube(app);
  await execute(app, { name: 'edit.start', params: { object: cube, kind: 'faces' } });
  await viewFrom(app, 'top');
  await settle(app);
  await pull(app, 'material.gold', [0.2, 0.2, 1]);
  await app.mouse.up();
  expect(await getEditInfo(app)).toMatchObject({ selected: 0 });
  await execute(app, { name: 'edit.stop', params: {} });
  const [materials] = await materialsOf(app);
  expect(materials).toHaveLength(2);
  expect(materials).toContain(null);
});

test.describe('advanced', () => {
  test.use({ settings: { level: 'advanced' } });

  test('numbers are slid and typed, for one object or for all that have it', async ({ app }) => {
    const cube = await takeCube(app);
    await addCube(app, 3);
    const both = (await getObjects(app)).map(({ id }) => id);
    await select(app, ...both);
    await byId(app, 'material.glossy').click();
    await select(app, cube);

    const roughness = byId(app, 'materials.roughness');
    await roughness.fill('80');
    await roughness.press('Enter');
    // The other one keeps what it had.
    expect(await looks(app)).toHaveLength(2);
    await undo(app);

    await byId(app, 'materials.everywhere').check();
    const slider = byId(app, 'materials.metallic.slider');
    await slider.focus();
    await app.keyboard.press('End');
    expect(await looks(app)).toMatchObject([{ metallic: 1, roughness: 0.06 }]);
    await undo(app);
    expect(await looks(app)).toMatchObject([{ metallic: 0 }]);
  });

  test('materials have names, and go when somebody throws them away', async ({ app }) => {
    await takeCube(app);
    await byId(app, 'material.wood').click();
    const name = byId(app, 'materials.name');
    await expect(name).toHaveValue('Ahşap');
    await name.fill('Table top');
    await name.press('Enter');
    // It is this one that becomes duller, not another one without a name.
    const roughness = byId(app, 'materials.roughness');
    await roughness.fill('80');
    await roughness.press('Enter');
    await expect(name).toHaveValue('Table top');
    expect(await looks(app)).toMatchObject([{ roughness: 0.8 }]);
    await byId(app, 'color.plain').click();
    // One with a name stays, also if nothing has it.
    const [material] = await app.evaluate(() => window.__polyfinch!.session.materials());
    expect(material).toMatchObject({ name: { custom: 'Table top' }, objects: 0 });
    const row = byId(app, `materials.inModel.${String(material!.id)}`);
    await expect(row).toHaveAccessibleName('Table top');
    await row.click();
    expect(await materialsOf(app)).toEqual([[material!.id]]);
    await byId(app, `materials.remove.${String(material!.id)}`).click();
    expect(await materialsOf(app)).toEqual([[]]);
    await undo(app);
    expect(await materialsOf(app)).toEqual([[material!.id]]);
  });
});
