import type { Page } from '@playwright/test';
import { byId, getObjects, settle } from './app';
import { expect, test } from './test';

const names = async (app: Page) =>
  (await getObjects(app)).map(({ name }) => `${name.key} ${name.number}`);
const status = (app: Page) => app.getByRole('status');

test('every basic shape has a button, and new ones stand side by side', async ({ app }) => {
  const shapes = ['Cube', 'Sphere', 'Cylinder', 'Cone', 'Plane', 'Torus'];
  for (const shape of shapes) await byId(app, `tool.add${shape}`).click();
  const objects = await getObjects(app);
  expect(objects.map(({ name }) => name.key).slice(1)).toEqual(
    shapes.map((shape) => `shape.${shape.toLowerCase()}`),
  );
  expect(objects.map(({ selected }) => selected)).toEqual([...shapes.map(() => false), true]);
  objects.forEach((a, index) => {
    for (const b of objects.slice(index + 1)) {
      const apart = [0, 1].some(
        (axis) =>
          (a.boundsMax[axis] ?? 0) <= (b.boundsMin[axis] ?? 0) ||
          (b.boundsMax[axis] ?? 0) <= (a.boundsMin[axis] ?? 0),
      );
      expect(apart, `${a.name.key} and ${b.name.key}`).toBe(true);
    }
  });
  await expect(byId(app, 'panel.scene')).toContainText('Silindir');
  // What a beginner does not need is not among the others either.
  await byId(app, 'tool.moreShapes').click();
  await expect(byId(app, 'popover.shapes')).toContainText('Şekillerim');
  await expect(byId(app, 'menuItem.addIcosphere')).toHaveCount(0);
});

test('undo and redo work with buttons and keys, and say when there is nothing left', async ({
  app,
}) => {
  await expect(byId(app, 'edit.undo')).toHaveAttribute('aria-disabled', 'true');
  await byId(app, 'tool.addSphere').click();
  await byId(app, 'tool.addCone').click();
  await expect(byId(app, 'edit.undo')).toHaveAttribute('aria-disabled', 'false');

  await byId(app, 'edit.undo').click();
  expect(await names(app)).toEqual(['shape.cube 1', 'shape.sphere 1']);
  await app.keyboard.press('Control+z');
  expect(await names(app)).toEqual(['shape.cube 1']);
  await app.keyboard.press('Control+z');
  await expect(status(app)).toContainText('Geri alınacak bir şey yok');

  await byId(app, 'edit.redo').click();
  await expect(status(app)).toBeEmpty();
  await app.keyboard.press('Control+y');
  expect(await names(app)).toHaveLength(3);
  await app.keyboard.press('Control+z');
  await app.keyboard.press('Control+Shift+z');
  expect(await names(app)).toHaveLength(3);
  await app.keyboard.press('Control+y');
  await expect(status(app)).toContainText('Yinelenecek bir şey yok');
});

test('duplicate and delete act on the selected object', async ({ app }) => {
  await app.keyboard.press('Shift+Digit3');
  await app.keyboard.press('Control+d');
  expect(await names(app)).toEqual(['shape.cube 1', 'shape.cylinder 1', 'shape.cylinder 2']);
  const [, original, copy] = await getObjects(app);
  expect([original?.selected, copy?.selected]).toEqual([false, true]);
  expect(copy?.transform.position).not.toEqual(original?.transform.position);
  expect(copy?.meshId).not.toBe(original?.meshId);

  await app.keyboard.press('Delete');
  expect(await names(app)).toEqual(['shape.cube 1', 'shape.cylinder 1']);
  await byId(app, 'edit.undo').click();
  await byId(app, 'tool.duplicate').click();
  await byId(app, 'tool.delete').click();
  expect(await names(app)).toHaveLength(3);
});

test('a tool without a selection says what to do', async ({ app }) => {
  for (const tool of ['tool.delete', 'tool.duplicate']) {
    await byId(app, tool).click();
    await expect(status(app)).toContainText('Önce bir nesne seç');
    await byId(app, 'tool.addCube').click();
    await expect(status(app)).toBeEmpty();
    await byId(app, 'edit.undo').click();
  }
  expect(await names(app)).toEqual(['shape.cube 1']);
});

test('the hint shows the shortcut and what will be undone', async ({ app }) => {
  await byId(app, 'tool.addTorus').hover();
  await expect(app.getByRole('tooltip')).toContainText('Shift + 6');
  await byId(app, 'tool.addTorus').click();
  await byId(app, 'edit.undo').hover();
  await expect(app.getByRole('tooltip')).toContainText('Ctrl + Z');
  await expect(app.getByRole('tooltip')).toContainText('Şekil ekleme');
});

test.describe('in advanced mode', () => {
  test.use({ settings: { level: 'advanced', language: 'en' } });

  test('there is a triangle sphere as well', async ({ app }) => {
    await byId(app, 'tool.moreShapes').click();
    await byId(app, 'menuItem.addIcosphere').click();
    await settle(app);
    expect(await names(app)).toEqual(['shape.cube 1', 'shape.icosphere 1']);
    await expect(byId(app, 'panel.scene')).toContainText('Triangle Sphere');
  });
});
