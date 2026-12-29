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

/** A hundred cubes in ten rows, seen from above; none of them is selected. */
async function addCubes(app: Page) {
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
}

test('a hundred equal cubes are drawn together, and each is still an object of its own', async ({
  app,
}) => {
  const alone = await drawings(app);
  await addCubes(app);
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

test('glass is drawn together where nothing lies behind it, and else from far to near', async ({
  app,
}) => {
  await addCubes(app);
  await byId(app, 'tool.material').click();
  await settle(app);
  const solid = await drawings(app);
  const objects = await getObjects(app);
  const paint = (ids: number[], color: string) => {
    const look = { color, metallic: 0, roughness: 0.1, glow: 0, transparency: 0.9 };
    return execute(app, { name: 'object.setMaterial', params: { objects: ids, paint: { look } } });
  };
  await paint(
    objects.map(({ id }) => id),
    '#3080ff',
  );
  await settle(app);
  // Each time once for what it takes from the light behind it, and once for its own light.
  expect(await drawings(app)).toBeLessThanOrEqual(solid + 6);

  // Behind a red one the blue one gets dark; beside it, it does not.
  const [low, high] = [objects[44], objects[45]];
  if (!low || !high) throw new Error('expected a hundred objects');
  const [x, y] = low.transform.position;
  await paint([high.id], '#ff3020');
  await setCamera(app, { target: [x, y, 0], distance: 32, yaw: 0, pitch: 1.5, flat: true });
  await settle(app);
  const before = await colorAt(app, [x, y, 1]);
  const params = { object: high.id, position: [x, y, 3] as [number, number, number] };
  await execute(app, { name: 'object.setPosition', params });
  await settle(app);
  const after = await colorAt(app, [x, y, 1]);
  expect(after[2]).toBeLessThan(before[2] - 40);
});

test('a hundred cubes of a hundred colours are still drawn together', async ({ app }) => {
  await addCubes(app);
  const plain = await drawings(app);
  const objects = await getObjects(app);
  const colorOf = (number: number) => `#${(0x203040 + number * 0x020100).toString(16)}`;
  await app.evaluate(
    (paints) => {
      const { session } = (window as unknown as AppWindow).__polyfinch;
      for (const { id, color } of paints) {
        const look = { color, metallic: 0, roughness: 0.5, glow: 0, transparency: 0 };
        session.execute({
          name: 'object.setMaterial',
          params: { objects: [id], paint: { look } },
        });
      }
    },
    objects.map(({ id }, number) => ({ id, color: colorOf(number) })),
  );
  await settle(app);
  expect(await drawings(app)).toBe(plain);

  const place = ({ transform: { position } }: (typeof objects)[number]) =>
    [position[0], position[1], 1] as const;
  const [first, last] = [objects[0], objects[99]];
  if (!first || !last) throw new Error('expected a hundred objects');
  const [dark, bright] = [await colorAt(app, place(first)), await colorAt(app, place(last))];
  // Only red and green grow from one to the next.
  expect(bright[0]).toBeGreaterThan(dark[0] + 100);
  expect(Math.abs(bright[2] - dark[2])).toBeLessThan(10);
});
