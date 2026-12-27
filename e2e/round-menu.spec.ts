import type { Page } from '@playwright/test';
import type { ElementKind } from '../src/session';
import { byId, execute, getCamera, getEditInfo, getObjects, pagePoint, settle } from './app';
import { expect, test } from './test';

/** The starting cube: 1 m, standing on the ground in the middle. */
const ON_CUBE = [0.1, -0.5, 0.6];
const ON_TOP = [0.3, 0.3, 1];
/** Far enough to the left that no entry of a menu there covers the top of the cube. */
const BESIDE = [-1.6, -0.5, 0.2];

const menu = (app: Page) => byId(app, 'roundMenu');
/** The menu itself has no size of its own: its entries stand around a point. */
const ring = (app: Page) => app.locator('.round-ring');
const entry = (app: Page, tool: string) => byId(app, `roundMenu.${tool}`);
const entries = (app: Page) =>
  menu(app)
    .locator('[data-direction]')
    .evaluateAll((all) =>
      all.map((it) => it.getAttribute('data-tutorial-id')?.replace('roundMenu.', '')),
    );
const selected = async (app: Page) =>
  (await getObjects(app)).filter((object) => object.selected).map(({ id }) => id);

async function rightClick(app: Page, at: number[]) {
  const { x, y } = await pagePoint(app, at);
  await app.mouse.click(x, y, { button: 'right' });
}

/** Presses, moves and lets go at once, long before the menu would come up. */
async function stroke(app: Page, at: number[], dx: number, dy: number) {
  const { x, y } = await pagePoint(app, at);
  await app.mouse.move(x, y);
  await app.mouse.down({ button: 'right' });
  await app.mouse.move(x + dx, y + dy);
  await app.mouse.up({ button: 'right' });
  await settle(app);
}

async function selectCube(app: Page) {
  const objects = (await getObjects(app)).map(({ id }) => id);
  await execute(app, { name: 'selection.set', params: { objects } });
}

async function startEditing(app: Page, kind: ElementKind, all = false) {
  const [object] = await getObjects(app);
  await execute(app, { name: 'edit.start', params: { object: object?.id ?? 0, kind } });
  if (all) await execute(app, { name: 'edit.selectBy', params: { by: 'all' } });
}

