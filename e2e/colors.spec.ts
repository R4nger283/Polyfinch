import type { Page } from '@playwright/test';
import {
  byId,
  colorDistance,
  execute,
  getEditInfo,
  getObjects,
  pagePoint,
  settle,
  undo,
  viewColors,
  viewFrom,
  type Color,
} from './app';
import { expect, test } from './test';

const RED: Color = [210, 67, 60];
const BLUE: Color = [61, 134, 216];

/** The light makes a colour brighter or darker, but not another one. */
const isShadeOf = (seen: Color, wanted: Color) => {
  const [a, b] = [seen, wanted].map((color) => {
    const most = Math.max(...color, 1);
    return color.map((channel) => (255 * channel) / most) as Color;
  });
  return colorDistance(a!, b!) < 40;
};
/** Whether the place on the model has this colour on the screen. */
async function shows(app: Page, point: readonly number[], wanted: Color): Promise<boolean> {
  await settle(app);
  const box = await byId(app, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('expected the 3D view');
  const { x, y } = await pagePoint(app, point);
  const place = { x: (x - box.x) / box.width, y: (y - box.y) / box.height };
  const [seen] = await viewColors(app, [place]);
  return seen !== undefined && isShadeOf(seen, wanted);
}
const materialsOf = async (app: Page) => (await getObjects(app)).map(({ materials }) => materials);
const select = (app: Page, ...objects: number[]) =>
  execute(app, { name: 'selection.set', params: { objects } });
/** The cube that is there from the beginning, selected. */
async function takeCube(app: Page): Promise<number> {
  const [cube] = await getObjects(app);
  if (!cube) throw new Error('expected a cube');
  await select(app, cube.id);
  return cube.id;
}

test('paints objects and single faces, and takes the paint off again', async ({ app }) => {
  const cube = await takeCube(app);
  await byId(app, 'color.ready.red').click();
  await expect(byId(app, 'color.ready.red')).toHaveAttribute('aria-pressed', 'true');
  await viewFrom(app, 'top');
  await select(app);
  const spot = [0.2, 0.2, 1];
  expect(await shows(app, spot, RED)).toBe(true);

  // Only the face on top; the others stay red.
  await execute(app, { name: 'edit.start', params: { object: cube, kind: 'faces' } });
  const { x, y } = await pagePoint(app, spot);
  await app.mouse.click(x, y);
  expect(await getEditInfo(app)).toMatchObject({ selected: 1 });
  await byId(app, 'color.ready.blue').click();
  await execute(app, { name: 'edit.stop', params: {} });
  await select(app);
  expect(await shows(app, spot, BLUE)).toBe(true);
  await viewFrom(app, 'front');
  expect(await shows(app, [0.2, -0.5, 0.7], RED)).toBe(true);

  await select(app, cube);
  await byId(app, 'color.plain').click();
  expect(await materialsOf(app)).toEqual([[]]);
});

test('mixes a colour with the mouse and with the keyboard as one step each', async ({ app }) => {
  await takeCube(app);
  await byId(app, 'tool.mixColor').click();
  const mixer = byId(app, 'color.mix');
  const box = (await mixer.boundingBox())!;
  await app.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await app.mouse.down();
  await app.mouse.move(box.x + box.width - 2, box.y + 2, { steps: 5 });
  await app.mouse.up();
  const code = byId(app, 'color.code');
  await expect(code).not.toHaveValue('#cccccc');
  await undo(app);
  expect(await materialsOf(app)).toEqual([[]]);

  // Esc while the button is down: as if nothing had been touched.
  await app.mouse.down();
  await app.mouse.move(box.x + 20, box.y + 20, { steps: 3 });
  await app.keyboard.press('Escape');
  await app.mouse.move(box.x + 60, box.y + 60, { steps: 3 });
  await app.mouse.up();
  expect(await materialsOf(app)).toEqual([[]]);

  await code.fill('3D86D8');
  await code.press('Enter');
  await expect(code).toHaveValue('#3d86d8');
  await expect(byId(app, 'color.ready.blue')).toHaveAttribute('aria-pressed', 'true');
  await mixer.focus();
  await app.keyboard.press('ArrowDown');
  await expect(code).not.toHaveValue('#3d86d8');
  await undo(app);
  await expect(code).toHaveValue('#3d86d8');
});

test('takes the colour of another object', async ({ app }) => {
  const cube = await takeCube(app);
  await byId(app, 'color.ready.red').click();
  await byId(app, 'tool.addCube').click();
  const second = (await getObjects(app)).at(-1)!;
  await select(app, second.id);
  await byId(app, 'tool.takeColor').click();
  await expect(byId(app, 'tool.takeColor')).toHaveAttribute('aria-pressed', 'true');
  await viewFrom(app, 'top');
  await settle(app);
  const { x, y } = await pagePoint(app, [0.2, 0.2, 1]);
  await app.mouse.click(x, y);
  const [a, b] = await materialsOf(app);
  expect(b).toEqual(a);
  expect(b).toHaveLength(1);
  // The painted one stays selected, and the tool from before is back.
  const selected = (await getObjects(app)).filter((object) => object.selected);
  expect(selected.map(({ id }) => id)).toEqual([second.id]);
  expect(cube).not.toBe(second.id);
  await expect(byId(app, 'tool.move')).toHaveAttribute('aria-pressed', 'true');
});
