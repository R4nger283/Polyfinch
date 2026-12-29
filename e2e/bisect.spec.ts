import type { Page } from '@playwright/test';
import type { CoreSession, EditInfo } from '../src/session';
import { project } from '../src/viewport/camera';
import { moved, rotated, type Vec3 } from '../src/viewport/vectors';
import {
  byId,
  chooseFrom,
  execute,
  getCamera,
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

/**
 * Beside the starting cube of one metre, to the left and to the right of its front. The viewer
 * looks down a little, so at the back of the cube the plane is about half a metre lower.
 */
const LEFT = [-0.8, -0.5, 0.65];
const RIGHT = [0.8, -0.5, 0.75];

async function edited(app: Page): Promise<EditInfo> {
  const info = await getEditInfo(app);
  if (!info) throw new Error('nothing is being edited');
  return info;
}
const only = async (app: Page) => {
  const [object] = await getObjects(app);
  if (!object) throw new Error('no object');
  return object;
};
const steps = (app: Page): Promise<ReturnType<CoreSession['steps']>> =>
  app.evaluate(() => (window as unknown as AppWindow).__polyfinch.session.steps());

/** Draws from one place of the page to another; the button stays down. */
async function draw(app: Page, from: Point, to: Point) {
  await app.mouse.move(from.x, from.y);
  await app.mouse.down();
  await app.mouse.move(to.x, to.y, { steps: 6 });
  await settle(app);
}
async function drawAcross(app: Page, from = LEFT, to = RIGHT): Promise<[Point, Point]> {
  // On whole pixels, where WebKit would put them anyway.
  const place = async (at: typeof from) => {
    const { x, y } = await pagePoint(app, at);
    return { x: Math.round(x), y: Math.round(y) };
  };
  const ends: [Point, Point] = [await place(from), await place(to)];
  await draw(app, ...ends);
  return ends;
}
async function letGo(app: Page) {
  await app.mouse.up();
  await settle(app);
}
async function choose(app: Page, id: string, value: string) {
  await chooseFrom(app, `lastOperation.${id}`, value);
  await settle(app);
}

/** How far the selected points of the model lie from a line on the page, in CSS pixels. */
async function distancesFrom(app: Page, [a, b]: [Point, Point]): Promise<number[]> {
  const { transform } = await only(app);
  const places = await app.evaluate(() => {
    const { session } = (window as unknown as AppWindow).__polyfinch;
    return session.withEditBuffers(({ points, markedPoints }) =>
      [...markedPoints].flatMap((marked, index) =>
        marked ? [[...points.slice(3 * index, 3 * index + 3)]] : [],
      ),
    );
  });
  const camera = await getCamera(app);
  const box = await byId(app, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('no view');
  return places.map((place) => {
    const own = place.map((value, axis) => value * (transform.scale[axis] ?? 1)) as Vec3;
    const world = moved(transform.position, rotated(own, transform.rotation), 1);
    const seen = project(camera, box, world);
    if (!seen) throw new Error('behind the viewer');
    const [x, y] = [box.x + seen.x - a.x, box.y + seen.y - a.y];
    const [across, down] = [b.x - a.x, b.y - a.y];
    return Math.abs(x * down - y * across) / Math.hypot(across, down);
  });
}
const expectOnLine = (distances: number[], count: number) => {
  expect(distances).toHaveLength(count);
  expect(Math.max(...distances)).toBeLessThan(0.5);
};

test.describe('cutting with a plane', () => {
  test('a line across the model takes the smaller part off, and the rest is closed', async ({
    app,
  }) => {
    await byId(app, 'mode.edit').click();
    await byId(app, 'tool.bisect').click();
    await expect(byId(app, 'tool.bisect')).toHaveAttribute('aria-pressed', 'true');
    const line = await drawAcross(app);
    // Already cut while the line is being drawn, and the keys that help are named.
    await expect(byId(app, 'viewport.cutLine')).toBeVisible();
    await expect(byId(app, 'viewport.measure')).toHaveText(/^\d+°$/);
    await expect(app.getByRole('contentinfo')).toContainText('tam yatay');
    expectOnLine(await distancesFrom(app, line), 4);
    expect((await only(app)).boundsMin[2]).toBeGreaterThan(0.1);
    await letGo(app);

    await expect(byId(app, 'viewport.cutLine')).toHaveCount(0);
    expect(await edited(app)).toMatchObject({ kind: 'edges', selected: 4, faces: 6, openEdges: 0 });
    expectOnLine(await distancesFrom(app, line), 4);
    // The part with the middle of the cube is the one above.
    expect((await only(app)).boundsMax[2]).toBeCloseTo(1, 5);
    expect((await steps(app)).done.filter((name) => name === 'mesh.bisect')).toHaveLength(1);
    await app.keyboard.press('Control+z');
    expect(await edited(app)).toMatchObject({ kind: 'faces', faces: 6, selected: 0 });
    expect((await only(app)).size).toEqual([1, 1, 1]);
  });

  test('what stays and whether the cut is closed can be changed afterwards', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await viewFrom(app, 'front');
    await app.keyboard.press('p');
    await app.keyboard.press('Shift+U');
    // A little crooked by hand, but level with Ctrl.
    const [from, to] = [await pagePoint(app, [-0.8, 0, 0.75]), await pagePoint(app, [0.8, 0, 0.7])];
    await app.mouse.move(from.x, from.y);
    await app.mouse.down();
    await app.keyboard.down('Control');
    await app.mouse.move(to.x, to.y, { steps: 6 });
    await expect(byId(app, 'viewport.measure')).toHaveText('0°');
    await app.mouse.up();
    await app.keyboard.up('Control');
    await settle(app);
    // Off comes the lid. In the flat view the cut is exactly level.
    const height = (await only(app)).size[2];
    expect(height).toBeGreaterThan(0.74);
    expect(height).toBeLessThan(0.76);
    const cut = await edited(app);
    expect((cut.boundsMax?.[2] ?? 0) - (cut.boundsMin?.[2] ?? 1)).toBeCloseTo(0, 6);
    const { done: before } = await steps(app);

    await choose(app, 'part', 'back');
    expect((await only(app)).size[2]).toBeCloseTo(1 - height, 5);
    await choose(app, 'close', 'no');
    expect(await edited(app)).toMatchObject({ faces: 5, openEdges: 4 });
    await choose(app, 'part', 'both');
    await expect(byId(app, 'lastOperation.close')).toHaveCount(0);
    expect(await edited(app)).toMatchObject({ faces: 10, openEdges: 0, selected: 4 });
    expect((await only(app)).size).toEqual([1, 1, 1]);
    expect((await steps(app)).done).toEqual(before);
  });

  for (const flat of [false, true]) {
    test(`follows the line on a turned and stretched object (flat: ${String(flat)})`, async ({
      app,
    }) => {
      const objects = [(await only(app)).id];
      const pivot: Vec3 = [0, 0, 0.5];
      await execute(app, {
        name: 'object.resize',
        params: { objects, factor: [1.6, 1, 0.7], pivot },
      });
      await execute(app, {
        name: 'object.rotate',
        params: { objects, axis: [0.48, 0.6, 0.64], angle: 0.8, pivot },
      });
      if (flat) await app.keyboard.press('p');
      await byId(app, 'mode.edit').click();
      await byId(app, 'tool.bisect').click();
      const line = await drawAcross(app, [-0.2, 0, -0.6], [0.5, 0, 1.6]);
      await letGo(app);
      const cut = await edited(app);
      expect(cut.openEdges).toBe(0);
      expect(cut.selected).toBeGreaterThanOrEqual(3);
      expectOnLine(await distancesFrom(app, line), cut.selected);
    });
  }

  test('Esc, the right button and a lost window leave nothing behind', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await byId(app, 'tool.bisect').click();
    const before = await steps(app);
    const cancels = [
      () => app.keyboard.press('Escape'),
      () => app.mouse.down({ button: 'right' }),
      () => app.evaluate(() => window.dispatchEvent(new Event('blur'))),
    ];
    for (const cancel of cancels) {
      await drawAcross(app);
      expect((await edited(app)).kind).toBe('edges');
      await cancel();
      await expect(byId(app, 'viewport.cutLine')).toHaveCount(0);
      expect(await edited(app)).toMatchObject({ kind: 'faces', faces: 6, selected: 0 });
      await app.mouse.up();
      await app.mouse.up({ button: 'right' });
      await settle(app);
      expect((await only(app)).size).toEqual([1, 1, 1]);
    }
    expect(await steps(app)).toEqual(before);
  });

  test('only the selected faces are cut, until none is selected', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await byId(app, 'tool.bisect').click();
    const strip = app.getByRole('contentinfo');
    await expect(strip).toContainText('modelin bir yanından öbür yanına');
    const front = await pagePoint(app, [0.1, -0.5, 0.4]);
    // A click selects, as with the other tools.
    await app.mouse.click(front.x, front.y);
    await expect(strip).toContainText('seçili yüzleri keser');
    const line = await drawAcross(app);
    await expect(byId(app, 'viewport.measure')).toContainText('yalnız seçili yüzler');
    await letGo(app);
    // One line across the front, and all of the cube is still there.
    expect(await edited(app)).toMatchObject({ faces: 7, selected: 1, openEdges: 0 });
    expectOnLine(await distancesFrom(app, line), 2);
    await expect(byId(app, 'lastOperation.part')).toHaveAttribute('data-value', 'both');

    await undo(app);
    expect((await edited(app)).selected).toBe(1);
    const beside = await pagePoint(app, [-1.5, -1, 0]);
    await app.mouse.click(beside.x, beside.y);
    await settle(app);
    expect((await edited(app)).selected).toBe(0);
    await drawAcross(app);
    await letGo(app);
    expect((await only(app)).size[2]).toBeLessThan(0.95);
  });

  test('a line beside the model says what to do, and other modes say where to go', async ({
    app,
  }) => {
    await app.keyboard.press('Shift+U');
    await expect(app.getByRole('status')).toContainText('Düzlemle Kes');
    await byId(app, 'notice.switchMode').click();
    await app.keyboard.press('Shift+U');
    const before = await steps(app);
    // Upright: the plane has no ends, so a short line can meet the cube further on.
    await drawAcross(app, [-1.3, -0.5, 0.2], [-1.3, -0.5, 1.1]);
    await letGo(app);
    await expect(app.getByRole('status')).toContainText('Çizgi kesilecek bir yere değmedi');
    expect(await steps(app)).toEqual(before);
    // Back in the other mode the tool makes way for one that works there.
    await app.keyboard.press('Tab');
    await expect(byId(app, 'tool.move')).toHaveAttribute('aria-pressed', 'true');
  });
});

