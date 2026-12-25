/** The tools of the Advanced mode for the form and the triangles of what is being edited. */
import type { Page } from '@playwright/test';
import type { CoreSession, EditInfo } from '../src/session';
import { byId, execute, getEditInfo, getObjects, settle } from './app';
import { expect, test } from './test';

test.use({ settings: { level: 'advanced' } });

type Place = [x: number, y: number, z: number];

/** Where the core has the points of the edited object, in the world. */
async function points(app: Page): Promise<Place[]> {
  const numbers = await app.evaluate(() => {
    const { session } = (window as unknown as { __polyfinch: { session: CoreSession } })
      .__polyfinch;
    return session.withEditBuffers(({ points }) => Array.from(points));
  });
  return Array.from({ length: numbers.length / 3 }, (_, at): Place => {
    const [x = 0, y = 0, z = 0] = numbers.slice(at * 3, at * 3 + 3);
    return [x, y, z];
  });
}

async function edited(app: Page): Promise<EditInfo> {
  const info = await getEditInfo(app);
  if (!info) throw new Error('nothing is being edited');
  return info;
}
const size = async (app: Page) => (await getObjects(app))[0]?.size;
const near = (values: readonly number[], digits = 3) =>
  values.map((value) => expect.closeTo(value, digits) as unknown);
const distance = (a: Place, b: Place) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

async function adjust(app: Page, id: string, text: string) {
  const field = byId(app, `lastOperation.${id}`);
  await field.fill(text);
  await field.press('Enter');
  await settle(app);
}

/** The starting cube: 1 m, standing on the ground. Everything is selected. */
async function editCube(app: Page, cuts = 0) {
  await app.keyboard.press('3');
  await app.keyboard.press('Control+a');
  if (cuts > 0) await execute(app, { name: 'mesh.subdivide', params: { cuts } });
}

/** Instead of the cube a flat sheet on the ground, 2 m wide, with `segments` faces on a side. */
async function editSheet(app: Page, segments: number) {
  const [cube] = await getObjects(app);
  await execute(app, { name: 'object.delete', params: { objects: [cube?.id ?? 0] } });
  const shape = { kind: 'plane', size: 2, segments } as const;
  await execute(app, { name: 'object.add', params: { shape, position: [0, 0, 0] } });
  await app.keyboard.press('1');
}

async function selectPointAt(app: Page, place: Place) {
  const all = await points(app);
  const at = all.findIndex((point) => distance(point, place) < 0.001);
  expect(at, `no point at ${place.join()}`).toBeGreaterThanOrEqual(0);
  await execute(app, { name: 'edit.select', params: { elements: { points: [at] } } });
  return at;
}

test('inflating pushes every side out by the same length', async ({ app }) => {
  await editCube(app);
  await byId(app, 'tool.inflate').click();
  await expect(byId(app, 'lastOperation.distance')).toHaveValue('5 cm');
  expect(await size(app)).toEqual(near([1.1, 1.1, 1.1]));
  await adjust(app, 'distance', '-10');
  expect(await size(app)).toEqual(near([0.8, 0.8, 0.8]));
  // Down to nothing the cube is as it was before, and from there it goes up again.
  await adjust(app, 'distance', '0');
  await expect(byId(app, 'lastOperation.distance')).toHaveValue('0 cm');
  expect(await size(app)).toEqual(near([1, 1, 1]));
  await adjust(app, 'distance', '-10');
  expect(await size(app)).toEqual(near([0.8, 0.8, 0.8]));

  await app.keyboard.press('Control+z');
  expect(await size(app)).toEqual(near([1, 1, 1]));
  // The upper face by itself goes straight up.
  await execute(app, { name: 'edit.select', params: { elements: { faces: [1] } } });
  await app.keyboard.press('Shift+E');
  expect(await size(app)).toEqual(near([1, 1, 1.05]));
});

test('relaxing flattens a bump and leaves the rim alone, unless it is asked to', async ({
  app,
}) => {
  await editSheet(app, 4);
  const middle = await selectPointAt(app, [0, 0, 0]);
  await execute(app, { name: 'mesh.move', params: { offset: [0, 0, 0.4] } });
  await app.keyboard.press('Control+a');
  await byId(app, 'tool.relax').click();
  const height = async () => (await points(app))[middle]?.[2];
  expect(await height()).toBeCloseTo(0.2, 4);
  expect(await size(app)).toEqual(near([2, 2, 0.2]));

  // Its four neighbours have come up by a quarter of that way.
  await adjust(app, 'repeats', '2');
  expect(await height()).toBeCloseTo(0.125, 4);
  await adjust(app, 'repeats', '0');
  await expect(app.getByRole('status')).toContainText('1 ile 100 arasında');
  await adjust(app, 'repeats', '1');
  await adjust(app, 'strength', '100');
  expect(await height()).toBeCloseTo(0, 4);

  // The corners of the sheet are cut off.
  await byId(app, 'lastOperation.rim').selectOption('yes');
  await settle(app);
  const corners = (await points(app)).filter(([x, y]) => Math.abs(x) + Math.abs(y) > 1.9);
  expect(corners).toEqual([]);
  await app.keyboard.press('Control+z');
  expect(await height()).toBeCloseTo(0.4, 4);
});

