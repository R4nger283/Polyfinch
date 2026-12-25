import type { Page } from '@playwright/test';
import type { CoreSession, EditInfo } from '../src/session';
import {
  byId,
  colorDistance,
  execute,
  getCamera,
  getEditInfo,
  getObjects,
  pagePoint,
  settle,
  viewColors,
  viewFrom,
} from './app';
import { expect, test } from './test';

/** The starting cube: 1 m, standing on the ground in the middle. Its front looks towards -Y. */
const FRONT = [0.1, -0.5, 0.4];
const RIGHT = [0.5, 0.1, 0.4];
const TOP = [0.1, 0.1, 1];

async function edited(app: Page): Promise<EditInfo> {
  const info = await getEditInfo(app);
  if (!info) throw new Error('nothing is being edited');
  return info;
}
const selected = async (app: Page) => (await edited(app)).selected;
const near = (values: readonly number[], digits = 2) =>
  values.map((value) => expect.closeTo(value, digits) as unknown);

async function clickAt(app: Page, point: number[], modifiers: 'Shift'[] = []) {
  const { x, y } = await pagePoint(app, point);
  for (const key of modifiers) await app.keyboard.down(key);
  await app.mouse.click(x, y);
  for (const key of modifiers) await app.keyboard.up(key);
  await settle(app);
}

/** What is drawn at a point of the model. */
async function colorAt(app: Page, point: number[]) {
  const canvas = await byId(app, 'viewport.canvas').boundingBox();
  if (!canvas) throw new Error('no view');
  const { x, y } = await pagePoint(app, point);
  const place = { x: (x - canvas.x) / canvas.width, y: (y - canvas.y) / canvas.height };
  const [color] = await viewColors(app, [place]);
  if (!color) throw new Error('no colour');
  return color;
}

/** The button stays down. */
async function drag(app: Page, from: number[], to: number[]) {
  const [a, b] = [await pagePoint(app, from), await pagePoint(app, to)];
  await app.mouse.move(a.x, a.y);
  await app.mouse.down();
  await app.mouse.move(b.x, b.y, { steps: 5 });
}

/** Drags with the chosen tool, but by an exact amount. */
async function dragTyped(app: Page, from: number[], to: number[], amount: string) {
  await drag(app, from, to);
  await app.keyboard.type(amount);
  await app.keyboard.press('Enter');
  await app.mouse.up();
  await settle(app);
}

test.describe('the editing mode', () => {
  test('begins with a button or a key and leaves the object alone', async ({ app }) => {
    const before = await getObjects(app);
    await byId(app, 'mode.edit').click();
    await expect(byId(app, 'mode.edit')).toHaveAttribute('aria-pressed', 'true');
    await expect(byId(app, 'tool.editFaces')).toHaveAttribute('aria-pressed', 'true');
    await expect(byId(app, 'tool.addCube')).toHaveCount(0);
    await expect(byId(app, 'edit.selected')).toHaveText('Seçmek için bir yüze tıkla.');

    await clickAt(app, FRONT);
    await expect(byId(app, 'edit.selected')).toHaveText('1 yüz seçili');
    await app.keyboard.press('Tab');
    expect(await getEditInfo(app)).toBeNull();
    await expect(byId(app, 'mode.object')).toHaveAttribute('aria-pressed', 'true');
    expect((await getObjects(app)).map(({ size }) => size)).toEqual(before.map((o) => o.size));

    await app.keyboard.press('1');
    expect((await edited(app)).kind).toBe('points');
    await byId(app, 'mode.object').click();
    expect(await getEditInfo(app)).toBeNull();
  });

  test('leaves Tab to the keyboard user who goes from button to button', async ({ app }) => {
    await byId(app, 'tool.move').focus();
    await app.keyboard.press('Tab');
    expect(await getEditInfo(app)).toBeNull();
    await expect(byId(app, 'tool.rotate')).toBeFocused();
  });

  test('wants one object and says so', async ({ app }) => {
    await byId(app, 'tool.addCube').click();
    await app.keyboard.press('Control+a');
    await byId(app, 'mode.edit').click();
    expect(await getEditInfo(app)).toBeNull();
    await expect(app.getByRole('status')).toContainText('tek bir nesne seç');
  });

  test('offers to change the mode for a tool of the other one', async ({ app }) => {
    await app.keyboard.press('b');
    await expect(app.getByRole('status')).toContainText('Böl');
    await byId(app, 'notice.switchMode').click();
    expect(await edited(app)).toMatchObject({ kind: 'faces', selected: 0 });

    await app.keyboard.press('Control+d');
    await expect(app.getByRole('status')).toContainText('Çoğalt');
    await byId(app, 'notice.switchMode').click();
    expect(await getEditInfo(app)).toBeNull();
    expect(await getObjects(app)).toHaveLength(1);
  });
});