test.describe('in advanced mode', () => {
  test.use({ settings: { level: 'advanced' } });

  test('a right click selects what is there and offers what fits', async ({ app }) => {
    await execute(app, { name: 'selection.set', params: { objects: [] } });
    await rightClick(app, BESIDE);
    await expect(ring(app)).toBeVisible();
    expect(await entries(app)).toEqual([
      ...['showAll', 'addSphere', 'addCube', 'addCylinder'],
      ...['selectAll', 'editMode', 'paste'],
    ]);
    expect(await selected(app)).toEqual([]);

    // Elsewhere: the first one closes, another one opens there.
    await rightClick(app, ON_TOP);
    await expect(entry(app, 'duplicate')).toBeVisible();
    await expect(menu(app)).toHaveCount(1);
    expect(await selected(app)).toHaveLength(1);

    await entry(app, 'duplicate').click();
    await expect(menu(app)).toHaveCount(0);
    expect(await getObjects(app)).toHaveLength(2);
  });

  test('several selected objects stay selected; beside them nothing changes', async ({ app }) => {
    await execute(app, {
      name: 'object.add',
      params: { shape: { kind: 'cube', size: 1 }, position: [3, 0, 0] },
    });
    const both = (await getObjects(app)).map(({ id }) => id);
    await execute(app, { name: 'selection.set', params: { objects: both } });
    await rightClick(app, ON_CUBE);
    expect(await selected(app)).toEqual(both);
    await app.keyboard.press('Escape');
    await expect(menu(app)).toHaveCount(0);
    await rightClick(app, BESIDE);
    await expect(entry(app, 'addCube')).toBeVisible();
    expect(await selected(app)).toEqual(both);
  });

  test('a stroke runs an entry without the menu, and its direction decides', async ({ app }) => {
    await execute(app, { name: 'selection.set', params: { objects: [] } });
    await stroke(app, ON_CUBE, 90, 5);
    await expect(menu(app)).toHaveCount(0);
    expect(await getObjects(app)).toHaveLength(2);

    await stroke(app, ON_CUBE, 5, 90);
    expect(await getObjects(app)).toHaveLength(1);
    await app.keyboard.press('Control+z');
    expect(await getObjects(app)).toHaveLength(2);

    // Nothing stands there, so the menu shows what there is.
    await stroke(app, BESIDE, 0, 60);
    await expect(entry(app, 'addCube')).toBeVisible();
    expect(await getObjects(app)).toHaveLength(2);
    await app.keyboard.press('Escape');

    // Shorter than a stroke: a shaky click.
    await stroke(app, BESIDE, 8, 6);
    await expect(ring(app)).toBeVisible();
    expect(await getObjects(app)).toHaveLength(2);
  });

  test('held down it shows the menu, and lets go on an entry', async ({ app }) => {
    const { x, y } = await pagePoint(app, ON_CUBE);
    await app.mouse.move(x, y);
    await app.mouse.down({ button: 'right' });
    await expect(ring(app)).toBeVisible();
    // In between the entries the direction counts ...
    await app.mouse.move(x - 30, y);
    await expect(entry(app, 'editMode')).toHaveAttribute('data-highlighted', '');
    // ... and on an entry it is that one: seen from the middle, its far end lies almost sideways.
    const box = await entry(app, 'hide').boundingBox();
    if (!box) throw new Error('no entry');
    await app.mouse.move(box.x + box.width - 4, box.y + 4, { steps: 4 });
    await expect(entry(app, 'hide')).toHaveAttribute('data-highlighted', '');
    await expect(app.locator('.round-caption')).toContainText('Gizle');
    // Back in the middle there is nothing to run.
    await app.mouse.move(x + 3, y);
    await expect(menu(app).locator('[data-highlighted]')).toHaveCount(0);
    await app.mouse.move(box.x + 10, box.y + 20);
    await app.mouse.up({ button: 'right' });
    await expect(menu(app)).toHaveCount(0);
    expect((await getObjects(app)).map(({ visible }) => visible)).toEqual([false]);
  });

  test('Esc, another button and losing the window end it without a trace', async ({ app }) => {
    await selectCube(app);
    const { x, y } = await pagePoint(app, ON_CUBE);
    const before = await getObjects(app);
    for (const cancel of [
      () => app.keyboard.press('Escape'),
      () => app.mouse.down(),
      () => app.evaluate(() => window.dispatchEvent(new Event('blur'))),
    ]) {
      await app.mouse.move(x, y);
      await app.mouse.down({ button: 'right' });
      await expect(ring(app)).toBeVisible();
      await app.mouse.move(x + 90, y);
      // The keys belong to the menu as well: this one would delete the object.
      await app.keyboard.press('Delete');
      await cancel();
      await expect(menu(app)).toHaveCount(0);
      await app.mouse.up();
      await app.mouse.up({ button: 'right' });
      await settle(app);
      await expect(menu(app)).toHaveCount(0);
      expect(await getObjects(app)).toEqual(before);
    }
  });

  test('a right click that ends a drag opens nothing', async ({ app }) => {
    await selectCube(app);
    const before = await getObjects(app);
    const camera = await getCamera(app);
    const box = app.locator('.selection-box');
    // A box beside the cube, then the cube itself with the move tool.
    for (const [from, isBox] of [
      [BESIDE, true],
      [ON_CUBE, false],
    ] as const) {
      const { x, y } = await pagePoint(app, [...from]);
      await app.mouse.move(x, y);
      await app.mouse.down();
      await app.mouse.move(x - 40, y - 60, { steps: 4 });
      if (isBox) await expect(box).toBeVisible();
      else await expect(byId(app, 'viewport.measure')).toBeVisible();
      await app.mouse.down({ button: 'right' });
      // Longer than it takes to hold the menu open.
      await app.waitForTimeout(350);
      await app.mouse.up();
      await app.mouse.move(x - 90, y - 60, { steps: 4 });
      await app.mouse.up({ button: 'right' });
      await settle(app);
      await expect(menu(app)).toHaveCount(0);
      expect(await getObjects(app)).toEqual(before);
    }

    // Turning the view goes on, whatever the other button does.
    const { x, y } = await pagePoint(app, BESIDE);
    await app.mouse.move(x, y);
    await app.mouse.down({ button: 'middle' });
    await app.mouse.move(x + 40, y, { steps: 4 });
    const turned = await getCamera(app);
    expect(turned.yaw).not.toBeCloseTo(camera.yaw, 2);
    await app.mouse.down({ button: 'right' });
    await app.mouse.move(x + 80, y, { steps: 4 });
    await app.mouse.up({ button: 'right' });
    expect((await getCamera(app)).yaw).not.toBeCloseTo(turned.yaw, 2);
    await app.mouse.up({ button: 'middle' });
    await expect(menu(app)).toHaveCount(0);
  });

  test('while editing it is about the parts', async ({ app }) => {
    await startEditing(app, 'faces');
    await rightClick(app, BESIDE);
    expect(await entries(app)).toEqual([
      ...['focus', 'editPoints', 'editEdges', 'editFaces'],
      ...['selectAll', 'editMode'],
    ]);
    await entry(app, 'editEdges').click();
    expect(await getEditInfo(app)).toMatchObject({ kind: 'edges', selected: 0 });
    await app.keyboard.press('3');

    await rightClick(app, ON_CUBE);
    expect(await getEditInfo(app)).toMatchObject({ kind: 'faces', selected: 1 });
    await expect(entry(app, 'extrude')).toBeVisible();
    await entry(app, 'subdivide').click();
    expect(await getEditInfo(app)).toMatchObject({ faces: 9, selected: 4 });

    // Beside it, what is selected stays selected and the menu is about that.
    await rightClick(app, BESIDE);
    await expect(entry(app, 'inset')).toBeVisible();
    await entry(app, 'inset').click();
    await expect(byId(app, 'tool.inset')).toHaveAttribute('aria-pressed', 'true');
    // The tool that is on stands out.
    await rightClick(app, ON_CUBE);
    await expect(entry(app, 'inset')).toHaveAttribute('data-on', 'true');
    await entry(app, 'editMode').click();
    expect(await getEditInfo(app)).toBeNull();
  });

  test('opens with the keyboard, and the arrow keys go where they point', async ({ app }) => {
    await selectCube(app);
    await byId(app, 'tool.rotate').focus();
    await app.keyboard.press('Shift+F10');
    await expect(app.getByRole('menu', { name: 'Sağ Tık Menüsü' })).toHaveCount(1);
    await expect(app.getByRole('menuitem', { name: 'Seçiliye Odaklan' })).toBeFocused();
    await expect(entry(app, 'focus')).toHaveAccessibleDescription(/ekranı doldurur/);
    // All of them, one after the other.
    const visited = new Set<string | null>();
    for (let presses = 0; presses < 8; presses += 1) {
      visited.add(await menu(app).locator(':focus').getAttribute('data-tutorial-id'));
      await app.keyboard.press('ArrowDown');
    }
    expect(visited.size).toBe(8);

    await app.keyboard.press('ArrowRight');
    await app.keyboard.press('ArrowUp');
    await app.keyboard.press('ArrowUp');
    await expect(menu(app).locator(':focus')).toHaveCount(1);
    await app.keyboard.press('Escape');
    await expect(menu(app)).toHaveCount(0);
    await expect(byId(app, 'tool.rotate')).toBeFocused();

    // The other key. Without the pointer on the view it opens in its middle.
    await app.keyboard.press('ContextMenu');
    await app.keyboard.press('ArrowRight');
    await expect(entry(app, 'dropToGround')).toBeFocused();
    await app.keyboard.press('ArrowDown');
    await expect(entry(app, 'duplicate')).toBeFocused();
    await app.keyboard.press('Enter');
    await expect(menu(app)).toHaveCount(0);
    expect(await getObjects(app)).toHaveLength(2);
  });

  test('with the keyboard it is about the selection, at the place of the pointer', async ({
    app,
  }) => {
    await execute(app, { name: 'selection.set', params: { objects: [] } });
    const place = await pagePoint(app, ON_CUBE);
    // WebKit knows only whole pixels.
    const [x, y] = [Math.round(place.x), Math.round(place.y)];
    await app.mouse.move(x, y);
    await app.keyboard.press('Shift+F10');
    await expect(entry(app, 'addCube')).toBeVisible();
    expect(await selected(app)).toEqual([]);
    const box = await ring(app).boundingBox();
    expect((box?.x ?? 0) + (box?.width ?? 0) / 2).toBeCloseTo(x, 0);
    expect((box?.y ?? 0) + (box?.height ?? 0) / 2).toBeCloseTo(y, 0);
  });

  test('stands in its place at once, with reduced motion as well', async ({ app }) => {
    // The tests run with it. Any transition of the menu would begin in the corner of the window.
    const [seen, wanted] = await app.evaluate(async () => {
      const middleOf = (selector: string) => {
        const box = document.querySelector(selector)?.getBoundingClientRect() ?? new DOMRect();
        return [box.x + box.width / 2, box.y + box.height / 2].map(Math.round);
      };
      const key = { code: 'F10', key: 'F10', shiftKey: true, bubbles: true, cancelable: true };
      document.body.dispatchEvent(new KeyboardEvent('keydown', key));
      // Everything that was started by the key itself is done then; a frame need not be over.
      await new Promise((resolve) => setTimeout(resolve));
      return [middleOf('.round-ring'), middleOf('[data-tutorial-id="viewport.canvas"]')];
    });
    expect(seen).toEqual(wanted);
  });

  test('refuses like every other button', async ({ app }) => {
    await byId(app, 'tool.addCube').click();
    await execute(app, { name: 'selection.set', params: { objects: [] } });
    await rightClick(app, BESIDE);
    await entry(app, 'editMode').click();
    expect(await getEditInfo(app)).toBeNull();
    await expect(app.getByRole('status')).toContainText('tek bir nesne seç');
  });

  test('leaves the focus to an entry that needs it', async ({ app }) => {
    await rightClick(app, ON_CUBE);
    await entry(app, 'rename').click();
    await expect(menu(app)).toHaveCount(0);
    await expect(app.locator('input:focus')).toHaveCount(1);
    await app.keyboard.type('Kutu');
    await app.keyboard.press('Enter');
    expect((await getObjects(app))[0]?.name.custom).toBe('Kutu');
  });

  test('can be found without a right button', async ({ app }) => {
    await selectCube(app);
    await byId(app, 'menu.help').click();
    await byId(app, 'menuItem.roundMenu').click();
    await expect(entry(app, 'duplicate')).toBeVisible();
    await app.keyboard.press('Escape');
    await app.keyboard.press('Space');
    await app.keyboard.type('sağ tık');
    await app.keyboard.press('Enter');
    await expect(entry(app, 'duplicate')).toBeVisible();
  });
});

