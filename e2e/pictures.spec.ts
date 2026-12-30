import { readFile } from 'node:fs/promises';
import { crc32 } from 'node:zlib';
import type { Page } from '@playwright/test';
import type { ImageLook, NewImage } from '../src/session';
import {
  type AppWindow,
  byId,
  type Color,
  colorDistance,
  execute,
  getCamera,
  getObjects,
  pagePoint,
  settle,
  undo,
  viewColors,
  viewFrom,
  waitForApp,
} from './app';
import { pictureFile, shows } from './looks';
import { expect, test } from './test';

/** What is on the test picture: four quarters, so that turning and mirroring can be told apart. */
const RED: Color = [220, 40, 40];
const GREEN: Color = [40, 180, 60];
const BLUE: Color = [40, 70, 220];
const YELLOW: Color = [240, 210, 40];

/** The note of a camera that was held on its side: turn the picture a quarter clockwise. */
const TURNED = [
  ...[0x49, 0x49, 0x2a, 0, 8, 0, 0, 0],
  ...[1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0],
];
function turnedJpeg(file: number[]): number[] {
  const exif = [...Buffer.from('Exif'), 0, 0, ...TURNED];
  return [...file.slice(0, 2), 0xff, 0xe1, 0, exif.length + 2, ...exif, ...file.slice(2)];
}
function turnedPng(file: number[]): number[] {
  const chunk = Buffer.from([...Buffer.from('eXIf'), ...TURNED]);
  const [length, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
  length.writeUInt32BE(TURNED.length);
  sum.writeUInt32BE(crc32(chunk));
  // Behind the signature and the header.
  return [...file.slice(0, 33), ...length, ...chunk, ...sum, ...file.slice(33)];
}

/** Puts a card two metres wide in front of the cube, without any window. */
async function addCard(app: Page, bytes: number[], change: Partial<NewImage> = {}) {
  const image: NewImage = { text: 'Plan', position: [0, -1, 1], width: 2, ...change };
  await app.evaluate(
    ([file, image]) => {
      const { session } = (window as unknown as AppWindow).__polyfinch;
      session.addImage(Uint8Array.from(file), image);
      session.execute({ name: 'selection.set', params: { objects: [] } });
    },
    [bytes, image] as const,
  );
  await settle(app);
}

/** Two steps: the empty selection and the picture. */
async function takeBack(app: Page) {
  await undo(app);
  await undo(app);
  expect(await getObjects(app)).toHaveLength(1);
}

async function card(app: Page) {
  const found = (await getObjects(app)).findLast(({ image }) => image);
  if (!found?.image) throw new Error('no picture in the scene');
  return { ...found, look: found.image.look };
}
async function setLook(app: Page, look: Partial<ImageLook>) {
  const objects = [(await card(app)).id];
  await execute(app, { name: 'image.setLook', params: { objects, ...look } });
}

/** The colour of the 3D view at a place of the model. */
async function colorAt(app: Page, place: readonly number[]): Promise<Color> {
  const box = await byId(app, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('no 3D view');
  const { x, y } = await pagePoint(app, place);
  const [color] = await viewColors(app, [
    { x: (x - box.x) / box.width, y: (y - box.y) / box.height },
  ]);
  if (!color) throw new Error('no colour');
  return color;
}

/** Looks at the middles of the four quarters of the last card, as seen from the front. */
async function expectQuarters(app: Page, wanted: readonly Color[], tolerance = 6) {
  const { boundsMin, boundsMax } = await card(app);
  const part = (axis: 0 | 2, share: number) =>
    boundsMin[axis] + (boundsMax[axis] - boundsMin[axis]) * share;
  for (const [index, color] of wanted.entries()) {
    const [column, row] = [index % 2, Math.floor(index / 2)];
    const place = [part(0, 0.25 + column / 2), boundsMin[1], part(2, 0.75 - row / 2)];
    const seen = await colorAt(app, place);
    const text = `quarter ${String(index)} is ${seen.map(Math.round).join()}`;
    expect(colorDistance(seen, color), text).toBeLessThan(tolerance);
  }
}
const QUARTERS = [RED, GREEN, BLUE, YELLOW];

async function choosePicture(app: Page, name: string, bytes: ArrayLike<number>) {
  const chooser = app.waitForEvent('filechooser');
  await byId(app, 'menu.file').click();
  await byId(app, 'menuItem.addPicture').click();
  await (await chooser).setFiles({ name, mimeType: '', buffer: Buffer.from(bytes) });
}

test('a picture from a file stands in front of the user, behind the model', async ({ app }) => {
  await viewFrom(app, 'front');
  await choosePicture(app, 'ev plani.png', await pictureFile(app));
  await expect(app.getByRole('status')).toContainText('Resim eklendi: ev plani');
  const added = await card(app);
  expect(added).toMatchObject({ selected: true, name: { custom: 'ev plani' } });
  expect(added.boundsMin[1], 'behind the cube').toBeGreaterThan(0.5);
  expect(added.boundsMin[2], 'on the ground').toBeGreaterThanOrEqual(0);

  // The real width is typed, and the height follows.
  await byId(app, 'object.size.x').fill('6 m');
  await app.keyboard.press('Enter');
  await expect.poll(async () => (await card(app)).size).toEqual([6, 0, 4]);

  await undo(app);
  await undo(app);
  expect(await getObjects(app)).toHaveLength(1);
});

test('the shortcut opens the file dialog, and other files are refused', async ({ app }) => {
  const chooser = app.waitForEvent('filechooser');
  await app.keyboard.press('Control+Shift+y');
  await (
    await chooser
  ).setFiles({ name: 'resim.png', mimeType: '', buffer: Buffer.from('merhaba') });
  await expect(app.getByRole('status')).toContainText('PNG ya da JPEG');
  expect(await getObjects(app)).toHaveLength(1);
});

/** Drops a file, or so many empty bytes, on the window. */
async function drop(app: Page, name: string, content: number[] | number) {
  const file = await transferOf(app, name, content);
  for (const event of ['dragenter', 'dragover', 'drop']) {
    await app.dispatchEvent('body', event, { dataTransfer: file });
  }
}

const transferOf = (app: Page, name: string, content: number[] | number) =>
  app.evaluateHandle(
    ([name, content]) => {
      const dataTransfer = new DataTransfer();
      dataTransfer.items.add(new File([new Uint8Array(content as number[])], name));
      return dataTransfer;
    },
    [name, content] as const,
  );

/** Like Ctrl+V after a file was copied in the Explorer. */
async function paste(app: Page, name: string, content: number[] | number) {
  const clipboard = await transferOf(app, name, content);
  await app.evaluate((clipboardData) => {
    const event = { clipboardData, bubbles: true, cancelable: true };
    document.body.dispatchEvent(new ClipboardEvent('paste', event));
  }, clipboard);
}

test('a huge file never gets into the memory of the core', async ({ app }) => {
  // The memory of a WebAssembly module grows, but never becomes smaller again.
  await app.addInitScript(() => {
    const load = WebAssembly.instantiateStreaming;
    WebAssembly.instantiateStreaming = async (source, imports) => {
      const result = await load(source, imports);
      Object.assign(window, { coreMemory: result.instance.exports.memory });
      return result;
    };
  });
  await app.reload();
  await waitForApp(app);
  const megabytes = () =>
    app.evaluate(() => {
      const { coreMemory } = window as unknown as { coreMemory: WebAssembly.Memory };
      return coreMemory.buffer.byteLength / 1024 / 1024;
    });
  const refused = async () => {
    await expect(app.getByRole('status')).toContainText('Bu resim çok büyük. En çok 20 MB');
    // The next thing that is done takes the notice away.
    await app.keyboard.press('Control+a');
    await expect(app.getByRole('status')).not.toContainText('Bu resim');
  };
  const before = await megabytes();
  const huge = 30 * 1024 * 1024;

  await drop(app, 'film.png', huge);
  await refused();
  await paste(app, 'film.jpg', huge);
  await refused();
  await choosePicture(app, 'film.png', new Uint8Array(huge));
  await refused();
  expect(await getObjects(app)).toHaveLength(1);
  expect((await megabytes()) - before).toBeLessThan(5);
});

test('while an object is edited, a pasted picture only gets a word', async ({ app }) => {
  const file = await pictureFile(app);
  await byId(app, 'mode.edit').click();
  await expect(byId(app, 'mode.edit')).toHaveAttribute('aria-pressed', 'true');
  await paste(app, 'plan.png', file);
  await expect(app.getByRole('status')).toContainText('Yapıştır, bütün nesneler için.');
  await expect(byId(app, 'mode.edit')).toHaveAttribute('aria-pressed', 'true');
  expect(await getObjects(app)).toHaveLength(1);
});

test('keeps its proportions when it is resized', async ({ app }) => {
  await addCard(app, await pictureFile(app), { width: 3 });
  await byId(app, `scene.object.${String((await card(app)).id)}`).click();
  const resize = async (factor: [number, number, number]) => {
    const objects = [(await card(app)).id];
    await execute(app, { name: 'object.resize', params: { objects, factor, pivot: [0, 0, 0] } });
  };
  const size = async () => (await card(app)).size.map((side) => Math.round(side * 1e3) / 1e3);
  expect(await size()).toEqual([3, 0, 2]);
  await resize([3, 1, 1]);
  expect(await size()).toEqual([9, 0, 6]);
  await undo(app);

  // One number for all directions, also in the corner that repeats the last operation.
  await resize([2, 2, 2]);
  await byId(app, 'lastOperation.factor').fill('3');
  await app.keyboard.press('Enter');
  await expect.poll(size).toEqual([9, 0, 6]);
  await expect(byId(app, 'lastOperation.x')).toHaveCount(0);
});

test('the export says that pictures are left out', async ({ app }) => {
  await addCard(app, await pictureFile(app));
  await app.keyboard.press('Control+e');
  await expect(byId(app, 'export.withoutPictures')).toBeVisible();
  await expect(byId(app, 'export.write')).toBeEnabled();
  await app.keyboard.press('Escape');

  await byId(app, `scene.object.${String((await card(app)).id)}`).click();
  await app.keyboard.press('Control+e');
  await byId(app, 'export.scope.selected').check({ force: true });
  await expect(byId(app, 'export.size')).toContainText('yalnızca referans resim var');
  await expect(byId(app, 'export.write')).toBeDisabled();
});

test('pictures are dropped anywhere on the window', async ({ app }) => {
  await drop(app, 'plan.JPG', await pictureFile(app, { type: 'image/jpeg' }));
  await expect(app.getByRole('status')).toContainText('Resim eklendi: plan');
  expect((await card(app)).name.custom).toBe('plan');
  await drop(app, 'film.webp', [...Buffer.from('RIFF0000WEBP')]);
  await expect(app.getByRole('status')).toContainText('PNG ya da JPEG');
  expect(await getObjects(app)).toHaveLength(2);
});

test('a huge picture becomes smaller, and half a file is refused', async ({ app }) => {
  const wide = await pictureFile(app, { width: 6000, height: 600, type: 'image/jpeg' });
  await drop(app, 'pano.jpg', wide);
  await expect(app.getByRole('status')).toContainText('Resim eklendi: pano');
  const images = () =>
    app.evaluate(() =>
      (window as AppWindow).__polyfinch.session.images().map(({ pixels }) => [...pixels]),
    );
  expect(await images()).toEqual([[4096, 410]]);
  await drop(app, 'yarim.jpg', wide.slice(0, wide.length / 2));
  await expect(app.getByRole('status')).toContainText('bir kısmı eksik ya da bozuk');
  expect(await images()).toHaveLength(1);
});

test('a copied picture is pasted, unless objects were copied since', async ({
  app,
  context,
  browserName,
}) => {
  test.skip(browserName !== 'chromium', 'only Chromium lets a test read the clipboard');
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  const file = await pictureFile(app);
  const copyElsewhere = () =>
    app.evaluate(async (bytes) => {
      const type = 'image/png';
      const blob = new Blob([Uint8Array.from(bytes)], { type });
      await navigator.clipboard.write([new ClipboardItem({ [type]: blob })]);
    }, file);
  const kinds = async () =>
    (await getObjects(app)).map(({ image }) => (image ? 'picture' : 'cube'));

  await copyElsewhere();
  await app.keyboard.press('Control+v');
  await expect(app.getByRole('status')).toContainText('Resim eklendi: Resim.');
  expect(await kinds()).toEqual(['cube', 'picture']);

  await app.evaluate(() => {
    const { session } = (window as unknown as AppWindow).__polyfinch;
    const cube = session.objects().find(({ image }) => !image);
    if (cube) session.execute({ name: 'selection.set', params: { objects: [cube.id] } });
  });
  await app.keyboard.press('Control+c');
  await expect(app.getByRole('status')).toContainText('1 nesne kopyalandı');
  await expect.poll(() => app.evaluate(() => navigator.clipboard.readText())).toBe('Küp');
  await app.keyboard.press('Control+v');
  await expect.poll(kinds).toEqual(['cube', 'picture', 'cube']);
  // A keyboard with another letter on this key: no `paste` comes, and the objects still do.
  await app.evaluate(() => {
    const press = { code: 'KeyV', key: 'c', ctrlKey: true, bubbles: true };
    document.body.dispatchEvent(new KeyboardEvent('keydown', press));
  });
  await expect.poll(kinds).toEqual(['cube', 'picture', 'cube', 'cube']);

  await copyElsewhere();
  await app.keyboard.press('Control+v');
  await expect.poll(kinds).toEqual(['cube', 'picture', 'cube', 'cube', 'picture']);
  expect((await card(app)).name).toMatchObject({ custom: null, number: 2 });

  // Text belongs to the field that has the focus.
  await byId(app, 'object.size.x').focus();
  await app.keyboard.press('Control+v');
  expect(await kinds()).toHaveLength(5);
});

test('shows its own colours from both sides, and can be mirrored', async ({ app }) => {
  await addCard(app, await pictureFile(app), { position: [0, -1, 1] });
  await viewFrom(app, 'front');
  await expectQuarters(app, QUARTERS);
  await setLook(app, { mirrored: true });
  await expectQuarters(app, [GREEN, RED, YELLOW, BLUE]);
  await setLook(app, { mirrored: false });

  // From behind, with the card behind the cube: the same places, seen through the paper.
  await execute(app, {
    name: 'object.move',
    params: { objects: [(await card(app)).id], offset: [0, 2, 0] },
  });
  await viewFrom(app, 'back');
  await expectQuarters(app, QUARTERS);
});

test('is faint, behind or in front of the model as the user wants', async ({ app }) => {
  await addCard(app, await pictureFile(app, { quarters: [RED, RED, RED, RED] }), {
    position: [0, 2, 0.5],
  });
  await viewFrom(app, 'front');
  const [middle, beside] = [
    [0, -0.5, 0.25],
    [-0.9, 2, 0.5],
  ];
  const cube = await colorAt(app, middle);
  expect(colorDistance(cube, RED), 'the cube hides the picture').toBeGreaterThan(80);

  await setLook(app, { depth: 'front' });
  expect(colorDistance(await colorAt(app, middle), RED)).toBeLessThan(6);
  await setLook(app, { opacity: 0.5 });
  const mixed = cube.map((part, index) => (part + (RED[index] ?? 0)) / 2) as Color;
  expect(colorDistance(await colorAt(app, middle), mixed)).toBeLessThan(6);

  // Behind everything, even where it stands nearer than the cube.
  await execute(app, {
    name: 'object.move',
    params: { objects: [(await card(app)).id], offset: [0, -4, 0] },
  });
  await setLook(app, { opacity: 1, depth: 'behind' });
  expect(colorDistance(await colorAt(app, middle), cube)).toBeLessThan(6);
  beside[1] = -2;
  expect(colorDistance(await colorAt(app, beside), RED)).toBeLessThan(6);
  await setLook(app, { depth: 'scene' });
  expect(colorDistance(await colorAt(app, middle), RED)).toBeLessThan(6);
});

test('what is clear in the file is clear in the view', async ({ app }) => {
  await viewFrom(app, 'front');
  const place = [-0.5, -1, 1 + 1 / 3];
  const ground = await colorAt(app, place);
  await addCard(app, await pictureFile(app, { quarters: [[0, 0, 0, 0], GREEN, BLUE, YELLOW] }));
  expect(colorDistance(await colorAt(app, place), ground)).toBeLessThan(6);
});

test('undoing brings back the right picture under the same id', async ({ app }) => {
  await viewFrom(app, 'front');
  await addCard(app, await pictureFile(app));
  const first = await card(app);
  await takeBack(app);
  await addCard(app, await pictureFile(app, { quarters: [YELLOW, BLUE, GREEN, RED] }));
  expect((await card(app)).image).toEqual(first.image);
  await expectQuarters(app, [YELLOW, BLUE, GREEN, RED]);
});

test('is in the saved file', async ({ app }) => {
  await addCard(app, await pictureFile(app));
  await setLook(app, { mirrored: true, locked: true });
  const saved = app.waitForEvent('download');
  await app.keyboard.press('Control+s');
  const buffer = await readFile(await (await saved).path());
  await app.keyboard.press('Control+n');
  await expect.poll(async () => (await getObjects(app)).length).toBe(1);

  const chooser = app.waitForEvent('filechooser');
  await app.keyboard.press('Control+o');
  await (await chooser).setFiles({ name: 'ev.polyfinch', mimeType: 'application/zip', buffer });
  await expect.poll(async () => (await getObjects(app)).length).toBe(2);
  await settle(app);
  expect((await card(app)).look).toMatchObject({ mirrored: true, locked: true });
  await viewFrom(app, 'front');
  await expectQuarters(app, [GREEN, RED, YELLOW, BLUE]);
});

test('a photo is upright, however the camera was held', async ({ app }) => {
  await viewFrom(app, 'front');
  const upright = [BLUE, RED, YELLOW, GREEN];
  const jpeg = turnedJpeg(await pictureFile(app, { type: 'image/jpeg' }));
  await addCard(app, jpeg, { width: 1 });
  expect((await card(app)).size[2]).toBeCloseTo(1.5);
  await expectQuarters(app, upright, 14);
  await takeBack(app);

  // Larger than what goes to the graphics card.
  const large = await pictureFile(app, { type: 'image/jpeg', width: 6000, height: 4000 });
  await addCard(app, turnedJpeg(large), { width: 1 });
  await expectQuarters(app, upright, 14);
  await takeBack(app);

  // Programs do not agree about this note in a PNG; the core leaves it out.
  await addCard(app, turnedPng(await pictureFile(app)), { width: 1 });
  expect((await card(app)).size[2]).toBeCloseTo(2 / 3);
  await expectQuarters(app, QUARTERS);
});

test('a damaged picture is crossed out and says so once', async ({ app }) => {
  const file = await pictureFile(app);
  const damaged = file.map((byte, index) => (index > 45 && index < file.length - 20 ? 7 : byte));
  await addCard(app, damaged);
  await expect(app.getByRole('status')).toContainText('Bu resim okunamadı');
  await viewFrom(app, 'front');
  const [middle, plain] = [await colorAt(app, [0, -1, 1]), await colorAt(app, [0.5, -1, 1])];
  expect(colorDistance(middle, plain), 'a cross').toBeGreaterThan(20);
});

test('a locked picture is only selected in the list', async ({ app }) => {
  await addCard(app, await pictureFile(app));
  await viewFrom(app, 'front');
  const { id } = await card(app);
  const place = await pagePoint(app, [-0.5, -1, 1.3]);
  const isSelected = async () => (await card(app)).selected;
  await app.mouse.click(place.x, place.y);
  await expect.poll(isSelected).toBe(true);

  await byId(app, 'picture.locked').check();
  expect((await card(app)).look.locked).toBe(true);
  await app.keyboard.press('Escape');
  await execute(app, { name: 'selection.set', params: { objects: [] } });
  await app.mouse.click(place.x, place.y);
  await app.keyboard.press('Control+a');
  expect(await isSelected()).toBe(false);

  // A click on its group leaves it out as well.
  const cube = (await getObjects(app)).find(({ image }) => !image);
  if (!cube) throw new Error('no cube');
  const objects = [cube.id, id];
  await execute(app, { name: 'group.create', params: { objects, text: '' } });
  await execute(app, { name: 'selection.set', params: { objects: [] } });
  const onCube = await pagePoint(app, [0.4, -0.5, 0.1]);
  await app.mouse.click(onCube.x, onCube.y);
  const selected = async () =>
    (await getObjects(app)).filter(({ selected }) => selected).map(({ id }) => id);
  await expect.poll(selected).toEqual([cube.id]);

  await byId(app, `scene.object.${String(id)}`).click();
  await expect.poll(isSelected).toBe(true);
  await byId(app, 'picture.locked').uncheck();
  expect((await card(app)).look.locked).toBe(false);
});

test('the pencil looks at a picture from its front and draws on it', async ({ app }) => {
  const drawAround = async (...places: (readonly number[])[]) => {
    for (const place of places) {
      const { x, y } = await pagePoint(app, place);
      await app.mouse.move(Math.round(x), Math.round(y));
      await settle(app);
      await app.mouse.click(Math.round(x), Math.round(y));
    }
    await settle(app);
    const drawn = (await getObjects(app)).at(-1);
    expect(drawn?.name.key).toBe('shape.drawn');
    return [...(drawn?.boundsMin ?? []), ...(drawn?.boundsMax ?? [])];
  };
  const near = (found: number[], wanted: number[]) => {
    wanted.forEach((value, index) => {
      expect(Math.abs((found[index] ?? Infinity) - value), String(found)).toBeLessThan(0.02);
    });
  };
  // Beside the cube.
  await addCard(app, await pictureFile(app), { position: [3, -1, 1] });
  const { yaw, pitch } = await getCamera(app);
  await byId(app, 'tool.sketch').click();
  await settle(app);
  expect(await getCamera(app)).toMatchObject({ yaw: 0, pitch: 0 });

  // Also a locked one, which no click finds.
  for (const locked of [false, true]) {
    await setLook(app, { locked });
    if (locked) await byId(app, 'tool.sketch').click();
    await settle(app);
    const quarter = [
      [2, -1, 1],
      [3, -1, 1],
      [3, -1, 1.6],
      [2, -1, 1.6],
      [2, -1, 1],
    ];
    near(await drawAround(...quarter), [2, -1.2, 1, 3, -1, 1.6]);
    // Afterwards the user looks again from where they did before.
    expect(await getCamera(app)).toMatchObject({ yaw, pitch });
    await undo(app);
  }

  // The axis of a vase is in the middle of the picture.
  await byId(app, 'tool.sketch').click();
  await app.getByText('Vazo gibi').click();
  await settle(app);
  const half = [
    [3, -1, 0.5],
    [3.5, -1, 0.5],
    [3.5, -1, 1.5],
    [3, -1, 1.5],
  ];
  near(await drawAround(...half), [2.5, -1.5, 0, 3.5, -0.5, 1]);
});

test('its look is set in the properties, one step each', async ({ app }) => {
  await addCard(app, await pictureFile(app));
  await byId(app, `scene.object.${String((await card(app)).id)}`).click();
  await byId(app, 'picture.opacity').fill('40');
  await app.keyboard.press('Enter');
  await byId(app, 'picture.depth.behind').check({ force: true });
  await byId(app, 'picture.mirrored').check();
  const look = async () => (await card(app)).look;
  expect(await look()).toEqual({ opacity: 0.4, depth: 'behind', mirrored: true, locked: false });
  await undo(app);
  await undo(app);
  expect(await look()).toMatchObject({ opacity: 0.4, depth: 'scene', mirrored: false });
  await undo(app);
  expect(await look()).toMatchObject({ opacity: 1 });

  // A box that was ticked keeps the focus, but takes no keys away from the tools except its own.
  const mirrored = byId(app, 'picture.mirrored');
  await mirrored.check();
  await app.keyboard.press('Control+z');
  await expect(mirrored).not.toBeChecked();
  await app.keyboard.press('Space');
  await expect(mirrored).toBeChecked();
  await app.keyboard.press('Control+z');
  await expect(mirrored).not.toBeChecked();

  // It has no points to be edited, and says so.
  await byId(app, 'mode.edit').click();
  await expect(app.getByRole('status')).toContainText('Referans resmin noktası');
});

test('stays in every shading and after the graphics card was lost', async ({ app }) => {
  await addCard(app, await pictureFile(app));
  await viewFrom(app, 'front');
  for (const tool of ['wireframe', 'xray']) {
    await byId(app, `tool.${tool}`).click();
    await settle(app);
    await expectQuarters(app, QUARTERS);
    await byId(app, `tool.${tool}`).click();
  }
  await byId(app, 'viewport.canvas').evaluate(async (canvas: HTMLCanvasElement) => {
    const lose = canvas.getContext('webgl2')?.getExtension('WEBGL_lose_context');
    if (!lose) throw new Error('WEBGL_lose_context is missing');
    const event = (name: string) =>
      new Promise((resolve) => {
        canvas.addEventListener(name, resolve, { once: true });
      });
    const lost = event('webglcontextlost');
    lose.loseContext();
    await lost;
    const restored = event('webglcontextrestored');
    setTimeout(() => {
      lose.restoreContext();
    });
    await restored;
  });
  await settle(app);
  await expectQuarters(app, QUARTERS);
});

test('a picture becomes a plane that shows the same and can be edited', async ({ app }) => {
  await viewFrom(app, 'front');
  await addCard(app, await pictureFile(app));
  const { id, boundsMin, boundsMax } = await card(app);
  await execute(app, { name: 'selection.set', params: { objects: [id] } });
  await byId(app, 'tool.pictureToPlane').click();

  const plane = (await getObjects(app)).find((object) => object.id === id);
  expect(plane?.image).toBeUndefined();
  expect(plane).toMatchObject({ faceCount: 1, selected: true });
  expect(plane).toMatchObject({ boundsMin, boundsMax });
  // Now it is lit like the model; its colors are still the same ones.
  const part = (axis: 0 | 2, share: number) =>
    boundsMin[axis] + (boundsMax[axis] - boundsMin[axis]) * share;
  for (const [index, color] of QUARTERS.entries()) {
    const [column, row] = [index % 2, Math.floor(index / 2)];
    const place = [part(0, 0.25 + column / 2), boundsMin[1], part(2, 0.75 - row / 2)];
    await expect.poll(() => shows(app, place, color), `quarter ${String(index)}`).toBe(true);
  }
  // It has the properties of a surface instead of those of a picture.
  await expect(byId(app, 'texture.width')).toBeVisible();
  await expect(byId(app, 'picture.opacity')).toBeHidden();
  await undo(app);
  expect((await card(app)).id).toBe(id);
});

test('nothing is drawn while a picture just stands there', async ({ app }) => {
  await addCard(app, await pictureFile(app));
  const frames = await app.evaluate(async () => {
    let count = 0;
    const original = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = (callback) => {
      count += 1;
      return original(callback);
    };
    await new Promise((resolve) => setTimeout(resolve, 500));
    return count;
  });
  expect(frames).toBe(0);
});