test.describe('choosing parts', () => {
  test('a click replaces, Shift adds and removes, beside the object lets go', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await clickAt(app, FRONT);
    expect((await edited(app)).middle).toEqual(near([0, -0.5, 0.5]));
    await clickAt(app, TOP);
    expect((await edited(app)).middle).toEqual(near([0, 0, 1]));
    await clickAt(app, RIGHT, ['Shift']);
    expect(await selected(app)).toBe(2);
    await clickAt(app, TOP, ['Shift']);
    expect((await edited(app)).middle).toEqual(near([0.5, 0, 0.5]));
    await clickAt(app, [-1.5, -1, 0]);
    expect(await selected(app)).toBe(0);
  });

  test('points and edges are found near the pointer, hidden ones are not', async ({ app }) => {
    await app.keyboard.press('1');
    await clickAt(app, [0.47, -0.5, 0.97]);
    expect((await edited(app)).middle).toEqual(near([0.5, -0.5, 1]));
    await app.keyboard.press('2');
    await clickAt(app, [0.5, -0.49, 0.3]);
    expect((await edited(app)).middle).toEqual(near([0.5, -0.5, 0.5]));

    // The far corner on the ground lies behind the cube, until the x-ray view shows it.
    await app.keyboard.press('1');
    const hidden = [-0.5, 0.5, 0];
    await clickAt(app, hidden);
    expect(await selected(app)).toBe(0);
    await app.keyboard.press('x');
    await clickAt(app, hidden);
    expect((await edited(app)).middle).toEqual(near(hidden));
  });

  test('a box takes what can be seen, in the x-ray view everything', async ({ app }) => {
    await app.keyboard.press('1');
    await byId(app, 'tool.select').click();
    const middle = await pagePoint(app, [0, 0, 0.5]);
    const box = async () => {
      await app.mouse.move(middle.x - 180, middle.y - 170);
      await app.mouse.down();
      await app.mouse.move(middle.x + 150, middle.y + 150, { steps: 4 });
      await app.mouse.up();
      await settle(app);
      return selected(app);
    };
    expect(await box()).toBe(7);
    await app.keyboard.press('x');
    expect(await box()).toBe(8);
  });

  test('the selection grows, turns around and covers everything', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await clickAt(app, TOP);
    await byId(app, 'tool.selectMore').click();
    expect(await selected(app)).toBe(5);
    await byId(app, 'tool.selectInvert').click();
    expect((await edited(app)).middle).toEqual(near([0, 0, 0]));
    await byId(app, 'tool.selectLinked').click();
    expect(await selected(app)).toBe(6);
    await byId(app, 'tool.selectLess').click();
    await app.keyboard.press('Control+a');
    expect(await selected(app)).toBe(6);
  });

  test('what is selected looks selected', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await byId(app, 'tool.select').click();
    const [front, right] = [await colorAt(app, FRONT), await colorAt(app, RIGHT)];
    await clickAt(app, FRONT);
    expect(colorDistance(await colorAt(app, FRONT), front)).toBeGreaterThan(40);
    expect(colorDistance(await colorAt(app, RIGHT), right)).toBeLessThan(5);
  });
});

test('focusing on one point shows what is around it', async ({ app }) => {
  await app.keyboard.press('1');
  await clickAt(app, [0.5, -0.5, 1]);
  await app.keyboard.press('f');
  await settle(app);
  const { target, distance } = await getCamera(app);
  expect(target).toEqual(near([0.5, -0.5, 1]));
  expect(distance).toBeGreaterThan(0.3);
  expect(distance).toBeLessThan(1.5);
});