test.describe('in basic mode', () => {
  test('a click opens the menu, but a drag runs nothing', async ({ app }) => {
    await rightClick(app, ON_CUBE);
    await expect(entry(app, 'duplicate')).toBeVisible();
    // Clicking elsewhere closes it, and does there what it always does.
    const { x, y } = await pagePoint(app, BESIDE);
    await app.mouse.click(x, y);
    await expect(menu(app)).toHaveCount(0);

    const before = await getObjects(app);
    await stroke(app, ON_CUBE, 90, 5);
    await stroke(app, ON_CUBE, 5, 90);
    await expect(menu(app)).toHaveCount(0);
    expect(await getObjects(app)).toEqual(before);
  });
});

for (const [language, theme] of [
  ['tr', 'dark'],
  ['en', 'light'],
] as const) {
  test.describe(`${language}, ${theme}`, () => {
    test.use({ settings: { level: 'advanced', language, theme } });

    test('it stays inside the window and its entries apart', async ({ app }) => {
      const check = async (what: string) => {
        // Every time: while editing, the tools take more room from the view.
        const canvas = await byId(app, 'viewport.canvas').boundingBox();
        if (!canvas) throw new Error('no 3D view');
        const { x: left, y: top, width, height } = canvas;
        const places = [
          // Below the buttons that lie on the view in its corners.
          [left + 3, top + height / 2],
          // The corners of the view are round: closer to them there is nothing to click on.
          [left + width - 6, top + height - 6],
          [left + 3, top + height - 120],
          [left + width / 2, top + 3],
          [left + width / 2, top + height - 3],
          // On the cube, which selects something: last, so that the others are beside everything.
          [left + width / 2, top + height / 2],
        ] as const;
        for (const [x, y] of places) {
          await app.mouse.click(x, y, { button: 'right' });
          await expect(ring(app)).toBeVisible();
          const boxes = await menu(app)
            .locator('[data-direction]')
            .evaluateAll((all) =>
              all.map((it) => {
                const { left, top, right, bottom } = it.getBoundingClientRect();
                const isWhole = it.scrollWidth <= it.clientWidth;
                return { name: it.textContent, left, top, right, bottom, isWhole };
              }),
            );
          expect(boxes.length, what).toBeGreaterThan(5);
          for (const box of boxes) {
            expect(box.left, `${what}: ${box.name}`).toBeGreaterThanOrEqual(8);
            expect(box.top, `${what}: ${box.name}`).toBeGreaterThanOrEqual(8);
            expect(box.right, `${what}: ${box.name}`).toBeLessThanOrEqual(1272);
            expect(box.bottom, `${what}: ${box.name}`).toBeLessThanOrEqual(712);
            expect(box.isWhole, `${what}: ${box.name}`).toBe(true);
            for (const other of boxes) {
              const isApart =
                other === box ||
                other.left >= box.right ||
                other.right <= box.left ||
                other.top >= box.bottom ||
                other.bottom <= box.top;
              expect(isApart, `${what}: ${box.name} / ${other.name}`).toBe(true);
            }
          }
          await app.keyboard.press('Escape');
        }
      };
      await check('space and object');
      await startEditing(app, 'faces');
      await check('editing');
      for (const kind of ['points', 'edges', 'faces'] as const) {
        await execute(app, { name: 'edit.selectKind', params: { kind } });
        await execute(app, { name: 'edit.selectBy', params: { by: 'all' } });
        await check(kind);
      }
    });
  });
}
