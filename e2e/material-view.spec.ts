import type { Page } from '@playwright/test';
import type { MaterialLook } from '../src/session';
import {
  byId,
  colorDistance,
  execute,
  getObjects,
  pagePoint,
  setCamera,
  settle,
  viewColors,
  type Color,
} from './app';
import { expect, test } from './test';

const plain: MaterialLook = {
  ...{ color: '#cccccc', metallic: 0, roughness: 0.5, glow: 0, transparency: 0 },
};

/** The colours at places of the model. */
async function colorsAt(app: Page, places: readonly (readonly number[])[]): Promise<Color[]> {
  await settle(app);
  const box = await byId(app, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('expected the 3D view');
  const points = await Promise.all(places.map((place) => pagePoint(app, place)));
  return viewColors(
    app,
    points.map(({ x, y }) => ({ x: (x - box.x) / box.width, y: (y - box.y) / box.height })),
  );
}

/** Balls beside each other, seen from the front; the cube is gone. */
async function addBalls(app: Page, looks: readonly Partial<MaterialLook>[]) {
  const [cube] = await getObjects(app);
  await execute(app, { name: 'object.delete', params: { objects: [cube?.id ?? 0] } });
  for (const [at, look] of looks.entries()) {
    const shape = { kind: 'sphere', radius: 0.5, segments: 48, rings: 24 } as const;
    await execute(app, { name: 'object.add', params: { shape, position: [at * 1.2, 0, 0] } });
    const ball = (await getObjects(app)).at(-1);
    const params = { objects: [ball?.id ?? 0], paint: { look: { ...plain, ...look } } };
    await execute(app, { name: 'object.setMaterial', params });
  }
  await execute(app, { name: 'selection.set', params: { objects: [] } });
  const middle = ((looks.length - 1) * 1.2) / 2;
  await setCamera(app, { target: [middle, 0, 0.5], distance: 7, yaw: 0, pitch: 0, flat: true });
}

/** Up and down the middle of a ball. */
const along = (ball: number) =>
  [0.1, 0.25, 0.4, 0.5, 0.6, 0.75, 0.9].map((height) => [ball * 1.2, 0, height]);
const lightness = ([red, green, blue]: Color) => (red + green + blue) / 3;
/** How different its darkest and its brightest places are. */
const contrast = (colors: Color[]) => {
  const all = colors.map(lightness);
  return Math.max(...all) - Math.min(...all);
};

test('metal, plastic and glass look different in the material view', async ({ app }) => {
  const color = '#c9a24a';
  await addBalls(app, [
    { color, roughness: 1 },
    { color, metallic: 1, roughness: 0.1 },
    { color, roughness: 0.05, transparency: 0.9 },
    { color: '#000000', glow: 1, glowColor: '#00ff40' },
  ]);
  const look = async () => [
    await colorsAt(app, along(0)),
    await colorsAt(app, along(1)),
    await colorsAt(app, along(2)),
    await colorsAt(app, along(3)),
  ];
  const [chalk = [], gold = [], glass = [], lamp = []] = await look();
  // The solid view shows only their colours.
  for (const same of [gold, glass]) {
    expect(colorDistance(same[3] ?? [0, 0, 0], chalk[3] ?? [255, 255, 255])).toBeLessThan(3);
  }
  expect(Math.max(...(lamp[3] ?? [255]))).toBeLessThan(10);

  await app.keyboard.press('4');
  await expect(byId(app, 'tool.material')).toHaveAttribute('aria-pressed', 'true');
  const [dull = [], shiny = [], clear = [], shining = []] = await look();
  expect(contrast(shiny)).toBeGreaterThan(contrast(dull) + 40);
  const [background] = await colorsAt(app, [[1.8, 0, 0.98]]);
  const middle = (colors: Color[]) => colors[3] ?? ([NaN, NaN, NaN] satisfies Color);
  expect(colorDistance(middle(clear), background ?? [0, 0, 0])).toBeLessThan(
    colorDistance(middle(dull), background ?? [0, 0, 0]) / 2,
  );
  const [red, green, blue] = middle(shining);
  expect(green).toBeGreaterThan(200);
  expect(Math.max(red, blue)).toBeLessThan(green - 60);

  // And back again.
  await byId(app, 'tool.material').click();
  const [again = []] = await look();
  expect(colorDistance(middle(again), middle(chalk))).toBeLessThan(3);
});

test('one sees through glass, and not through what stands behind it', async ({ app }) => {
  await addBalls(app, [{ color: '#ffffff', roughness: 0, transparency: 1 }]);
  await app.keyboard.press('4');
  const [empty] = await colorsAt(app, [[0, 0, 0.5]]);
  const cube = { shape: { kind: 'cube', size: 0.4 }, position: [0, 1, 0.3] } as const;
  await execute(app, { name: 'object.add', params: { ...cube, position: [0, 1, 0.3] } });
  const behind = (await getObjects(app)).at(-1);
  const red = { look: { ...plain, color: '#d02020' } };
  await execute(app, {
    name: 'object.setMaterial',
    params: { objects: [behind?.id ?? 0], paint: red },
  });
  await execute(app, { name: 'selection.set', params: { objects: [] } });
  const [through] = await colorsAt(app, [[0, 0, 0.5]]);
  if (!empty || !through) throw new Error('missing colours');
  expect(through[0] - through[1]).toBeGreaterThan(empty[0] - empty[1] + 60);
});

test('a face seen from its wrong side warns in the material view as well', async ({ app }) => {
  await app.keyboard.press('Control+a');
  await app.keyboard.press('Delete');
  await byId(app, 'tool.addPlane').click();
  await app.keyboard.press('q');
  await setCamera(app, { target: [0, 0, 0], distance: 5, yaw: 0.6, pitch: -0.9, flat: false });
  const [solid] = await colorsAt(app, [[0.2, 0.2, 0]]);
  await app.keyboard.press('4');
  const [shiny] = await colorsAt(app, [[0.2, 0.2, 0]]);
  expect(colorDistance(solid ?? [0, 0, 0], shiny ?? [255, 255, 255])).toBeLessThan(3);
});