test.describe('shaping', () => {
  test('a face is pulled out in one step and can be put right afterwards', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await byId(app, 'tool.extrude').click();
    await drag(app, [0.3, -0.5, 0.3], [0.3, -0.9, 0.3]);
    await expect(byId(app, 'viewport.measure')).toHaveText(/^(39|40)(,\d+)? cm$/);
    await app.keyboard.press('Escape');
    expect((await edited(app)).faces).toBe(6);
    await app.mouse.up();

    await dragTyped(app, [0.3, -0.5, 0.3], [0.3, -0.9, 0.3], '0,5');
    expect(await edited(app)).toMatchObject({ faces: 10, openEdges: 0, selected: 1 });
    expect((await edited(app)).middle).toEqual(near([0, -1, 0.5]));

    const distance = byId(app, 'lastOperation.distance');
    await distance.fill('80 cm');
    await distance.press('Enter');
    expect((await edited(app)).middle).toEqual(near([0, -1.3, 0.5]));

    await byId(app, 'edit.undo').click();
    expect((await edited(app)).faces).toBe(6);
  });

  test('two faces are pulled in the way that the user chooses', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await clickAt(app, FRONT);
    await clickAt(app, RIGHT, ['Shift']);
    await byId(app, 'tool.extrude').click();
    // Both are selected, so taking one of them pulls both.
    await dragTyped(app, [0.3, -0.5, 0.2], [0.6, -0.9, 0.2], '0,2');
    expect(await edited(app)).toMatchObject({ faces: 12, openEdges: 0, selected: 2 });
    await byId(app, 'lastOperation.way').selectOption('each');
    expect(await edited(app)).toMatchObject({ faces: 14, selected: 2 });
    await app.keyboard.press('Control+z');
    expect((await edited(app)).faces).toBe(6);
  });

  test('a hole shows itself and is closed again', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await clickAt(app, FRONT);
    await byId(app, 'tool.delete').click();
    await expect(byId(app, 'edit.openEdges')).toContainText('4 açık kenar.');
    await app.keyboard.press('2');
    await clickAt(app, [0.1, -0.5, 1]);
    await clickAt(app, [0.1, -0.5, 0], ['Shift']);
    await clickAt(app, [0.5, -0.5, 0.4], ['Shift']);
    await clickAt(app, [-0.5, -0.5, 0.4], ['Shift']);
    expect(await selected(app)).toBe(4);
    await byId(app, 'tool.fill').click();
    expect(await edited(app)).toMatchObject({ faces: 6, openEdges: 0 });
    await expect(byId(app, 'edit.openEdges')).toHaveCount(0);
  });

  test('points are moved, merged and dissolved', async ({ app }) => {
    await app.keyboard.press('1');
    await byId(app, 'tool.move').click();
    await dragTyped(app, [0.5, -0.5, 1], [0.9, -0.5, 1], '0,25');
    expect((await edited(app)).middle).toEqual(near([0.75, -0.5, 1]));
    await clickAt(app, [0.5, 0.5, 1], ['Shift']);
    await byId(app, 'tool.merge').click();
    expect(await edited(app)).toMatchObject({ points: 7, openEdges: 0 });
    await app.keyboard.press('Control+z');

    await app.keyboard.press('2');
    await clickAt(app, [0.75, -0.5, 1]);
    await app.keyboard.press('Control+a');
    await byId(app, 'tool.subdivide').click();
    expect((await edited(app)).faces).toBe(24);
    const cuts = byId(app, 'lastOperation.cuts');
    await cuts.fill('2');
    await cuts.press('Enter');
    expect((await edited(app)).faces).toBe(54);
  });

  test('a refused step says why and what to do instead', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await byId(app, 'tool.fill').click();
    await expect(app.getByRole('status')).toContainText('Hiçbir parça seçili değil');
    await app.keyboard.press('Control+a');
    await byId(app, 'tool.delete').click();
    await expect(app.getByRole('status')).toContainText('Nesne moduna geçip sil');
    expect((await edited(app)).faces).toBe(6);
  });

  test('objects become one and come apart again', async ({ app }) => {
    await byId(app, 'tool.addCube').click();
    await app.keyboard.press('Control+a');
    await byId(app, 'tool.join').click();
    expect(await getObjects(app)).toHaveLength(1);
    await byId(app, 'mode.edit').click();
    await clickAt(app, FRONT);
    await byId(app, 'tool.selectLinked').click();
    expect(await selected(app)).toBe(6);
    await byId(app, 'tool.separate').click();
    expect(await getObjects(app)).toHaveLength(2);
  });
});

