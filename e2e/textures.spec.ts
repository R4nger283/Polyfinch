import type { Page } from '@playwright/test';
import type { AppWindow } from './app';
import {
  byId,
  colorDistance,
  execute,
  getEditInfo,
  getObjects,
  pagePoint,
  undo,
  viewFrom,
  type Color,
} from './app';
import { colorsAt, pictureFile, shows } from './looks';
import { expect, test } from './test';

const RED: Color = [220, 40, 40];
const GREEN: Color = [40, 180, 60];
const BLUE: Color = [40, 70, 220];
const YELLOW: Color = [240, 210, 40];
const WHITE: Color = [200, 200, 200];

const select = (app: Page, ...objects: number[]) =>
  execute(app, { name: 'selection.set', params: { objects } });

/** The cube that is there from the beginning, selected. One metre large, on the ground. */
async function takeCube(app: Page): Promise<number> {
  const [cube] = await getObjects(app);
  if (!cube) throw new Error('expected a cube');
  await select(app, cube.id);
  return cube.id;
}

/** By a button in the properties. */
async function choose(app: Page, bytes: number[], button = 'tool.coverWithPicture') {
  const chooser = app.waitForEvent('filechooser');
  await byId(app, button).click();
  const file = { name: 'label.png', mimeType: 'image/png', buffer: Buffer.from(bytes) };
  await (await chooser).setFiles(file);
}

/** On the front of the cube: upper left, upper right, lower left, lower right. */
const front = [
  [-0.25, -0.5, 0.75],
  [0.25, -0.5, 0.75],
  [-0.25, -0.5, 0.25],
  [0.25, -0.5, 0.25],
] as const;

async function expectOnFront(app: Page, colors: readonly Color[]) {
  for (const [index, color] of colors.entries()) {
    await expect.poll(() => shows(app, front[index]!, color)).toBe(true);
  }
}

test('covers each side of an object once, in every view that shows colours', async ({ app }) => {
  await takeCube(app);
  await viewFrom(app, 'front');
  await choose(app, await pictureFile(app, { width: 64, height: 64 }));
  await expect(byId(app, 'texture.width')).toBeVisible();
  await expectOnFront(app, [RED, GREEN, BLUE, YELLOW]);
  await byId(app, 'tool.material').click();
  await expectOnFront(app, [RED, GREEN, BLUE, YELLOW]);
  await byId(app, 'tool.material').click();
  await viewFrom(app, 'top');
  // From above as well: up in the picture is away from the front.
  await expect.poll(() => shows(app, [-0.25, 0.25, 1], RED)).toBe(true);
  await undo(app);
  await expect.poll(() => shows(app, [-0.25, 0.25, 1], WHITE)).toBe(true);
  await expect(byId(app, 'texture.width')).toBeHidden();
});

test('a picture can be smaller, turned and taken off again', async ({ app }) => {
  await takeCube(app);
  await viewFrom(app, 'front');
  await choose(app, await pictureFile(app, { width: 64, height: 64 }));
  await expectOnFront(app, [RED, GREEN, BLUE, YELLOW]);

  // A quarter to the left: what was on the right is above now.
  await byId(app, 'texture.turn').fill('90');
  await byId(app, 'texture.turn').press('Enter');
  await expectOnFront(app, [GREEN, YELLOW, RED, BLUE]);
  await undo(app);
  await expectOnFront(app, [RED, GREEN, BLUE, YELLOW]);

  // Half as large, it is there four times; its middle stays where it is.
  await byId(app, 'texture.width').fill('0,5');
  await byId(app, 'texture.width').press('Enter');
  await expect.poll(() => shows(app, [-0.125, -0.5, 0.625], RED)).toBe(true);
  await expect.poll(() => shows(app, [-0.375, -0.5, 0.625], GREEN)).toBe(true);

  await byId(app, 'texture.remove').click();
  await expect.poll(() => shows(app, front[0], WHITE)).toBe(true);
});

test('one picture for the whole surface is measured in shares of it', async ({ app }) => {
  const cube = await takeCube(app);
  await choose(app, await pictureFile(app, { width: 64, height: 64 }));
  const width = byId(app, 'texture.width');
  await execute(app, { name: 'object.unwrap', params: { objects: [cube], layout: 'square' } });
  const slider = byId(app, 'texture.width.slider');
  await expect(slider).toHaveAttribute('aria-valuetext', '100 %');
  await width.fill('50');
  await width.press('Enter');
  await expect(slider).toHaveAttribute('aria-valuetext', '50 %');
  await execute(app, { name: 'object.unwrap', params: { objects: [cube], layout: 'pieces' } });
  await expect(slider).toHaveAttribute('aria-valuetext', / c?m$/);
});

