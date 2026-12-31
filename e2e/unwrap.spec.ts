import type { Page } from '@playwright/test';
import type { FlatBox, FlatInfo } from '../src/session/types';
import { around, gripsOf, lookAt, middleOf, toCanvas, type Spot } from '../src/ui/unwrap/flat';
import {
  byId,
  execute,
  getEditInfo,
  getObjects,
  pagePoint,
  settle,
  undo,
  viewFrom,
  type AppWindow,
  type Point,
} from './app';
import { expect, test } from './test';

const flatInfo = (app: Page): Promise<FlatInfo> =>
  app.evaluate(() => {
    const { session } = (window as unknown as AppWindow).__polyfinch;
    return session.withFlatView((_, info) => info);
  });

const selectedBox = async (app: Page): Promise<FlatBox> => {
  const { selected } = await flatInfo(app);
  if (!selected) throw new Error('nothing is selected');
  return selected;
};

async function editCube(app: Page): Promise<number> {
  const [cube] = await getObjects(app);
  if (!cube) throw new Error('expected a cube');
  await execute(app, { name: 'edit.start', params: { object: cube.id, kind: 'faces' } });
  return cube.id;
}

/** How the panel shows a surface that it has just been given, and where that is on the page. */
async function watch(app: Page) {
  const canvas = byId(app, 'unwrap.canvas');
  await canvas.scrollIntoViewIfNeeded();
  await settle(app);
  const place = await canvas.boundingBox();
  const { bounds, layout } = await flatInfo(app);
  if (!place || !bounds) throw new Error('nothing is laid out');
  const look = lookAt(around(bounds, layout === 'square'), place);
  const onPage = ([x, y]: Spot): Point => ({ x: place.x + x, y: place.y + y });
  return {
    at: (spot: Spot) => onPage(toCanvas(look, place, spot)),
    grip: (kind: 'size' | 'turn', box: FlatBox) => {
      const found = gripsOf(box, look, place).find((grip) => grip.kind === kind);
      if (!found) throw new Error('no grip');
      return onPage(found.at);
    },
    scale: look.scale,
  };
}

async function drag(app: Page, from: Point, to: Point) {
  await app.mouse.move(from.x, from.y);
  await app.mouse.down();
  await app.mouse.move((from.x + to.x) / 2, (from.y + to.y) / 2);
  await app.mouse.move(to.x, to.y);
}