/** The stage is done when these two can be made from the starting cube with the tools on screen. */
test.describe('models from a cube', () => {
  test('a cup', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await byId(app, 'tool.inset').click();
    await dragTyped(app, [0.35, -0.3, 1], [0.2, -0.2, 1], '0,1');
    await byId(app, 'tool.extrude').click();
    // Pushed into the cube: a number goes on in the direction of the drag.
    await dragTyped(app, [0.2, 0.2, 1], [0.2, 0.2, 0.8], '0,9');
    const cup = await edited(app);
    expect(cup).toMatchObject({ faces: 14, openEdges: 0, selected: 1 });
    expect(cup.middle).toEqual(near([0, 0, 0.1]));
    await byId(app, 'mode.object').click();
    const [object] = await getObjects(app);
    expect(object?.size).toEqual(near([1, 1, 1]));
  });

  test('a simple house', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await byId(app, 'tool.extrude').click();
    await dragTyped(app, [0.2, 0.2, 1], [0.2, 0.2, 1.3], '0,5');
    // The roof: both ends of the upper face shrink to a point, which leaves the ridge.
    await app.keyboard.press('2');
    await clickAt(app, [0.1, -0.5, 1.5]);
    await clickAt(app, [0.1, 0.5, 1.5], ['Shift']);
    expect(await selected(app)).toBe(2);
    await byId(app, 'tool.merge').click();
    await byId(app, 'lastOperation.at').selectOption('eachPiece');
    expect(await edited(app)).toMatchObject({ points: 10, openEdges: 0 });

    // The door.
    await app.keyboard.press('3');
    await clickAt(app, FRONT);
    await byId(app, 'tool.inset').click();
    await dragTyped(app, [0.4, -0.5, 0.2], [0.2, -0.5, 0.3], '0,3');
    await byId(app, 'tool.extrude').click();
    await dragTyped(app, [0.1, -0.5, 0.4], [0.1, -0.3, 0.4], '0,1');
    expect(await edited(app)).toMatchObject({ openEdges: 0, selected: 1 });
    expect((await edited(app)).middle).toEqual(near([0, -0.4, 0.5]));

    // One step back for every step that was made.
    const history = byId(app, 'edit.undo');
    while ((await history.getAttribute('aria-disabled')) !== 'true') await history.click();
    const [object] = await getObjects(app);
    expect(object).toMatchObject({ pointCount: 8, faceCount: 6 });
  });
});