test('a finely divided cube becomes a ball, and a coarse one says what it needs', async ({
  app,
}) => {
  await editCube(app);
  await byId(app, 'tool.toSphere').click();
  await expect(app.getByRole('status')).toContainText('önce Böl');
  expect(await size(app)).toEqual(near([1, 1, 1]));

  await execute(app, { name: 'mesh.subdivide', params: { cuts: 3 } });
  const radii = async () =>
    (await points(app)).map((point) => distance(point, [0, 0, 0.5])).sort((a, b) => a - b);
  const [least = 0, most = 0] = [(await radii())[0], (await radii()).at(-1)];
  expect(most - least).toBeGreaterThan(0.3);
  await app.keyboard.press('Control+Shift+O');
  const ball = await radii();
  expect((ball.at(-1) ?? 1) - (ball[0] ?? 0)).toBeLessThan(0.001);
  expect(ball[0]).toBeGreaterThan(least);
  expect(ball[0]).toBeLessThan(most);

  await adjust(app, 'share', '50');
  const half = await radii();
  expect((half.at(-1) ?? 0) - (half[0] ?? 0)).toBeCloseTo((most - least) / 2, 3);
});

test('scattering moves every point a little, and each throw another way', async ({ app }) => {
  await editCube(app, 2);
  const before = await points(app);
  await byId(app, 'tool.scatter').click();
  await expect(byId(app, 'lastOperation.distance')).toHaveValue('2 cm');
  await adjust(app, 'distance', '10');
  const moved = async () => {
    const now = await points(app);
    const ways = now.map((point, at) => distance(point, before[at] ?? point));
    expect(Math.max(...ways)).toBeLessThanOrEqual(0.1001);
    // A place in a ball is hardly ever its middle.
    expect(ways.filter((way) => way > 0.01).length).toBeGreaterThan(before.length * 0.9);
    return now;
  };
  const seed = byId(app, 'lastOperation.seed');
  const first = await moved();
  const firstSeed = await seed.inputValue();
  await byId(app, 'lastOperation.seed.another').click();
  await settle(app);
  await expect(seed).not.toHaveValue(firstSeed);
  const second = await moved();
  const apart = second.map((point, at) => distance(point, first[at] ?? point));
  expect(apart.filter((way) => way > 0.01).length).toBeGreaterThan(before.length * 0.8);

  // The number brings the first one back, and all of it was one step.
  await adjust(app, 'seed', firstSeed);
  expect(await points(app)).toEqual(first);
  await app.keyboard.press('Control+z');
  expect(await points(app)).toEqual(before);
});

test('faces become triangles, also around a tip, and pairs become faces again', async ({ app }) => {
  await editCube(app);
  await byId(app, 'tool.triangulate').click();
  expect(await edited(app)).toMatchObject({ points: 8, faces: 12, selected: 12, openEdges: 0 });
  await byId(app, 'lastOperation.triangles').selectOption('center');
  await settle(app);
  expect(await edited(app)).toMatchObject({ points: 14, faces: 24, openEdges: 0 });
  expect(await size(app)).toEqual(near([1, 1, 1]));
  await adjust(app, 'height', '25 cm');
  expect(await size(app)).toEqual(near([1.5, 1.5, 1.5]));
  await byId(app, 'lastOperation.triangles').selectOption('corners');
  await settle(app);
  expect(await edited(app)).toMatchObject({ points: 8, faces: 12 });

  await app.keyboard.press('Shift+Q');
  expect(await edited(app)).toMatchObject({ points: 8, faces: 6, selected: 6, openEdges: 0 });
  await app.keyboard.press('Control+z');
  await app.keyboard.press('Control+z');
  expect(await edited(app)).toMatchObject({ faces: 6 });
  await app.keyboard.press('Shift+T');
  expect(await edited(app)).toMatchObject({ faces: 12 });
});

