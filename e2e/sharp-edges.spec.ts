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

/**
 * Twelve sides around the Z axis, so they bend by 30 degrees. From the front, one of the upright
 * edges stands in the middle.
 */
async function addCylinder(app: Page): Promise<number> {
  const shape = { kind: 'cylinder', radius: 0.5, height: 1, segments: 12 } as const;
  const all = (await getObjects(app)).map(({ id }) => id);
  await execute(app, { name: 'object.delete', params: { objects: all } });
  await execute(app, { name: 'object.add', params: { shape, position: [0, 0, 0] } });
  await viewFrom(app, 'front');
  const [cylinder] = await getObjects(app);
  if (!cylinder) throw new Error('there is no cylinder');
  return cylinder.id;
}

async function colorsAt(app: Page, points: number[][]): Promise<Color[]> {
  const canvas = await byId(app, 'viewport.canvas').boundingBox();
  if (!canvas) throw new Error('no view');
  const places = await Promise.all(points.map((point) => pagePoint(app, point)));
  return viewColors(
    app,
    places.map(({ x, y }) => ({
      x: (x - canvas.x) / canvas.width,
      y: (y - canvas.y) / canvas.height,
    })),
  );
}

/**
 * How much the light changes across the upright edge in the middle, below the handles: about 3 if it
 * is round and 11 or more if it is sharp.
 */
async function creaseInTheMiddle(app: Page): Promise<number> {
  const [left, right] = await colorsAt(app, [
    [-0.03, -0.5, 0.25],
    [0.03, -0.5, 0.25],
  ]);
  if (!left || !right) throw new Error('no colours');
  return colorDistance(left, right);
}

async function clickEdge(app: Page, point: number[]) {
  const { x, y } = await pagePoint(app, point);
  await app.mouse.click(x, y);
  await settle(app);
}

test.describe('with all tools', () => {
  test.use({ settings: { level: 'advanced' } });

  test('an edge becomes sharp, shows it, and goes back to round', async ({ app }) => {
    const object = await addCylinder(app);
    await execute(app, { name: 'selection.set', params: { objects: [object] } });
    await app.keyboard.press('Shift+P');
    await settle(app);
    const round = await creaseInTheMiddle(app);

    await app.keyboard.press('2');
    await clickEdge(app, [0, -0.5, 0.5]);
    expect(await getEditInfo(app)).toMatchObject({ kind: 'edges', selected: 1, sharpEdges: 0 });
    await expect(byId(app, 'edit.sharpEdges')).toHaveCount(0);
    await app.keyboard.press('Control+k');
    expect(await getEditInfo(app)).toMatchObject({ selected: 1, sharpEdges: 1 });
    await expect(byId(app, 'edit.sharpEdges')).toContainText('1 keskin kenar.');

    // With nothing selected the line is violet: more blue and red than green.
    await execute(app, { name: 'edit.selectBy', params: { by: 'nothing' } });
    const [line, plain] = await colorsAt(app, [
      [0, -0.5, 0.5],
      [0.25, -0.433, 0.5],
    ]);
    if (!line || !plain) throw new Error('no colours');
    expect(line[2] - line[1]).toBeGreaterThan(60);
    expect(plain[2] - plain[1]).toBeLessThan(20);

    await app.keyboard.press('Tab');
    await settle(app);
    const sharp = await creaseInTheMiddle(app);
    expect(sharp).toBeGreaterThan(2 * round);

    await app.keyboard.press('2');
    await clickEdge(app, [0, -0.5, 0.5]);
    await app.keyboard.press('Control+l');
    await expect(byId(app, 'edit.sharpEdges')).toHaveCount(0);
    await app.keyboard.press('Tab');
    await settle(app);
    expect(Math.abs((await creaseInTheMiddle(app)) - round)).toBeLessThan(1);
  });

  test('the outline of faces becomes sharp, and a flat surface says why not', async ({ app }) => {
    const object = await addCylinder(app);
    await execute(app, { name: 'edit.start', params: { object, kind: 'faces' } });
    await clickEdge(app, [0.13, -0.48, 0.5]);
    expect((await getEditInfo(app))?.selected).toBe(1);
    await byId(app, 'tool.clearSharp').click();
    await expect(app.getByRole('status')).toContainText("Önce Pürüzsüz'e bas");
    await execute(app, { name: 'mesh.setSmooth', params: { smooth: true } });
    await byId(app, 'tool.markSharp').click();
    expect((await getEditInfo(app))?.sharpEdges).toBe(4);
    await app.keyboard.press('Control+z');
    expect((await getEditInfo(app))?.sharpEdges).toBe(0);
  });

  test('an angle decides for the whole object and can be put right', async ({ app }) => {
    const object = await addCylinder(app);
    await execute(app, { name: 'selection.set', params: { objects: [object] } });
    await app.keyboard.press('Control+m');
    const angle = byId(app, 'lastOperation.angle');
    await expect(angle).toHaveValue('30°');
    const round = await creaseInTheMiddle(app);
    await angle.fill('20');
    await angle.press('Enter');
    await settle(app);
    expect(await creaseInTheMiddle(app)).toBeGreaterThan(2 * round);

    await angle.fill('200');
    await angle.press('Enter');
    await expect(app.getByRole('status')).toContainText('0 ile 180 derece');
    await expect(angle).toHaveValue('20°');

    const start = { name: 'edit.start', params: { object, kind: 'edges' } } as const;
    await execute(app, start);
    expect((await getEditInfo(app))?.sharpEdges).toBe(36);
    // The tool and the other angle are one step.
    await undo(app);
    await undo(app);
    await execute(app, start);
    expect((await getEditInfo(app))?.sharpEdges).toBe(0);
  });

  test('an angle without effect says so and stays adjustable', async ({ app }) => {
    const all = (await getObjects(app)).map(({ id }) => id);
    await execute(app, { name: 'object.delete', params: { objects: all } });
    const shape = { kind: 'sphere', radius: 0.5, segments: 32, rings: 16 } as const;
    await execute(app, { name: 'object.add', params: { shape, position: [0, 0, 0] } });
    const [sphere] = await getObjects(app);
    if (!sphere) throw new Error('there is no sphere');
    await execute(app, { name: 'selection.set', params: { objects: [sphere.id] } });
    await app.keyboard.press('Shift+P');
    await byId(app, 'tool.smoothByAngle').click();
    await expect(app.getByRole('status')).toContainText('hiçbir şey değişmedi');
    const angle = byId(app, 'lastOperation.angle');
    await expect(angle).toHaveValue('30°');
    await angle.fill('5');
    await angle.press('Enter');
    await expect(app.getByRole('status')).not.toContainText('hiçbir şey değişmedi');
    const start = { name: 'edit.start', params: { object: sphere.id, kind: 'edges' } } as const;
    await execute(app, start);
    expect((await getEditInfo(app))?.sharpEdges).toBeGreaterThan(400);
    // Back to the smooth sphere. There was no step before the angle did something.
    await undo(app);
    await undo(app);
    await expect(angle).toHaveCount(0);
    await execute(app, start);
    expect((await getEditInfo(app))?.sharpEdges).toBe(0);
  });
});

test('beginners get the smooth look without choosing angles', async ({ app }) => {
  const object = await addCylinder(app);
  await execute(app, { name: 'selection.set', params: { objects: [object] } });
  await expect(byId(app, 'tool.smoothLook')).toBeVisible();
  await expect(byId(app, 'tool.smoothByAngle')).toHaveCount(0);
  await execute(app, { name: 'edit.start', params: { object, kind: 'edges' } });
  await expect(byId(app, 'tool.markSharp')).toHaveCount(0);
});