test.describe('lines of edges', () => {
  /** The upper edge of the front lies between here and there. */
  const ON_THE_FRONT = [0.1, -0.5, 0.9];

  test('a click cuts around the object where the pointer shows it', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await byId(app, 'tool.cutLoop').click();
    const { x, y } = await pagePoint(app, ON_THE_FRONT);
    // Down the middle of the front there will be a line, before anything is changed.
    const middle = [0, -0.5, 0.4];
    const before = await colorAt(app, middle);
    await app.mouse.move(x, y);
    await settle(app);
    expect(colorDistance(await colorAt(app, middle), before)).toBeGreaterThan(20);
    expect((await edited(app)).faces).toBe(6);
    await app.mouse.click(x, y);
    await settle(app);
    const cut = await edited(app);
    expect(cut).toMatchObject({ kind: 'edges', selected: 4, faces: 10, openEdges: 0 });
    expect(cut.middle).toEqual(near([0, 0, 0.5]));

    const cuts = byId(app, 'lastOperation.cuts');
    await cuts.fill('3');
    await cuts.press('Enter');
    expect(await edited(app)).toMatchObject({ selected: 12, faces: 18 });
    const slide = byId(app, 'lastOperation.slide');
    await slide.fill('50');
    await slide.press('Enter');
    expect(Math.abs((await edited(app)).middle?.[0] ?? 0)).toBeCloseTo(0.125, 5);
    await app.keyboard.press('Control+z');
    expect(await edited(app)).toMatchObject({ kind: 'faces', faces: 6 });
  });

  test('dragging slides the new line, a number makes several, Esc leaves nothing', async ({
    app,
  }) => {
    await byId(app, 'mode.edit').click();
    await app.keyboard.press('v');
    await drag(app, ON_THE_FRONT, [0.3, -0.5, 0.9]);
    await expect(byId(app, 'viewport.measure')).toContainText('× 1');
    await expect(byId(app, 'viewport.measure')).toContainText('%');
    expect((await edited(app)).middle?.[0]).toBeGreaterThan(0.1);
    await app.keyboard.press('Escape');
    await app.mouse.up();
    expect(await edited(app)).toMatchObject({ faces: 6, selected: 0 });

    await dragTyped(app, ON_THE_FRONT, ON_THE_FRONT, '2');
    expect(await edited(app)).toMatchObject({ faces: 14, selected: 8 });
  });

  test('a double click takes the whole line, or the row of faces', async ({ app }) => {
    const double = async (point: number[], keys: 'Shift'[] = []) => {
      const { x, y } = await pagePoint(app, point);
      for (const key of keys) await app.keyboard.down(key);
      await app.mouse.dblclick(x, y);
      for (const key of keys) await app.keyboard.up(key);
      await settle(app);
    };
    await byId(app, 'mode.edit').click();
    await app.keyboard.press('q');
    // The row that crosses the upright edge on the right: all four walls.
    await double([0.45, -0.5, 0.5]);
    expect(await edited(app)).toMatchObject({ kind: 'faces', selected: 4 });

    await app.keyboard.press('v');
    await clickAt(app, ON_THE_FRONT);
    await app.keyboard.press('q');
    await clickAt(app, [-1.5, -1, 0]);
    expect(await selected(app)).toBe(0);
    await double([0, -0.5, 0.6]);
    expect(await selected(app)).toBe(4);
    await double([0.5, -0.5, 0.5], ['Shift']);
    expect(await selected(app)).toBe(5);
    await double([0, -0.5, 0.6], ['Shift']);
    expect(await selected(app)).toBe(1);

    await clickAt(app, [0, -0.5, 0.6]);
    await byId(app, 'tool.selectLoop').click();
    expect(await selected(app)).toBe(4);
  });

  test('a line slides by hand and by percent, and other parts say why not', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await app.keyboard.press('v');
    await clickAt(app, ON_THE_FRONT);
    await byId(app, 'tool.slide').click();
    await drag(app, [0, -0.5, 0.6], [0.25, -0.5, 0.6]);
    const { middle } = await edited(app);
    expect(middle?.[0]).toBeGreaterThan(0.15);
    await app.keyboard.type('50');
    await expect(byId(app, 'viewport.measure')).toHaveText('%50');
    await app.keyboard.press('Enter');
    await app.mouse.up();
    expect((await edited(app)).middle).toEqual(near([0.25, 0, 0.5]));
    // Which way is forwards depends on the model, not on the screen.
    const amount = byId(app, 'lastOperation.slide');
    const isForward = !(await amount.inputValue()).startsWith('-');
    await amount.fill(isForward ? '-50' : '50');
    await amount.press('Enter');
    expect((await edited(app)).middle).toEqual(near([-0.25, 0, 0.5]));

    // All of them together have branches everywhere.
    await app.keyboard.press('Control+a');
    await drag(app, [0.5, -0.5, 0.5], [0.3, -0.5, 0.5]);
    await app.mouse.up();
    await expect(app.getByRole('status')).toContainText('dallanmayan');
    expect(await edited(app)).toMatchObject({ kind: 'edges', selected: 20, points: 12 });
  });

  test('a cut that is not possible says why', async ({ app }) => {
    const [cube] = await getObjects(app);
    await execute(app, { name: 'object.delete', params: { objects: [cube?.id ?? 0] } });
    const shape = { kind: 'icosphere', radius: 0.5, subdivisions: 1 } as const;
    await execute(app, { name: 'object.add', params: { shape, position: [0, 0, 0] } });
    await byId(app, 'mode.edit').click();
    await app.keyboard.press('v');
    await clickAt(app, [0, 0, 1]);
    await expect(app.getByRole('status')).toContainText('dört kenarlı');
    expect((await edited(app)).selected).toBe(0);
  });
});