test.describe('with all tools', () => {
  test.use({ settings: { level: 'advanced' } });

  test('nothing is moved in the square before somebody does it', async ({ app }) => {
    const cube = await takeCube(app);
    const objects = [cube];
    const slider = byId(app, 'texture.shiftX.slider');
    await execute(app, { name: 'object.unwrap', params: { objects, layout: 'square' } });
    for (const paint of [{ pattern: 'brick' as const }, null]) {
      if (paint) await execute(app, { name: 'object.setMaterial', params: { objects, paint } });
      else await choose(app, await pictureFile(app, { width: 64, height: 64 }));
      await expect(slider).toHaveAttribute('aria-valuetext', '0 %');
      await byId(app, 'texture.shiftX').fill('10');
      await byId(app, 'texture.shiftX').press('Enter');
      await expect(slider).toHaveAttribute('aria-valuetext', '10 %');
    }
  });
});

test('puts a label on one side of a box', async ({ app }) => {
  const cube = await takeCube(app);
  await viewFrom(app, 'front');
  await execute(app, { name: 'edit.start', params: { object: cube, kind: 'faces' } });
  const { x, y } = await pagePoint(app, front[0]);
  await app.mouse.click(x, y);
  expect(await getEditInfo(app)).toMatchObject({ selected: 1 });
  await choose(app, await pictureFile(app, { width: 64, height: 64 }));
  await expect(byId(app, 'texture.width')).toBeVisible();
  await execute(app, { name: 'edit.stop', params: {} });
  await select(app);
  await expectOnFront(app, [RED, GREEN, BLUE, YELLOW]);
  await viewFrom(app, 'top');
  await expect.poll(() => shows(app, [-0.25, 0.25, 1], WHITE)).toBe(true);
});

test.describe('pictures for the details', () => {
  test.use({ settings: { level: 'advanced' } });

  /** The four parts of the front, in the material view. */
  const seen = (app: Page) => colorsAt(app, front);
  const lightness = ([red, green, blue]: Color) => (red + green + blue) / 3;
  const same = (one: Color, other: Color) => colorDistance(one, other) < 6;

  async function paint(app: Page, color: string) {
    const cube = await takeCube(app);
    const params = { objects: [cube], paint: { change: { color } } };
    await execute(app, { name: 'object.setMaterial', params });
    await viewFrom(app, 'front');
    await byId(app, 'tool.material').click();
  }

  test('one says where something shines, and is taken off again', async ({ app }) => {
    await paint(app, '#000000');
    // Back to the solid view.
    await byId(app, 'tool.material').click();
    await expect(byId(app, 'tool.material')).toHaveAttribute('aria-pressed', 'false');
    const file = await pictureFile(app, { width: 64, height: 64 });
    await choose(app, file, 'texture.map.glow');
    // The solid view would not show anything of it.
    await expect(byId(app, 'tool.material')).toHaveAttribute('aria-pressed', 'true');
    await expectOnFront(app, [RED, GREEN, BLUE, YELLOW]);
    await byId(app, 'texture.map.glow.remove').click();
    await expect(byId(app, 'texture.map.glow.remove')).toBeHidden();
    await expect.poll(async () => Math.max(...(await seen(app)).map(lightness))).toBeLessThan(60);
  });

  test('one says where there is metal', async ({ app }) => {
    await paint(app, '#c9a24a');
    const [before] = await seen(app);
    const [metal, wood]: Color[] = [
      [255, 255, 255],
      [0, 0, 0],
    ];
    const quarters = [metal!, wood!, metal!, wood!];
    const file = await pictureFile(app, { width: 64, height: 64, quarters });
    await choose(app, file, 'texture.map.metallic');
    await expect
      .poll(async () => {
        const [left, right] = await seen(app);
        return same(right!, before!) && !same(left!, right!);
      })
      .toBe(true);
  });

  test('bumps catch the light from above', async ({ app }) => {
    await paint(app, '#cccccc');
    // Above it leans upwards, below it leans to the floor.
    const [up, down]: Color[] = [
      [128, 218, 218],
      [128, 38, 218],
    ];
    const quarters = [up!, up!, down!, down!];
    const file = await pictureFile(app, { width: 64, height: 64, quarters });
    await choose(app, file, 'texture.map.bumps');
    await expect
      .poll(async () => {
        const [above, , below] = await seen(app);
        return lightness(above!) - lightness(below!);
      })
      .toBeGreaterThan(15);
  });
});

/** What the document holds of the pictures: how many pixels and which kind of file. */
const kept = (app: Page) =>
  app.evaluate(() =>
    (window as AppWindow).__polyfinch.session
      .images()
      .map(({ pixels, format }) => ({ pixels: [...pixels], format })),
  );

test('a photo is kept no larger than it is shown', async ({ app }) => {
  await takeCube(app);
  await viewFrom(app, 'front');
  const type = 'image/jpeg';
  await choose(app, await pictureFile(app, { width: 3000, height: 3000, type }));
  await expect(byId(app, 'texture.width')).toBeVisible();
  expect(await kept(app)).toEqual([{ pixels: [2048, 2048], format: 'jpeg' }]);
  await expectOnFront(app, [RED, GREEN, BLUE, YELLOW]);
});

