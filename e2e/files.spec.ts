import { readFile } from 'node:fs/promises';
import type { Page } from '@playwright/test';
import { byId, execute, getObjects, waitForApp } from './app';
import { expect, test } from './test';

const move = async (app: Page, x: number) => {
  const objects = (await getObjects(app)).map(({ id }) => id);
  await execute(app, { name: 'object.move', params: { objects, offset: [x, 0, 0] } });
};
const place = async (app: Page) => (await getObjects(app))[0]?.transform.position[0];
const choose = async (app: Page, entry: string) => {
  await byId(app, 'menu.file').click();
  await byId(app, `menuItem.${entry}`).click();
};

/** Ends the page like a crash would: without any question. */
async function crash(app: Page) {
  // The recovery data is written in the background.
  await app.waitForTimeout(300);
  app.once('dialog', (dialog) => void dialog.accept());
  await app.reload();
  await waitForApp(app);
}

test('saves a file, begins a new one and opens the first again', async ({ app }) => {
  await expect(byId(app, 'project.name')).toHaveText('Adsız');
  await move(app, 2);
  await expect(byId(app, 'project.name')).toHaveText('Adsızkaydedilmedi');
  await expect(app).toHaveTitle('*Adsız - Polyfinch');

  const saved = app.waitForEvent('download');
  await app.keyboard.press('Control+s');
  const file = await (await saved).path();
  await expect(app.getByRole('status')).toHaveText('Kaydedildi: Adsız');
  await expect(app).toHaveTitle('Adsız - Polyfinch');

  await choose(app, 'newFile');
  await expect.poll(() => place(app)).toBe(0);

  const chooser = app.waitForEvent('filechooser');
  await choose(app, 'openFile');
  await (
    await chooser
  ).setFiles({
    name: 'masa.polyfinch',
    mimeType: 'application/zip',
    buffer: await readFile(file),
  });
  await expect(byId(app, 'project.name')).toHaveText('masa');
  expect(await place(app)).toBe(2);

  // Both are in the list of recent files now, the newest first.
  await byId(app, 'menu.file').click();
  await byId(app, 'menuItem.recentFiles').click();
  await expect(byId(app, 'recentFile')).toHaveText(['masa', 'Adsız']);
  await byId(app, 'recentFile').last().click();
  await expect(byId(app, 'project.name')).toHaveText('Adsız');
});

test('asks before unsaved work is lost', async ({ app }) => {
  await move(app, 1);
  await choose(app, 'newFile');
  await expect(byId(app, 'dialog.unsaved')).toContainText('"Adsız" kaydedilmedi');
  await app.keyboard.press('Escape');
  await expect(byId(app, 'dialog.unsaved')).toHaveCount(0);
  expect(await place(app)).toBe(1);

  await choose(app, 'newFile');
  const saved = app.waitForEvent('download');
  await byId(app, 'unsaved.save').click();
  await saved;
  await expect.poll(() => place(app)).toBe(0);

  await move(app, 1);
  await choose(app, 'newFile');
  await byId(app, 'unsaved.discard').click();
  await expect.poll(() => place(app)).toBe(0);
});

test('a broken file is refused with advice and changes nothing', async ({ app }) => {
  const chooser = app.waitForEvent('filechooser');
  await choose(app, 'openFile');
  const buffer = Buffer.from('not a model');
  await (await chooser).setFiles({ name: 'x.polyfinch', mimeType: 'text/plain', buffer });
  await expect(app.getByRole('status')).toContainText('Bu bir Polyfinch dosyası değil');
  await expect(byId(app, 'project.name')).toHaveText('Adsız');
});

test('brings unsaved work back after a crash', async ({ app }) => {
  await move(app, 1);
  await move(app, 2);
  await crash(app);
  await expect(byId(app, 'dialog.recovery')).toContainText('Adsız');
  await byId(app, 'recovery.recover').click();
  await expect.poll(() => place(app)).toBe(3);
  await expect(byId(app, 'project.name')).toContainText('kaydedilmedi');
  await app.keyboard.press('Control+z');
  await expect.poll(() => place(app)).toBe(1);

  // Deleting it takes two clicks, and then nobody is asked again.
  await crash(app);
  await byId(app, 'recovery.remove').click();
  await byId(app, 'recovery.remove').click();
  await expect(byId(app, 'dialog.recovery')).toHaveCount(0);
  await app.reload();
  await waitForApp(app);
  await expect(byId(app, 'dialog.recovery')).toHaveCount(0);
});