test('a soft selection takes its surroundings along, as far as the wheel says', async ({ app }) => {
  const [cube] = await getObjects(app);
  await execute(app, { name: 'object.delete', params: { objects: [cube?.id ?? 0] } });
  const shape = { kind: 'plane', size: 2, segments: 8 } as const;
  await execute(app, { name: 'object.add', params: { shape, position: [0, 0, 0] } });
  await byId(app, 'mode.edit').click();
  await byId(app, 'tool.move').click();
  await byId(app, 'tool.soft').click();
  await expect(byId(app, 'tool.soft')).toHaveAttribute('aria-pressed', 'true');
  const reach = byId(app, 'soft.reach');
  await expect(reach).toHaveValue('50 cm');

  // Upwards, by an exact amount.
  await drag(app, [0.1, 0.1, 0], [0.1, 0.1, 0.2]);
  await app.mouse.wheel(0, -200);
  await expect(reach).not.toHaveValue('50 cm');
  const wide = await reach.inputValue();
  await app.keyboard.press('z');
  await app.keyboard.type('0,4');
  await app.keyboard.press('Enter');
  await app.mouse.up();
  await settle(app);
  expect((await edited(app)).middle).toEqual(near([0.125, 0.125, 0.4]));
  // The corners of the sheet stay where they are, and what lies between makes a hill.
  const heights = await app.evaluate(() => {
    const { session } = (window as unknown as { __polyfinch: { session: CoreSession } })
      .__polyfinch;
    return session.withEditBuffers(({ points }) => points.filter((_, at) => at % 3 === 2).slice());
  });
  const all = Object.values(heights);
  expect(Math.min(...all)).toBeCloseTo(0);
  expect(all.filter((height) => height > 0.01 && height < 0.39).length).toBeGreaterThan(8);

  await expect(byId(app, 'lastOperation.reach')).toHaveValue(wide);
  await app.keyboard.press('Control+z');
  expect((await getObjects(app))[0]?.size[2]).toBe(0);
});

test('with the mirror both sides change, whichever one is taken', async ({ app }) => {
  await byId(app, 'mode.edit').click();
  await byId(app, 'tool.mirrorEditing').click();
  await expect(byId(app, 'tool.mirrorEditing')).toHaveAttribute('aria-pressed', 'true');
  await clickAt(app, RIGHT);
  await expect(byId(app, 'edit.selected')).toHaveText('2 yüz seçili');
  await byId(app, 'tool.extrude').click();
  await dragTyped(app, [0.5, 0.1, 0.4], [0.9, 0.1, 0.4], '0,3');
  expect((await getObjects(app))[0]?.size).toEqual(near([1.6, 1, 1]));

  // The left side, which was selected as the image of the right one only.
  await viewFrom(app, 'left');
  await byId(app, 'tool.move').click();
  await drag(app, [-0.8, 0.42, 0.08], [-0.8, 0.42, 0.3]);
  await app.keyboard.press('z');
  await app.keyboard.type('0,2');
  await app.keyboard.press('Enter');
  await app.mouse.up();
  await settle(app);
  expect((await edited(app)).middle).toEqual(near([-0.8, 0, 0.7]));
  expect((await getObjects(app))[0]?.size).toEqual(near([1.6, 1, 1.2]));

  // The move, the change of sides and the extrusion.
  for (let step = 0; step < 3; step += 1) await app.keyboard.press('Control+z');
  expect((await getObjects(app))[0]?.size).toEqual(near([1, 1, 1]));
  await app.keyboard.press('a');
  await expect(byId(app, 'tool.mirrorEditing')).toHaveAttribute('aria-pressed', 'false');
});

test('a bridge opens two faces and can be cut and turned afterwards', async ({ app }) => {
  await byId(app, 'mode.edit').click();
  await clickAt(app, TOP);
  await byId(app, 'tool.bridge').click();
  await expect(app.getByRole('status')).toContainText('iki ayrı yüz');

  // Bottom and top.
  await execute(app, { name: 'edit.select', params: { elements: { faces: [0, 1] } } });
  await execute(app, { name: 'mesh.inset', params: { thickness: 0.2 } });
  await app.keyboard.press('Shift+B');
  expect(await edited(app)).toMatchObject({ faces: 16, selected: 4, openEdges: 0 });
  const cuts = byId(app, 'lastOperation.cuts');
  await cuts.fill('2');
  await cuts.press('Enter');
  expect(await edited(app)).toMatchObject({ faces: 24, selected: 12, openEdges: 0 });
  await app.keyboard.press('Control+z');
  expect(await edited(app)).toMatchObject({ faces: 14, selected: 2 });
});

