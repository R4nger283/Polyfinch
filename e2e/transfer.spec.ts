import { readFile } from 'node:fs/promises';
import { inflateRawSync } from 'node:zlib';
import type { Download, Page } from '@playwright/test';
import { byId, execute, getObjects, undo, type AppWindow } from './app';
import { pictureFile } from './looks';
import { expect, test } from './test';

const choose = async (app: Page, entry: string) => {
  await byId(app, 'menu.file').click();
  await byId(app, `menuItem.${entry}`).click();
};

async function exportAs(app: Page, kind: `${string}.${string}`): Promise<Buffer> {
  await choose(app, 'exportFile');
  const [target, format] = kind.split('.');
  await byId(app, `export.target.${target ?? ''}`).check({ force: true });
  await byId(app, `export.format.${format ?? ''}`).check({ force: true });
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

/** One text of a ZIP archive, as the core writes them: with all sizes in front of the parts. */
function textIn(archive: Buffer, name: string): string {
  let at = 0;
  while (archive.readUInt32LE(at) === 0x04034b50) {
    const begin = at + 30 + archive.readUInt16LE(at + 26);
    const start = begin + archive.readUInt16LE(at + 28);
    const end = start + archive.readUInt32LE(at + 18);
    if (archive.toString('utf8', at + 30, begin) === name) {
      return inflateRawSync(archive.subarray(start, end)).toString('utf8');
    }
    at = end;
  }
  throw new Error(`${name} is not there`);
}

const sizes = async (app: Page) =>
  (await getObjects(app)).map(({ size }) => size.map((side) => Number(side.toFixed(4))));

test('says the real size before it writes a file for a printer', async ({ app }) => {
  await choose(app, 'exportFile');
  await expect(byId(app, 'export.size')).toHaveText(
    'Modelin 1 m genişliğinde, 1 m derinliğinde ve 1 m yüksekliğinde.',
  );
  await expect(byId(app, 'export.tooLarge')).toContainText('(22 × 22 × 25 cm) sığmaz');
  // No beginner has to think about that.
  await expect(byId(app, 'export.unit.millimetre')).toHaveCount(0);
  await app.keyboard.press('Escape');

  const file = await exportAs(app, 'print.stl');
  expect(file.length).toBe(84 + 12 * 50);
  await expect(byId(app, 'project.name')).toHaveText('Adsız');
});

test('asks what the file is for and knows the kind of file that suits it', async ({ app }) => {
  await choose(app, 'exportFile');
  const dialog = byId(app, 'dialog.export');
  await expect(byId(app, 'export.target.print')).toBeChecked();
  await expect(byId(app, 'export.format.3mf')).toBeChecked();
  const before = await byId(app, 'export.target.game').locator('..').boundingBox();
  await byId(app, 'export.target.game').check({ force: true });
  await expect(byId(app, 'export.format.gltf')).toBeChecked();
  await expect(dialog).toContainText('Godot');
  await expect(byId(app, 'export.tooLarge')).toHaveCount(0);
  await expect(byId(app, 'export.checkPrint')).toHaveCount(0);
  // It became lower, but what was clicked is still under the pointer.
  expect(await byId(app, 'export.target.game').locator('..').boundingBox()).toEqual(before);

  await byId(app, 'export.format.obj').check({ force: true });
  await expect(dialog).toContainText('Unity ek paket istemeden açar.');
  const download = app.waitForEvent('download');
  await byId(app, 'export.write').click();
  expect((await download).suggestedFilename()).toBe('Adsız.obj');

  // The next time it is for the same thing.
  await expect(app.getByRole('status')).toHaveText('Dışa aktarıldı: Adsız.obj');
  await choose(app, 'exportFile');
  await expect(byId(app, 'export.target.game')).toBeChecked();
  await expect(byId(app, 'export.format.obj')).toBeChecked();
  await expect(byId(app, 'export.format.ply')).toHaveCount(0);
  await byId(app, 'export.target.program').check({ force: true });
  await expect(byId(app, 'export.format.ply')).toHaveCount(0);
});

test('a file for a printer stands on the plate, in one body or in parts', async ({ app }) => {
  const [cube] = await getObjects(app);
  const object = cube?.id ?? 0;
  await execute(app, { name: 'object.setSize', params: { object, size: [0.04, 0.04, 0.04] } });
  await choose(app, 'exportFile');
  await expect(byId(app, 'export.tooLarge')).toHaveCount(0);
  // One object has no parts.
  await expect(byId(app, 'export.parts.separate')).toHaveCount(0);
  await app.keyboard.press('Escape');

  const model = (file: Buffer) => {
    const text = textIn(file, '3D/3dmodel.model');
    const count = (tag: string) => text.split(`<${tag} `).length - 1;
    return { text, objects: count('object'), parts: count('component'), items: count('item') };
  };
  const single = model(await exportAs(app, 'print.3mf'));
  expect(single).toMatchObject({ objects: 1, parts: 0, items: 1 });
  expect(single.text).toContain('unit="millimeter"');
  // In the middle of 22 × 22 cm.
  expect(single.text).toContain('<vertex x="90" y="90" z="0"/>');
  expect(single.text).toContain('<vertex x="130" y="130" z="40"/>');

  await byId(app, 'tool.addSphere').click();
  expect(model(await exportAs(app, 'print.3mf'))).toMatchObject({ objects: 1, parts: 0 });
  await choose(app, 'exportFile');
  await byId(app, 'export.parts.separate').check({ force: true });
  await expect(byId(app, 'dialog.export')).toContainText('Renk renk basmak için.');
  const download = app.waitForEvent('download');
  await byId(app, 'export.write').click();
  const parts = model(await readFile(await (await download).path()));
  expect(parts).toMatchObject({ objects: 3, parts: 2, items: 1 });
  expect(parts.text).toContain('name="Küre"');
});

test.describe('in advanced mode', () => {
  test.use({ settings: { level: 'advanced' } });

  test('there are more kinds of file, and the unit can be chosen', async ({ app }) => {
    await choose(app, 'exportFile');
    await byId(app, 'export.target.program').check({ force: true });
    await byId(app, 'export.format.ply').check({ force: true });
    await byId(app, 'export.unit.centimetre').check({ force: true });
    await byId(app, 'export.up.y').check({ force: true });
    const download = app.waitForEvent('download');
    await byId(app, 'export.write').click();
    const file = await readFile(await (await download).path());
    expect(file.subarray(0, 4).toString()).toBe('ply\n');

    await importFile(app, 'kutu.ply', file);
    await expect(byId(app, 'import.size')).toContainText('100 m genişliğinde');
    await byId(app, 'import.unit.centimetre').check({ force: true });
    await byId(app, 'import.up.y').check({ force: true });
    await expect(byId(app, 'import.size')).toContainText('1 m genişliğinde');
    await byId(app, 'import.keep').click();
    expect(await sizes(app)).toEqual([
      [1, 1, 1],
      [1, 1, 1],
    ]);
  });
});

test('brings a model back, and the unit can be corrected afterwards', async ({ app }) => {
  const file = await exportAs(app, 'print.stl');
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
  await importFile(app, 'kutu.stl', await exportAs(app, 'print.stl'));
  await byId(app, 'import.undo').click();
  await expect(byId(app, 'dialog.import')).toHaveCount(0);
  expect(await getObjects(app)).toHaveLength(1);
});

test('another project is added to this one as one step', async ({ app }) => {
  // A lamp of four parts.
  const lamp = await readFile('lessons/07-lamba/start.polyfinch');
  await importFile(app, 'lamba.polyfinch', lamp);
  await expect(app.getByRole('status')).toHaveText('Eklendi: lamba');
  const objects = await getObjects(app);
  expect(objects.map(({ selected }) => selected)).toEqual([false, true, true, true, true]);
  const lowest = objects.slice(1).map(({ boundsMin }) => boundsMin[2]);
  expect(Math.min(...lowest)).toBeCloseTo(0);
  await undo(app);
  expect(await getObjects(app)).toHaveLength(1);

  await importFile(app, 'yarim.polyfinch', lamp.subarray(0, 2000));
  await expect(app.getByRole('status')).toContainText('bozuk');
  expect(await getObjects(app)).toHaveLength(1);
});

test('files are dropped anywhere on the window', async ({ app }) => {
  const file = await exportAs(app, 'program.gltf');
  await drop(app, 'kutu.glb', file);
  // Nothing was left out and nothing is to be chosen: no window opens.
  await expect(app.getByRole('status')).toHaveText('Eklendi: kutu');
  expect(await getObjects(app)).toHaveLength(2);

  await drop(app, 'notlar.txt', Buffer.from('merhaba'));
  await expect(app.getByRole('status')).toContainText(
    'glTF, OBJ, STL ya da PLY, çizim için SVG, resim için PNG ya da JPEG',
  );
  await drop(app, 'bozuk.glb', file.subarray(0, 100));
  await expect(app.getByRole('status')).toContainText('Dosya');
  expect(await getObjects(app)).toHaveLength(2);
});

/** A dark plate with two golden shapes and a word on it. */
const badge = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50">
  <rect width="100" height="50" rx="8" fill="#123"/>
  <circle cx="25" cy="25" r="15" fill="gold"/><path d="M60 35L75 10L90 35Z" fill="gold"/>
  <text x="50" y="45">Merhaba</text></svg>`;

test('a drawing becomes one thick part for each colour', async ({ app }) => {
  await importFile(app, 'rozet.svg', Buffer.from(badge));
  await expect(byId(app, 'dialog.import')).toContainText('"rozet" eklendi');
  await expect(byId(app, 'import.size')).toHaveText(
    'Modelin 1 m genişliğinde, 50 cm derinliğinde ve 12,5 cm yüksekliğinde.',
  );
  await expect(byId(app, 'import.warnings').getByRole('listitem')).toHaveText([
    /yazılar alınmadı: 1/,
  ]);
  await byId(app, 'import.keep').click();

  const [, plate, golden] = await getObjects(app);
  // What lies on the plate is cut out of it and stands higher.
  expect(await sizes(app)).toEqual([
    [1, 1, 1],
    [1, 0.5, 0.1],
    [0.8, 0.3, 0.125],
  ]);
  const materials = await app.evaluate(() => window.__polyfinch!.session.materials());
  const colors = [plate, golden].map((part) => {
    const own = materials.filter(({ id }) => part?.materials.includes(id));
    return own.map(({ look }) => look.color);
  });
  expect(colors).toEqual([['#112233'], ['#ffd700']]);
  // They belong together: one click takes both.
  expect(plate?.group).not.toBeNull();
  expect(golden?.group).toBe(plate?.group);
  await undo(app);
  expect(await getObjects(app)).toHaveLength(1);
});

test('a drawing of one colour comes without questions', async ({ app }) => {
  const size = 'width="24" height="24"';
  const star = `<svg xmlns="http://www.w3.org/2000/svg" ${size}><path d="M0 24L12 0L24 24Z"/></svg>`;
  await drop(app, 'üçgen.svg', Buffer.from(star));
  await expect(app.getByRole('status')).toHaveText('Eklendi: üçgen');
  // An icon says nothing about its real size or its place: it becomes as large as a ready-made
  // shape and stands beside the cube, not in it.
  expect((await sizes(app))[1]).toEqual([1, 1, 0.1]);
  expect((await getObjects(app))[1]?.transform.position).toEqual([1.5, 0, 0]);

  const words = `<svg xmlns="http://www.w3.org/2000/svg" ${size}><text y="9">Ali</text></svg>`;
  await drop(app, 'ad.svg', Buffer.from(words));
  await expect(app.getByRole('status')).toContainText('yola (path) çevirip');
  expect(await getObjects(app)).toHaveLength(2);
});

test('an OBJ keeps its colours in a second file, and finds them there again', async ({ app }) => {
  const objects = (await getObjects(app)).map(({ id }) => id);
  const paint = { change: { color: '#d0342c' } };
  await execute(app, { name: 'object.setMaterial', params: { objects, paint } });
  const files: Download[] = [];
  app.on('download', (file) => files.push(file));
  await choose(app, 'exportFile');
  await byId(app, 'export.target.program').check({ force: true });
  await byId(app, 'export.format.obj').check({ force: true });
  await byId(app, 'export.write').click();
  await expect(app.getByRole('status')).toHaveText(
    'Dışa aktarıldı: Adsız.obj. Renkleri Adsız.mtl dosyasında; ikisi aynı klasörde kalsın.',
  );
  await expect.poll(() => files.map((file) => file.suggestedFilename())).toHaveLength(2);
  const texts = await Promise.all(files.map(async (file) => readFile(await file.path(), 'utf8')));
  const [materials = '', model = ''] = texts;
  expect(materials).toContain('newmtl');
  expect(model).toContain('mtllib Adsız.mtl');

  // Under a name for which there are no materials it comes without its colour, and says so.
  await drop(app, 'renksiz.obj', Buffer.from(model.replace('Adsız.mtl', 'yok.mtl')));
  await expect(byId(app, 'import.warnings')).toContainText('malzemeler alınmadı');
  await byId(app, 'import.undo').click();
  await drop(app, 'renkli.obj', Buffer.from(model));
  await expect(byId(app, 'dialog.import')).toBeVisible();
  await expect(byId(app, 'import.warnings')).toHaveCount(0);
});

test('says which kinds of file leave the pictures on a model out', async ({ app }) => {
  const objects = (await getObjects(app)).map(({ id }) => id);
  await byId(app, 'tool.addSphere').click();
  const note = byId(app, 'export.withoutTextures');
  await choose(app, 'exportFile');
  await byId(app, 'export.target.program').check({ force: true });
  await byId(app, 'export.format.obj').check({ force: true });
  await expect(note).toHaveCount(0);
  await app.keyboard.press('Escape');

  const picture = await pictureFile(app);
  await app.evaluate(
    ({ picture, objects }) => {
      const { session } = (window as AppWindow).__polyfinch;
      session.setTexture(Uint8Array.from(picture), { objects });
    },
    { picture, objects },
  );
  await choose(app, 'exportFile');
  await byId(app, 'export.target.program').check({ force: true });
  await byId(app, 'export.format.obj').check({ force: true });
  await expect(note).toContainText('glTF seç');
  await byId(app, 'export.format.gltf').check({ force: true });
  await expect(note).toHaveCount(0);
  // The sphere has no picture.
  await byId(app, 'export.format.obj').check({ force: true });
  await byId(app, 'export.scope.selected').check({ force: true });
  await expect(note).toHaveCount(0);
  // On a printer nobody expects them.
  await byId(app, 'export.scope.all').check({ force: true });
  await byId(app, 'export.target.print').check({ force: true });
  await expect(note).toHaveCount(0);
});

test('only the selected objects are written when the user wants that', async ({ app }) => {
  await byId(app, 'tool.addSphere').click();
  await choose(app, 'exportFile');
  await byId(app, 'export.target.program').check({ force: true });
  await byId(app, 'export.scope.selected').check({ force: true });
  await byId(app, 'export.format.obj').check({ force: true });
  const download = app.waitForEvent('download');
  await byId(app, 'export.write').click();
  const text = await readFile(await (await download).path(), 'utf8');
  expect(text.match(/^o .*$/gm)).toEqual(['o Küre']);
});
