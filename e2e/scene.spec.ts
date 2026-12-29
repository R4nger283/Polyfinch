import type { Page } from '@playwright/test';
import { byId, execute, getObjects, settle, type AppWindow } from './app';
import { expect, test } from './test';

async function first(app: Page) {
  const [object] = await getObjects(app);
  if (!object) throw new Error('no object');
  return object;
}
/** Selects the starting cube in the list; its id is not 1. */
async function selectCube(app: Page) {
  const { id } = await first(app);
  await byId(app, `scene.object.${String(id)}`).click();
  return id;
}
async function enter(app: Page, id: string, text: string) {
  await byId(app, id).fill(text);
  await byId(app, id).press('Enter');
}
const near = (values: readonly number[]) =>
  values.map((value) => expect.closeTo(value, 4) as unknown);
const status = (app: Page) => app.getByRole('status');

test('an object gets a name: in the properties, with F2 and with a double click', async ({
  app,
}) => {
  const id = await selectCube(app);
  const row = byId(app, `scene.object.${String(id)}`);
  await enter(app, 'object.name', 'Masa');
  await expect(row).toHaveText('Masa');

  await app.keyboard.press('F2');
  await expect(byId(app, 'scene.rename')).toBeFocused();
  // Letters are text here, not shortcuts.
  await app.keyboard.type('wqh');
  await app.keyboard.press('Escape');
  await expect(row).toHaveText('Masa');
  expect((await first(app)).visible).toBe(true);

  await row.dblclick();
  await app.keyboard.type('Sehpa');
  await app.keyboard.press('Enter');
  await expect(row).toHaveText('Sehpa');
  await expect(byId(app, 'object.name')).toHaveValue('Sehpa');

  await enter(app, 'object.name', '');
  await expect(row).toHaveText('Küp');
  await app.keyboard.press('Control+z');
  await expect(row).toHaveText('Sehpa');
});

test('the properties are made before something is selected, and hidden while nothing is', async ({
  app,
}) => {
  const [cube] = await getObjects(app);
  if (!cube) throw new Error('expected a cube');
  const select = (...objects: number[]) =>
    execute(app, { name: 'selection.set', params: { objects } });
  const width = byId(app, 'object.size.x');
  const red = byId(app, 'color.ready.red');
  await select();
  for (const part of [width, red]) {
    await expect(part).toBeAttached();
    await expect(part).toBeHidden();
  }
  // The same button is shown, not a new one.
  const button = await red.elementHandle();
  await select(cube.id);
  await expect(red).toBeVisible();
  expect(await red.evaluate((now, before) => now === before, button)).toBe(true);

  await execute(app, {
    name: 'object.add',
    params: { shape: { kind: 'cube', size: 0.5 }, position: [2, 0, 0] },
  });
  await expect(width).toHaveValue('50');
  // What it was made for is gone; the next one still finds everything.
  await app.keyboard.press('Delete');
  await expect(width).toBeHidden();
  await select(cube.id);
  await expect(width).toHaveValue('1');
  await red.click();
  expect((await getObjects(app))[0]?.materials).not.toEqual([null]);
  // Not even what somebody was typing is left when it is about something again.
  await width.fill('77');
  await expect(width).toHaveValue('77');
  await select();
  await select(cube.id);
  await expect(width).toHaveValue('1');
  expect((await first(app)).size[0]).toBe(1);
  await app.keyboard.press('Delete');
  await expect(red).not.toBeAttached();
});

test('what is being typed for one object never reaches another', async ({ app }) => {
  const cube = await first(app);
  await execute(app, {
    name: 'object.add',
    params: { shape: { kind: 'cube', size: 0.5 }, position: [2, 0, 0] },
  });
  const select = (object: number) =>
    execute(app, { name: 'selection.set', params: { objects: [object] } });
  await select(cube.id);
  const [width, name] = [byId(app, 'object.size.x'), byId(app, 'object.name')];
  const before = await getObjects(app);
  const small = before.find(({ id }) => id !== cube.id);
  if (!small) throw new Error('expected a second cube');
  // Something else than a click selects the other one, so nobody leaves the field.
  for (const [field, text] of [
    [width, '77'],
    [name, 'Table'],
  ] as const) {
    await select(cube.id);
    await field.fill(text);
    await select(small.id);
    await expect(field).toBeFocused();
    await expect(field).not.toHaveValue(text);
    await field.press('Enter');
    await expect(field).not.toBeFocused();
  }
  const sizeAndName = (objects: typeof before) => objects.map(({ size, name }) => ({ size, name }));
  expect(sizeAndName(await getObjects(app))).toEqual(sizeAndName(before));
});

test('place, rotation and size are typed as real measures', async ({ app }) => {
  await selectCube(app);
  await enter(app, 'object.size.x', '25 cm');
  await enter(app, 'object.size.z', '0,5');
  await enter(app, 'object.position.x', '-1.5');
  await enter(app, 'object.rotation.z', '45');
  const object = await first(app);
  expect(object.size).toEqual(near([0.25, 1, 0.5]));
  expect(object.transform.position).toEqual(near([-1.5, 0, 0]));
  expect(object.degrees).toEqual(near([0, 0, 45]));
  await expect(byId(app, 'object.position.x')).toHaveValue('-1,5');

  await byId(app, 'object.position.y').press('ArrowUp');
  await byId(app, 'object.position.y').press('ArrowUp');
  expect((await first(app)).transform.position).toEqual(near([-1.5, 0.2, 0]));
});