/** As if the user had chosen this file in the import window. Begins to edit what is in it. */
async function editImported(app: Page, name: string, lines: string[]) {
  const before = (await getObjects(app)).length;
  const chooser = app.waitForEvent('filechooser');
  await byId(app, 'menu.file').click();
  await byId(app, 'menuItem.importFile').click();
  const buffer = Buffer.from(lines.join('\n'));
  await (await chooser).setFiles({ name, mimeType: '', buffer });
  await byId(app, 'import.keep').click();
  await expect.poll(async () => (await getObjects(app)).length).toBe(before + 1);
  const imported = (await getObjects(app)).at(-1);
  if (!imported) throw new Error('nothing was imported');
  await execute(app, { name: 'selection.set', params: { objects: [imported.id] } });
  await byId(app, 'mode.edit').click();
  return imported.id;
}

test('a file full of small faults is cleaned up', async ({ app }) => {
  // A cube without a lid whose faces do not share their points.
  const corners = ['-1 0 1', '1 0 1', '1 0 -1', '-1 0 -1', '-1 2 1', '1 2 1', '1 2 -1', '-1 2 -1'];
  const faces = ['3210', '0154', '1265', '2376', '3047'].map((face) => [...face].map(Number));
  const point = (corner: number) => `v ${corners[corner] ?? ''}`;
  await editImported(app, 'faults.obj', [
    ...faces.flat().map(point),
    ...faces.map((_, face) => `f ${[1, 2, 3, 4].map((at) => String(face * 4 + at)).join(' ')}`),
  ]);
  expect(await edited(app)).toMatchObject({ points: 20, faces: 5, openEdges: 20 });
  const status = app.getByRole('status');
  await byId(app, 'tool.mergeNear').click();
  await expect(status).toHaveText('12 nokta azaldı.');
  await expect(byId(app, 'lastOperation.distance')).toHaveValue('0,1 mm');
  expect(await edited(app)).toMatchObject({ points: 8, openEdges: 4 });
  await byId(app, 'tool.closeHoles').click();
  await expect(status).toHaveText('1 delik kapatıldı.');
  await expect(byId(app, 'edit.openEdges')).toHaveCount(0);

  // A wire that sticks out of a corner.
  await execute(app, { name: 'edit.select', params: { elements: { points: [6] } } });
  await execute(app, { name: 'mesh.extrude', params: { distance: 0.5 } });
  await byId(app, 'tool.deleteLoose').click();
  await expect(status).toHaveText('2 başıboş parça silindi.');

  await byId(app, 'tool.editFaces').click();
  await app.keyboard.press('Control+a');
  await byId(app, 'tool.subdivide').click();
  expect((await edited(app)).faces).toBe(24);
  await byId(app, 'tool.dissolveFlat').click();
  await expect(status).toHaveText('36 kenar azaldı; şekil aynı.');
  expect(await edited(app)).toMatchObject({ points: 8, faces: 6 });
  await byId(app, 'tool.dissolveFlat').click();
  await expect(status).toContainText('zaten istediğin gibi');
});

test('a broken mesh opens in the editing mode and shows where it is open', async ({ app }) => {
  // Three faces share the edge from 0 to 1, and one edge belongs to no face at all.
  const points = [
    ...[0, 0, 0, 0, 0, 1, 1, 0, 1, 1, 0, 0],
    ...[-1, 0, 1, -1, 0, 0, 0, 1, 1, 0, 1, 0],
  ];
  const broken = await editImported(app, 'broken.obj', [
    ...Array.from({ length: 8 }, (_, at) => `v ${points.slice(at * 3, at * 3 + 3).join(' ')}`),
    ...['f 1 2 3 4', 'f 1 2 5 6', 'f 1 2 7 8'],
  ]);
  expect(await edited(app)).toMatchObject({ object: broken, faces: 3 });
  await expect(byId(app, 'edit.openEdges')).toBeVisible();
  await app.keyboard.press('Control+a');
  await byId(app, 'tool.fixFacing').click();
  await byId(app, 'tool.subdivide').click();
  expect((await edited(app)).faces).toBe(12);
});
