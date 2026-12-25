import { readFile } from 'node:fs/promises';
import type { Page } from '@playwright/test';
import { byId, getObjects, undo } from './app';
import { expect, test } from './test';

const choose = async (app: Page, entry: string) => {
  await byId(app, 'menu.file').click();
  await byId(app, `menuItem.${entry}`).click();
};

async function exportAs(app: Page, format: string): Promise<Buffer> {
  await choose(app, 'exportFile');
  await byId(app, `export.format.${format}`).check({ force: true });
  const download = app.waitForEvent('download');
  await byId(app, 'export.write').click();
  const file = await download;
  await expect(app.getByRole('status')).toHaveText(`Dışa aktarıldı: ${file.suggestedFilename()}`);
  return readFile(await file.path());
}

async function importFile(app: Page, name: string, buffer: Buffer): Promise<void> {
  const chooser = app.waitForEvent('filechooser');
  await choose(app, 'importFile');
  await (await chooser).setFiles({ name, mimeType: '', buffer });
}

/** Holds a file over the window and lets it go. */
async function drop(app: Page, name: string, content: Buffer): Promise<void> {
  const file = await app.evaluateHandle(
    ({ name, bytes }) => {
      const dataTransfer = new DataTransfer();
      dataTransfer.items.add(new File([Uint8Array.from(bytes)], name));
      return dataTransfer;
    },
    { name, bytes: [...content] },
  );
  await app.dispatchEvent('body', 'dragenter', { dataTransfer: file });
  await expect(byId(app, 'dropZone')).toBeVisible();
  await app.dispatchEvent('body', 'dragover', { dataTransfer: file });
  await app.dispatchEvent('body', 'drop', { dataTransfer: file });
  await expect(byId(app, 'dropZone')).toHaveCount(0);
}

const sizes = async (app: Page) =>
  (await getObjects(app)).map(({ size }) => size.map((side) => Number(side.toFixed(4))));

test('says the real size before it writes a file for a printer', async ({ app }) => {
  await choose(app, 'exportFile');
  await expect(byId(app, 'export.size')).toHaveText(
    'Modelin 1 m genişliğinde, 1 m derinliğinde ve 1 m yüksekliğinde.',
  );
  // glTF is always in metres, so there is nothing to choose.
  await expect(byId(app, 'export.unit.millimetre')).toHaveCount(0);
  await app.keyboard.press('Escape');

  const file = await exportAs(app, 'stl');
  expect(file.length).toBe(84 + 12 * 50);
  await expect(byId(app, 'project.name')).toHaveText('Adsız');
});

test('brings a model back, and the unit can be corrected afterwards', async ({ app }) => {
  const file = await exportAs(app, 'stl');
  await importFile(app, 'kutu.stl', file);
  await expect(byId(app, 'dialog.import')).toContainText('"kutu" eklendi');
  await expect(byId(app, 'import.size')).toContainText('1 m genişliğinde');

  await byId(app, 'import.unit.centimetre').check({ force: true });
  await expect(byId(app, 'import.size')).toContainText('10 m genişliğinde');
  await byId(app, 'import.up.y').check({ force: true });
  await byId(app, 'import.keep').click();
  const objects = await getObjects(app);
  expect(objects.map(({ name }) => name.custom)).toEqual([null, 'kutu']);
  expect((await sizes(app))[1]).toEqual([10, 10, 10]);

  // Trying several units was still one step.
  await undo(app);
  expect(await sizes(app)).toEqual([[1, 1, 1]]);
});

test('an import can be taken back at once', async ({ app }) => {
  await importFile(app, 'kutu.stl', await exportAs(app, 'stl'));
  await byId(app, 'import.undo').click();
  await expect(byId(app, 'dialog.import')).toHaveCount(0);
  expect(await getObjects(app)).toHaveLength(1);
});

test('files are dropped anywhere on the window', async ({ app }) => {
  const file = await exportAs(app, 'gltf');
  await drop(app, 'kutu.glb', file);
  // Nothing was left out and nothing is to be chosen: no window opens.
  await expect(app.getByRole('status')).toHaveText('Eklendi: kutu');
  expect(await getObjects(app)).toHaveLength(2);

  await drop(app, 'notlar.txt', Buffer.from('merhaba'));
  await expect(app.getByRole('status')).toContainText(
    'glTF, OBJ ya da STL, resim için PNG ya da JPEG',
  );
  await drop(app, 'bozuk.glb', file.subarray(0, 100));
  await expect(app.getByRole('status')).toContainText('Dosya');
  expect(await getObjects(app)).toHaveLength(2);
});

test('only the selected objects are written when the user wants that', async ({ app }) => {
  await byId(app, 'tool.addSphere').click();
  await choose(app, 'exportFile');
  await byId(app, 'export.scope.selected').check({ force: true });
  await byId(app, 'export.format.obj').check({ force: true });
  const download = app.waitForEvent('download');
  await byId(app, 'export.write').click();
  const text = await readFile(await (await download).path(), 'utf8');
  expect(text.match(/^o .*$/gm)).toEqual(['o Küre']);
});