test('a field that is only visited changes nothing, and nonsense is explained', async ({ app }) => {
  const id = await selectCube(app);
  // More digits than the field shows.
  const position: [number, number, number] = [0.123456, 0, 0];
  await execute(app, { name: 'object.setPosition', params: { object: id, position } });
  await byId(app, 'object.position.x').click();
  await byId(app, 'object.position.y').click();
  expect((await first(app)).transform.position[0]).toBeCloseTo(0.123456, 6);

  await enter(app, 'object.size.x', 'uzun');
  await expect(status(app)).toContainText('Bu bir sayı değil');
  await expect(byId(app, 'object.size.x')).toHaveValue('1');
  await enter(app, 'object.size.x', '0');
  await expect(status(app)).toContainText('çok küçülecekti');
  await expect(byId(app, 'object.size.x')).toHaveValue('1');
  await byId(app, 'object.size.x').fill('7');
  await byId(app, 'object.size.x').press('Escape');
  expect((await first(app)).size).toEqual([1, 1, 1]);
});

test('a flat object has no height to type', async ({ app }) => {
  await byId(app, 'tool.addPlane').click();
  await expect(byId(app, 'object.size.x')).toBeVisible();
  await expect(byId(app, 'object.size.z')).toHaveCount(0);
});

test('objects can be hidden, and a chip reminds of them', async ({ app }) => {
  await byId(app, 'tool.addSphere').click();
  const chip = byId(app, 'tool.showHidden');
  await expect(chip).toHaveCount(0);
  await app.keyboard.press('h');
  await expect(chip).toHaveText('1 nesne gizli');
  let [cube, sphere] = await getObjects(app);
  expect([cube?.visible, sphere?.visible, sphere?.selected]).toEqual([true, false, false]);
  // Nothing is selected any more, so nothing invisible can be deleted by accident.
  await app.keyboard.press('Delete');
  expect(await getObjects(app)).toHaveLength(2);

  await byId(app, `scene.visible.${String(cube?.id)}`).click();
  await expect(chip).toHaveText('2 nesne gizli');
  await chip.click();
  await expect(chip).toHaveCount(0);
  [cube, sphere] = await getObjects(app);
  expect([cube?.visible, sphere?.visible]).toEqual([true, true]);

  await byId(app, 'tool.selectAll').click();
  await expect(byId(app, 'panel.properties')).toContainText('2 nesne seçili');
});

test('the last action can be adjusted without adding steps', async ({ app }) => {
  const panel = byId(app, 'panel.lastOperation');
  await expect(panel).toContainText('Bir araç kullandığında');
  await byId(app, 'tool.addCylinder').click();
  await expect(panel).toContainText('Şekil ekleme');
  const cylinder = async () => (await getObjects(app))[1];

  await enter(app, 'lastOperation.segments', '6');
  expect((await cylinder())?.pointCount).toBe(12);
  await enter(app, 'lastOperation.height', '2,5');
  expect((await cylinder())?.size[2]).toBeCloseTo(2.5, 5);
  await panel.getByRole('button', { name: 'Yükseklik: artır' }).click();
  expect((await cylinder())?.size[2]).toBeCloseTo(2.6, 5);
  await expect(byId(app, 'lastOperation.height')).toHaveValue('2,6 m');

  await enter(app, 'lastOperation.segments', '2');
  await expect(status(app)).toContainText('3 ile 512');
  await expect(byId(app, 'lastOperation.segments')).toHaveValue('6');

  await app.keyboard.press('Control+z');
  expect(await getObjects(app)).toHaveLength(1);
  await app.keyboard.press('Control+y');
  expect((await cylinder())?.size[2]).toBeCloseTo(2.6, 5);
  await settle(app);

  await app.keyboard.press('Control+d');
  await enter(app, 'lastOperation.y', '3');
  const [, original, copy] = await getObjects(app);
  const y = (object: typeof copy) => object?.transform.position[1] ?? NaN;
  expect(y(copy) - y(original)).toBeCloseTo(3, 4);
});

test('a long scene list does not slow down dragging', async ({ app }) => {
  const { id } = await first(app);
  const milliseconds = await app.evaluate(async (first) => {
    const { session } = (window as unknown as AppWindow).__polyfinch;
    const frame = () => new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve)));
    for (let count = 1; count < 512; count *= 2) {
      const objects = session.objects().map(({ id }) => id);
      const params = { objects, offset: [1.5, 0, 0] as [number, number, number], linked: true };
      session.execute({ name: 'object.duplicate', params });
    }
    session.execute({ name: 'selection.set', params: { objects: [first] } });
    await frame();
    const start = performance.now();
    for (let step = 1; step <= 5; step += 1) {
      session.preview({ name: 'object.move', params: { objects: [first], offset: [step, 0, 0] } });
      await frame();
    }
    session.cancel();
    return (performance.now() - start) / 5;
  }, id);
  // About 80 ms without a graphics card. It was well over a second when every row was given the
  // whole list, because the development version of React compares everything a row is given.
  expect(milliseconds).toBeLessThan(400);
});