test.describe('with all tools', () => {
  test.use({ settings: { level: 'advanced' } });

  test('a piece is dragged in the picture, in one step', async ({ app }) => {
    await editCube(app);
    await app.keyboard.press('Control+F10');
    await expect(byId(app, 'unwrap.state')).toContainText('henüz düz açılmadı');
    await expect(byId(app, 'unwrap.canvas')).toHaveCount(0);
    await byId(app, 'tool.layOutSquare').click();
    await expect(byId(app, 'unwrap.state')).toContainText('6 parça');

    await execute(app, {
      name: 'edit.select',
      params: { elements: { faces: [2] }, how: 'replace' },
    });
    const before = await selectedBox(app);
    await execute(app, { name: 'edit.selectBy', params: { by: 'nothing' } });
    const view = await watch(app);
    const from = view.at(middleOf(before));
    await drag(app, from, { x: from.x + 30, y: from.y - 20 });
    // The model follows before the button is let go.
    const during = await selectedBox(app);
    expect(during.min[0] - before.min[0]).toBeCloseTo(30 / view.scale, 3);
    expect(during.min[1] - before.min[1]).toBeCloseTo(20 / view.scale, 3);
    await app.mouse.up();
    expect(await selectedBox(app)).toEqual(during);
    await undo(app);
    expect(await selectedBox(app)).toEqual(before);
  });

  test('grips turn and resize, Escape gives up, and arrow keys move a little', async ({ app }) => {
    await editCube(app);
    await byId(app, 'tool.unwrapPanel').click();
    await byId(app, 'tool.layOutSquare').click();
    await expect(byId(app, 'unwrap.state')).toContainText('6 parça');
    await execute(app, {
      name: 'edit.select',
      params: { elements: { faces: [2] }, how: 'replace' },
    });
    const before = await selectedBox(app);
    const wide = before.max[0] - before.min[0];
    const view = await watch(app);
    const middle = view.at(middleOf(before));

    const corner = view.grip('size', before);
    const twice = { x: 2 * corner.x - middle.x, y: 2 * corner.y - middle.y };
    await drag(app, corner, twice);
    let now = await selectedBox(app);
    expect((now.max[0] - now.min[0]) / wide).toBeCloseTo(2, 1);
    await app.keyboard.press('Escape');
    await app.mouse.up();
    expect(await selectedBox(app)).toEqual(before);

    // An eighth of the way around, a square is as wide as its diagonal.
    const above = view.grip('turn', before);
    const away = (middle.y - above.y) / Math.SQRT2;
    await drag(app, above, { x: middle.x - away, y: middle.y - away });
    await app.mouse.up();
    now = await selectedBox(app);
    expect((now.max[0] - now.min[0]) / wide).toBeCloseTo(Math.SQRT2, 1);
    await expect(byId(app, 'lastOperation.angle')).toHaveValue(/^45/);
    await undo(app);

    await byId(app, 'unwrap.canvas').focus();
    await app.keyboard.press('ArrowRight');
    now = await selectedBox(app);
    expect(now.min[0]).toBeGreaterThan(before.min[0]);
    expect(now.min[1]).toBeCloseTo(before.min[1], 5);
    await undo(app);

    // However long a key is held, it is one step.
    await byId(app, 'unwrap.canvas').focus();
    for (let times = 0; times < 5; times += 1) await app.keyboard.down('ArrowUp');
    await app.keyboard.up('ArrowUp');
    const far = await selectedBox(app);
    expect(far.min[1] - before.min[1]).toBeCloseTo(5 * (now.min[0] - before.min[0]), 5);
    await undo(app);
    expect(await selectedBox(app)).toEqual(before);
    await app.keyboard.down('ArrowUp');
    await app.keyboard.press('Escape');
    await app.keyboard.up('ArrowUp');
    expect(await selectedBox(app)).toEqual(before);
  });

  test('both halves of a mirrored shape are taken together', async ({ app }) => {
    await editCube(app);
    await byId(app, 'tool.unwrapPanel').click();
    await byId(app, 'tool.layOutSquare').click();
    await expect(byId(app, 'unwrap.state')).toContainText('6 parça');
    const symmetrize = { axis: 'x', keep: 'positive' } as const;
    await execute(app, { name: 'mesh.symmetrize', params: symmetrize });
    await execute(app, { name: 'edit.selectBy', params: { by: 'nothing' } });
    const { bounds } = await flatInfo(app);
    if (!bounds) throw new Error('nothing is laid out');
    const view = await watch(app);
    const canvas = byId(app, 'unwrap.canvas');
    // A side of the one half lies on the same side of the other one, turned over.
    const found = await app.evaluate(({ min, max }) => {
      const { session } = (window as unknown as AppWindow).__polyfinch;
      const steps = Array.from({ length: 24 }, (_, step) => (step + 0.5) / 24);
      const spots = steps.flatMap((across) =>
        steps.map((up): [number, number] => [
          min[0] + across * (max[0] - min[0]),
          min[1] + up * (max[1] - min[1]),
        ]),
      );
      return spots.find((spot) => session.pieceAt(spot, false).length > 1) ?? null;
    }, bounds);
    if (!found) throw new Error('no piece has both halves');
    const first = view.at(found);
    await app.mouse.click(first.x, first.y);
    expect((await getEditInfo(app))?.selected).toBeGreaterThan(1);
    // Away from the corners, where the grips are.
    const { x, y } = view.at(middleOf(await selectedBox(app)));
    await app.mouse.move(x, y);
    await expect(canvas).toHaveCSS('cursor', 'move');
    await app.keyboard.down('Shift');
    await app.mouse.click(x, y);
    await app.keyboard.up('Shift');
    expect((await getEditInfo(app))?.selected).toBe(0);
  });

  test('a seam leaves pieces alone that somebody has moved, and says so', async ({ app }) => {
    const cube = await editCube(app);
    await byId(app, 'tool.unwrapPanel').click();
    await byId(app, 'tool.layOutPieces').click();
    const take = (faces: number[]) =>
      execute(app, { name: 'edit.select', params: { elements: { faces }, how: 'replace' } });
    await take([2]);
    await execute(app, { name: 'mesh.transformPlaces', params: { offset: [3, 0] } });
    const moved = await selectedBox(app);
    // It is still the same layout, wherever the pieces are.
    expect((await flatInfo(app)).layout).toBe('pieces');
    await app.keyboard.press('Shift+F9');
    await expect(byId(app, 'notice.layOutAnew')).toBeVisible();
    expect((await getEditInfo(app))?.seamEdges).toBe(4);
    expect(await selectedBox(app)).toEqual(moved);
    await byId(app, 'notice.layOutAnew').click();
    await expect.poll(async () => (await selectedBox(app)).max[0]).toBeLessThan(1);
    expect(await getEditInfo(app)).toMatchObject({ object: cube, laid: { byHand: false } });
    // From now on seams cut at once again, without a word.
    await app.keyboard.press('Control+F9');
    await expect(byId(app, 'notice.layOutAnew')).toHaveCount(0);
    expect((await getEditInfo(app))?.seamEdges).toBe(0);
  });

  test('pieces on top of each other are chosen one after the other', async ({ app }) => {
    await editCube(app);
    await byId(app, 'tool.unwrapPanel').click();
    await byId(app, 'tool.layOutPieces').click();
    await expect(byId(app, 'unwrap.state')).toContainText('üst üste');
    const view = await watch(app);
    const { x, y } = view.at([0.05, 0.05]);
    const facesOf = async () => {
      const chosen = await app.evaluate(() => {
        const { session } = (window as unknown as AppWindow).__polyfinch;
        return session.pieceAt([0.05, 0.05], false);
      });
      expect(await getEditInfo(app)).toMatchObject({ selected: 1 });
      return chosen;
    };
    await app.mouse.click(x, y);
    const first = await facesOf();
    await app.mouse.click(x, y);
    expect(await facesOf()).not.toEqual(first);

    // Beside each other nothing hides another one.
    await byId(app, 'tool.packPlaces').click();
    await expect(byId(app, 'unwrap.state')).toContainText('yan yana');
  });

  test('a cylinder with seams becomes two discs and a strip', async ({ app }) => {
    const all = (await getObjects(app)).map(({ id }) => id);
    await execute(app, { name: 'object.delete', params: { objects: all } });
    const shape = { kind: 'cylinder', radius: 0.5, height: 1, segments: 12 } as const;
    await execute(app, { name: 'object.add', params: { shape, position: [0, 0, 0] } });
    await viewFrom(app, 'front');
    const [cylinder] = await getObjects(app);
    if (!cylinder) throw new Error('there is no cylinder');
    await execute(app, { name: 'edit.start', params: { object: cylinder.id, kind: 'edges' } });
    // From the front, one of the upright edges stands in the middle.
    const upright = await pagePoint(app, [0, -0.5, 0.5]);
    await app.mouse.click(upright.x, upright.y);
    await app.keyboard.press('Shift+F9');
    const [lids, sides] = await app.evaluate((id) => {
      const { session } = (window as unknown as AppWindow).__polyfinch;
      const faces = Array.from({ length: session.editInfo()?.faces ?? 0 }, (_, face) => face);
      const isLid = (face: number) => session.faceCorners(id, face).length > 4;
      return [faces.filter(isLid), faces.filter((face) => !isLid(face))] as const;
    }, cylinder.id);
    expect([lids.length, sides.length]).toEqual([2, 12]);
    const take = (faces: number[]) =>
      execute(app, { name: 'edit.select', params: { elements: { faces }, how: 'replace' } });
    await take(lids);
    await app.keyboard.press('Shift+F9');
    expect((await getEditInfo(app))?.seamEdges).toBe(25);

    await app.keyboard.press('Control+F6');
    await expect(byId(app, 'unwrap.state')).toContainText('3 parça');
    await take(sides);
    const { min, max } = await selectedBox(app);
    const [wide, high] = [max[0] - min[0], max[1] - min[1]];
    // As long as the way around and as high as the cylinder, whichever way it lies.
    const around = 12 * Math.sin(Math.PI / 12);
    expect(Math.max(wide, high) / Math.min(wide, high)).toBeCloseTo(around, 2);
  });

  test('it is there while something is edited, and until it is closed', async ({ app }) => {
    const cube = await editCube(app);
    await byId(app, 'tool.unwrapPanel').click();
    await expect(byId(app, 'panel.unwrap')).toBeVisible();
    await execute(app, { name: 'edit.stop', params: {} });
    await expect(byId(app, 'panel.unwrap')).toHaveCount(0);
    await execute(app, { name: 'edit.start', params: { object: cube, kind: 'faces' } });
    await expect(byId(app, 'panel.unwrap')).toBeVisible();
    await byId(app, 'unwrap.close').click();
    await expect(byId(app, 'panel.unwrap')).toHaveCount(0);
  });
});

test('beginners do not see it', async ({ app }) => {
  await editCube(app);
  await expect(byId(app, 'tool.flatLook')).toBeVisible();
  await expect(byId(app, 'tool.unwrapPanel')).toHaveCount(0);
});