test('small and large pictures are shown side by side', async ({ app }) => {
  const cube = await takeCube(app);
  await viewFrom(app, 'front');
  await choose(app, await pictureFile(app, { width: 64, height: 64 }));
  await expectOnFront(app, [RED, GREEN, BLUE, YELLOW]);
  await execute(app, {
    name: 'object.duplicate',
    params: { objects: [cube], offset: [1.2, 0, 0], linked: false },
  });
  const other = (await getObjects(app)).find(({ selected }) => selected)!;
  await select(app, other.id);
  // The same colours the other way round, and too large for the stack of the small ones.
  const quarters = [YELLOW, BLUE, GREEN, RED];
  await choose(app, await pictureFile(app, { width: 900, height: 900, quarters }));
  const besideFront = front.map(([x, y, z]) => [x + 1.2, y, z] as const);
  for (const [index, color] of quarters.entries()) {
    await expect.poll(() => shows(app, besideFront[index]!, color)).toBe(true);
  }
  await expectOnFront(app, [RED, GREEN, BLUE, YELLOW]);
  // Without the small one there is only the stack of the large ones.
  await undo(app);
  await select(app, cube);
  await choose(app, await pictureFile(app, { width: 900, height: 900, quarters }));
  await expectOnFront(app, quarters);
});

test('a file of which a part is missing is not put on anything', async ({ app }) => {
  await takeCube(app);
  const file = await pictureFile(app, { width: 64, height: 64 });
  await choose(app, file.slice(0, file.length - 30));
  await expect(app.getByRole('status')).toContainText('bir kısmı eksik ya da bozuk');
  expect(await kept(app)).toEqual([]);
  await expect(byId(app, 'texture.width')).toBeHidden();
});

test('covers the model on which a file is dropped, and beside it stays a reference', async ({
  app,
}) => {
  await takeCube(app);
  await viewFrom(app, 'front');
  const file = await pictureFile(app, { width: 64, height: 64 });
  const drop = async (point: readonly number[]) => {
    const { x: clientX, y: clientY } = await pagePoint(app, point);
    await app.evaluate(
      ({ file, clientX, clientY }) => {
        const dataTransfer = new DataTransfer();
        dataTransfer.items.add(new File([new Uint8Array(file)], 'label.png'));
        const init = { dataTransfer, clientX, clientY, bubbles: true, cancelable: true };
        for (const type of ['dragenter', 'dragover', 'drop']) {
          document.body.dispatchEvent(new DragEvent(type, init));
        }
      },
      { file, clientX, clientY },
    );
  };
  await drop(front[0]);
  await expectOnFront(app, [RED, GREEN, BLUE, YELLOW]);
  expect(await getObjects(app)).toHaveLength(1);
  await drop([-1.2, -0.5, 1.2]);
  await expect
    .poll(async () => (await getObjects(app)).filter(({ image }) => image))
    .toHaveLength(1);
});

test('many objects with pictures need no more drawing commands than plain ones', async ({
  app,
}) => {
  const file = await pictureFile(app);
  const commands = () =>
    app.evaluate(async () => {
      const { viewport } = (window as AppWindow).__polyfinch;
      await viewport.whenIdle();
      return (window as unknown as { drawn: () => number }).drawn();
    });
  await app.evaluate(() => {
    type Draw = (this: WebGL2RenderingContext, ...all: unknown[]) => void;
    const { drawElementsInstanced: many, drawElements: one } =
      WebGL2RenderingContext.prototype as unknown as Record<
        'drawElements' | 'drawElementsInstanced',
        Draw
      >;
    let count = 0;
    Object.assign(WebGL2RenderingContext.prototype, {
      drawElements(this: WebGL2RenderingContext, ...all: unknown[]) {
        count += 1;
        one.apply(this, all);
      },
      drawElementsInstanced(this: WebGL2RenderingContext, ...all: unknown[]) {
        count += 1;
        many.apply(this, all);
      },
    });
    Object.assign(window, {
      drawn() {
        const now = count;
        count = 0;
        return now;
      },
    });
    const { session } = (window as AppWindow).__polyfinch;
    for (let at = 0; at < 20; at += 1) {
      const shape = { kind: 'cube', size: 0.2 } as const;
      session.execute({ name: 'object.add', params: { shape, position: [at / 3 - 3, 2, 0] } });
    }
  });
  await commands();
  await viewFrom(app, 'front');
  const before = await commands();
  await app.evaluate((bytes) => {
    const { session } = (window as AppWindow).__polyfinch;
    // Two different ones, one after the other.
    session.objects().forEach(({ id }, at) => {
      if (at < 2) session.setTexture(Uint8Array.from(bytes), { objects: [id] });
    });
    const [first, second] = session.materials();
    session.objects().forEach(({ id }, at) => {
      const material = (at % 2 === 0 ? first : second)?.id;
      if (material === undefined) return;
      const params = { objects: [id], paint: { material } };
      session.execute({ name: 'object.setMaterial', params });
    });
  }, file);
  await commands();
  await viewFrom(app, 'top');
  expect(await commands()).toBeLessThanOrEqual(before);
});