test.describe('making both sides alike', () => {
  /** Pulls the wall on one side out, with real clicks, and leaves it selected. */
  async function pullOut(app: Page, wall: number[]) {
    await byId(app, 'mode.edit').click();
    const { x, y } = await pagePoint(app, wall);
    await app.mouse.click(x, y);
    await execute(app, { name: 'mesh.extrude', params: { distance: 0.5 } });
  }

  test('the side that was worked on stays, and the mirror works afterwards', async ({ app }) => {
    await viewFrom(app, 'left');
    await pullOut(app, [-0.5, 0.1, 0.4]);
    expect((await only(app)).size[0]).toBeCloseTo(1.5, 5);
    await byId(app, 'tool.symmetrize').click();
    await settle(app);
    const object = await only(app);
    expect([object.boundsMin[0], object.boundsMax[0]]).toEqual([
      expect.closeTo(-1, 5),
      expect.closeTo(1, 5),
    ]);
    await expect(byId(app, 'lastOperation.side')).toHaveAttribute('data-value', 'left');
    // The new side is selected.
    expect((await edited(app)).middle?.[0]).toBeGreaterThan(0.2);
    await byId(app, 'tool.mirrorEditing').click();
    await expect(byId(app, 'tool.mirrorEditing')).toHaveAttribute('aria-pressed', 'true');
  });

  test('axis and side can be changed afterwards, in one step', async ({ app }) => {
    await pullOut(app, [0.5, 0.1, 0.4]);
    await app.keyboard.press('Shift+X');
    await settle(app);
    expect((await only(app)).size[0]).toBeCloseTo(2, 5);
    const before = await steps(app);

    await choose(app, 'side', 'left');
    expect((await only(app)).size[0]).toBeCloseTo(1, 5);
    await expect(byId(app, 'lastOperation.side')).toHaveAttribute('data-value', 'left');
    await choose(app, 'side', 'right');
    // Front and back are alike already, which is no reason to forget what was there.
    await choose(app, 'sides', 'z');
    await byId(app, 'lastOperation.side').click();
    await expect(app.getByRole('menuitemradio')).toHaveText(['Üst', 'Alt']);
    await app.keyboard.press('Escape');
    expect(await steps(app)).toEqual(before);
    await undo(app);
    expect((await only(app)).size[0]).toBeCloseTo(1.5, 5);
  });

  test('what is alike already is left alone', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    // The cube only gets a line of edges in the middle.
    await byId(app, 'tool.symmetrize').click();
    await settle(app);
    expect((await only(app)).size).toEqual([1, 1, 1]);
    expect(await edited(app)).toMatchObject({ faces: 10, openEdges: 0 });
    const before = await steps(app);
    await byId(app, 'tool.symmetrize').click();
    await expect(app.getByRole('status')).toContainText('zaten istediğin gibi');
    expect(await steps(app)).toEqual(before);
  });
});
