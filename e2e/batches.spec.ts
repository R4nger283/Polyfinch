import type { Page } from '@playwright/test';
import {
  byId,
  colorDistance,
  execute,
  getObjects,
  pagePoint,
  setCamera,
  settle,
  viewColors,
  type AppWindow,
  type Color,
} from './app';
import { expect, test } from './test';

/** How many drawing commands the graphics card gets for one picture. */
const drawings = (app: Page) =>
  app.evaluate(async () => {
    const hook = (window as unknown as AppWindow).__polyfinch;
    const card = WebGL2RenderingContext.prototype as unknown as Record<string, unknown>;
    const names = ['drawElements', 'drawArrays', 'drawElementsInstanced', 'drawArraysInstanced'];
    const originals = names.map((name) => [name, card[name]] as const);
    let count = 0;
    for (const [name, original] of originals) {
      card[name] = function (this: unknown, ...values: unknown[]) {
        count += 1;
        (original as (...values: unknown[]) => void).apply(this, values);
      };
    }
    const camera = hook.viewport.getCamera();
    hook.viewport.setCamera({ ...camera, distance: camera.distance * 1.001 });
    await hook.whenIdle();
    for (const [name, original] of originals) card[name] = original;
    return count;
  });

/** The colour at a place in the scene. */
async function colorAt(app: Page, place: readonly number[]): Promise<Color> {
  const box = await byId(app, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('no canvas');
  const { x, y } = await pagePoint(app, place);
  const at = { x: (x - box.x) / box.width, y: (y - box.y) / box.height };
  const [color] = await viewColors(app, [at]);
  if (!color) throw new Error('no colour');
  return color;
}

test('a hundred equal cubes are drawn together, and each is still an object of its own', async ({
  app,
}) => {
  const alone = await drawings(app);
  await app.evaluate(() => {
    const { session } = (window as unknown as AppWindow).__polyfinch;
    for (let number = 1; number < 100; number += 1) {
      const position: [number, number, number] = [
        (number % 10) * 2,
        Math.floor(number / 10) * 2,
        0,
      ];
      const params = { shape: { kind: 'cube', size: 1 } as const, position };
      session.execute({ name: 'object.add', params });
    }
    session.execute({ name: 'selection.set', params: { objects: [] } });
  });
  await setCamera(app, { target: [9, 9, 0], distance: 32, yaw: 0, pitch: 1.2, flat: false });
  await settle(app);
  expect(await drawings(app)).toBeLessThanOrEqual(alone + 1);

  const objects = await getObjects(app);
  const [one, other] = [objects[44], objects[55]];
  if (!one || !other) throw new Error('expected a hundred objects');
  const topOf = ({ transform: { position } }: typeof one, height = 1) =>
    [position[0], position[1], height] as const;
  const background = await colorAt(app, [1, 1, 0]);
  const cube = await colorAt(app, topOf(one));
  expect(colorDistance(cube, background)).toBeGreaterThan(40);

  const selected = async () =>
    (await getObjects(app)).filter((it) => it.selected).map(({ id }) => id);
  const click = async (place: readonly number[]) => {
    const { x, y } = await pagePoint(app, place);
    await app.mouse.click(x, y);
  };
  await click(topOf(one));
  expect(await selected()).toEqual([one.id]);

  await execute(app, { name: 'object.setVisible', params: { objects: [one.id], visible: false } });
  await execute(app, { name: 'object.move', params: { objects: [other.id], offset: [0, 0, 3] } });
  await settle(app);
  expect(colorDistance(await colorAt(app, topOf(one, 0)), background)).toBeLessThan(20);
  expect(colorDistance(await colorAt(app, topOf(other, 4)), cube)).toBeLessThan(5);
  await click(topOf(other, 4));
  expect(await selected()).toEqual([other.id]);
});