test('only triangles that are flat and square enough are joined', async ({ app }) => {
  // One face with a corner pulled out to twice the length: 37 degrees off at the tip.
  await editSheet(app, 1);
  await selectPointAt(app, [1, 1, 0]);
  await execute(app, { name: 'mesh.move', params: { offset: [1, 1, 0] } });
  await app.keyboard.press('3');
  await app.keyboard.press('Control+a');
  await byId(app, 'tool.triangulate').click();
  expect((await edited(app)).faces).toBe(2);
  await byId(app, 'tool.joinTriangles').click();
  await expect(byId(app, 'lastOperation.slant')).toHaveValue('40°');
  expect((await edited(app)).faces).toBe(1);
  await adjust(app, 'slant', '30');
  await expect(byId(app, 'lastOperation.slant')).toHaveValue('30°');
  expect((await edited(app)).faces).toBe(2);

  // Bent along the line between them, by half a right angle and more.
  await app.keyboard.press('Control+z');
  await app.keyboard.press('1');
  await selectPointAt(app, [2, 2, 0]);
  await execute(app, { name: 'mesh.move', params: { offset: [-1, -1, 2] } });
  await app.keyboard.press('3');
  await app.keyboard.press('Control+a');
  await byId(app, 'tool.joinTriangles').click();
  await expect(app.getByRole('status')).toContainText('hiçbir şeyi değiştirmiyor');
  expect((await edited(app)).faces).toBe(2);
});

test('a face comes loose in place and can be pulled away', async ({ app }) => {
  await app.keyboard.press('3');
  await execute(app, { name: 'edit.select', params: { elements: { faces: [1] } } });
  await byId(app, 'tool.split').click();
  expect(await edited(app)).toMatchObject({ points: 12, faces: 6, openEdges: 8, selected: 1 });
  expect(await size(app)).toEqual(near([1, 1, 1]));
  await expect(byId(app, 'edit.openEdges')).toContainText('8 açık kenar');
  await execute(app, { name: 'mesh.move', params: { offset: [0, 0, 0.5] } });
  // The walls have stayed: four points on every level.
  const levels = (await points(app)).map(([, , z]) => z.toFixed(2)).sort();
  expect(levels).toEqual(['0.00', '1.00', '1.50'].flatMap((z) => [z, z, z, z]));
  expect(await getObjects(app)).toHaveLength(1);
  await app.keyboard.press('Control+z');
  await app.keyboard.press('Control+z');
  expect(await edited(app)).toMatchObject({ points: 8, openEdges: 0 });

  // Everything at once has nothing to come loose from, and a mirror could not follow.
  await app.keyboard.press('Control+a');
  await app.keyboard.press('Control+Shift+V');
  await expect(app.getByRole('status')).toContainText('ayrılamaz');
  await byId(app, 'tool.mirrorEditing').click();
  await execute(app, { name: 'edit.select', params: { elements: { faces: [1] } } });
  await app.keyboard.press('Control+Shift+V');
  await expect(app.getByRole('status')).toContainText('Ayna açıkken');
  expect(await edited(app)).toMatchObject({ points: 8, openEdges: 0 });
});

test('with the soft selection the surroundings follow', async ({ app }) => {
  await editSheet(app, 8);
  await byId(app, 'tool.soft').click();
  const middle = await selectPointAt(app, [0, 0, 0]);
  await app.keyboard.press('Shift+E');
  await expect(byId(app, 'lastOperation.reach')).toHaveValue('50 cm');
  await adjust(app, 'distance', '30');
  const lifted = async () => (await points(app)).filter(([, , z]) => z > 0.001).length;
  expect((await points(app))[middle]?.[2]).toBeCloseTo(0.3, 4);
  // The point and the ring of eight around it; the next ones lie exactly on the edge.
  expect(await lifted()).toBe(9);
  await adjust(app, 'reach', '1 m');
  expect(await lifted()).toBeGreaterThan(30);
  await app.keyboard.press('Control+z');
  expect(await lifted()).toBe(0);
});

test.describe('for beginners', () => {
  test.use({ settings: { level: 'basic', language: 'en' } });

  test('they stay out of sight but are found by their Blender names', async ({ app }) => {
    await editCube(app);
    await expect(byId(app, 'tool.closeHoles')).toBeVisible();
    await expect(byId(app, 'tool.inflate')).toHaveCount(0);
    await expect(byId(app, 'tool.split')).toHaveCount(0);
    const list = app.getByRole('listbox');
    for (const [typed, found] of [
      ['shrink/fatten', 'Inflate'],
      ['smooth vertices', 'Relax'],
      ['to sphere', 'Round to a Sphere'],
      ['randomize', 'Scatter'],
      ['tris to quads', 'Join Triangles'],
      ['split', 'Split Off'],
      ['poke', 'Split into Triangles'],
    ] as const) {
      await app.keyboard.press('Space');
      await byId(app, 'commands.query').fill(typed);
      await expect(list.getByRole('option').first(), typed).toContainText(found);
      if (typed !== 'poke') await app.keyboard.press('Escape');
    }
    await app.keyboard.press('Enter');
    expect((await edited(app)).faces).toBe(12);
  });
});
