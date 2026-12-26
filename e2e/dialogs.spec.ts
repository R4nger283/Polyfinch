import type { Page } from '@playwright/test';
import { byId, getObjects, pagePoint, setCamera, getCamera, viewFrom, waitForApp } from './app';
import { expect, test } from './test';

const search = (app: Page) => byId(app, 'commands.query');

test('Space finds a tool by its name, its Blender name or its description', async ({ app }) => {
  await app.keyboard.press('Space');
  await expect(search(app)).toBeFocused();
  await expect(byId(app, 'command.addIcosphere')).toHaveCount(0);
  // Typed on an English keyboard, without the Turkish letters.
  await search(app).fill('yercekimi');
  await expect(byId(app, 'dialog.commands')).toContainText('Böyle bir araç ya da ders yok');
  await search(app).fill('halka');
  await app.keyboard.press('Enter');
  await expect(byId(app, 'dialog.commands')).toHaveCount(0);
  expect((await getObjects(app))[1]?.name.key).toBe('shape.torus');

  await app.keyboard.press('Space');
  await search(app).fill('ico sphere');
  await expect(byId(app, 'command.addIcosphere')).toContainText('Gelişmiş');
  await app.keyboard.press('Escape');
  await expect(search(app)).toHaveCount(0);
});

test('Space opens the search even after a click on a button, but still presses with Tab', async ({
  app,
}) => {
  await byId(app, 'tool.addSphere').click();
  await app.keyboard.press('Space');
  await expect(search(app)).toBeFocused();
  expect(await getObjects(app)).toHaveLength(2);
  await app.keyboard.press('Escape');

  await byId(app, 'tool.addSphere').focus();
  await app.keyboard.press('Space');
  await expect(search(app)).toHaveCount(0);
  expect(await getObjects(app)).toHaveLength(3);
});

test('keys do nothing to the model while a window or a menu is open', async ({ app }) => {
  await app.keyboard.press('Control+a');
  for (const open of [
    () => app.keyboard.press('F9'),
    () => app.keyboard.press('F1'),
    () => byId(app, 'menu.edit').click(),
  ]) {
    await open();
    await app.keyboard.press('Delete');
    await app.keyboard.press('Escape');
    await expect(app.getByRole('dialog')).toHaveCount(0);
    expect(await getObjects(app)).toHaveLength(1);
  }
  await app.keyboard.press('Delete');
  expect(await getObjects(app)).toHaveLength(0);
});

test('the edit menu runs tools, and "rename" leads into the field', async ({ app }) => {
  await app.keyboard.press('Control+a');
  await byId(app, 'menu.edit').click();
  await byId(app, 'menuItem.duplicate').click();
  expect(await getObjects(app)).toHaveLength(2);

  await byId(app, 'menu.edit').click();
  await byId(app, 'menuItem.rename').click();
  await expect(byId(app, 'scene.rename')).toBeFocused();
  await app.keyboard.type('Ayak');
  await app.keyboard.press('Enter');
  await expect(byId(app, 'panel.scene')).toContainText('Ayak');
});

test('the unit of length applies everywhere and is remembered', async ({ app }) => {
  await app.keyboard.press('Control+a');
  await app.keyboard.press('F9');
  await byId(app, 'settings.lengthUnit.cm').check({ force: true });
  await app.keyboard.press('Escape');
  await expect(byId(app, 'object.size.x')).toHaveValue('100');
  await expect(byId(app, 'viewport.gridScale')).toHaveText('Bir kare: 100 cm');

  // A number typed during a drag means centimetres as well.
  await viewFrom(app, 'front');
  await setCamera(app, { ...(await getCamera(app)), distance: 6 });
  const from = await pagePoint(app, [0.4, -0.5, 0.15]);
  await app.mouse.move(from.x, from.y);
  await app.mouse.down();
  await app.mouse.move(from.x + 40, from.y, { steps: 4 });
  await app.keyboard.press('x');
  await app.mouse.move(from.x + 50, from.y, { steps: 2 });
  await app.keyboard.type('25');
  await expect(byId(app, 'viewport.measure')).toHaveText('X 25 cm');
  await app.keyboard.press('Enter');
  await app.mouse.up();
  const [cube] = await getObjects(app);
  expect(cube?.transform.position[0]).toBeCloseTo(0.25, 5);

  await app.reload();
  await waitForApp(app);
  await expect(byId(app, 'viewport.gridScale')).toHaveText('Bir kare: 100 cm');
});

test('shortcuts can be changed in advanced mode, but not to a key that is taken', async ({
  app,
}) => {
  await app.keyboard.press('F1');
  await expect(byId(app, 'dialog.shortcuts')).toContainText('Taşı');
  await expect(byId(app, 'shortcuts.addCube')).toHaveCount(0);
  await app.keyboard.press('Escape');

  await byId(app, 'level.switch').click();
  await app.keyboard.press('F1');
  const keys = byId(app, 'shortcuts.addCube');
  await keys.click();
  await app.keyboard.press('Control+d');
  await expect(byId(app, 'dialog.shortcuts')).toContainText('Bu tuş dolu: Çoğalt');
  await keys.click();
  await app.keyboard.press('Quote');
  await expect(byId(app, 'dialog.shortcuts')).toContainText('Bu tuş kullanılamıyor');
  // Esc gives up on the key, not on the window.
  await keys.click();
  await app.keyboard.press('Escape');
  await expect(byId(app, 'dialog.shortcuts')).toBeVisible();
  await keys.click();
  await app.keyboard.press('Control+Shift+Digit9');
  await expect(keys).toHaveText('Ctrl + Shift + 9');
  await app.keyboard.press('Escape');

  await app.keyboard.press('Shift+1');
  expect(await getObjects(app)).toHaveLength(1);
  await app.keyboard.press('Control+Shift+Digit9');
  expect(await getObjects(app)).toHaveLength(2);

  await app.keyboard.press('F1');
  await byId(app, 'shortcuts.reset').click();
  await expect(keys).toHaveText('Shift + 1');
});
