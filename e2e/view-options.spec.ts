import type { Page } from '@playwright/test';
import type { Falloff } from '../src/session/types.ts';
import { metresPerPixel, project } from '../src/viewport/camera.ts';
import {
  byId,
  colorDistance,
  execute,
  getCamera,
  getObjects,
  pagePoint,
  setCamera,
  settle,
  undo,
  viewColors,
  waitForApp,
  type AppWindow,
  type Color,
  type Point,
} from './app';
import { expect, test } from './test';

type Vec3 = [number, number, number];

const option = (app: Page, name: string) => byId(app, `viewSettings.${name}`);
const popover = (app: Page, name: 'view' | 'soft') => byId(app, `popover.${name}`);

/** The colours of the view at places in the world; nothing may stand in front of them. */
async function colorsAt(app: Page, places: Vec3[]): Promise<Color[]> {
  await settle(app);
  const box = await byId(app, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('no view');
  const at: Point[] = [];
  for (const place of places) {
    const { x, y } = await pagePoint(app, place);
    at.push({ x: (x - box.x) / box.width, y: (y - box.y) / box.height });
  }
  return viewColors(app, at);
}

/** Changes something in the settings of the view and closes them again. */
async function choose(app: Page, name: string, isOn: boolean) {
  await byId(app, 'tool.viewSettings').click();
  await option(app, name).setChecked(isOn);
  await app.keyboard.press('Escape');
}

async function reload(app: Page) {
  await app.reload();
  await waitForApp(app);
}

test.describe('the settings of the view', () => {
  test.use({ settings: { level: 'advanced' } });

  test('the grid and the axes can be left out, each by itself, and stay away', async ({ app }) => {
    // On the X axis; on a line of the grid; in the middle of a square.
    const places: Vec3[] = [
      [1.3, 0, 0],
      [0.5, -2, 0],
      [0.5, -1.5, 0],
    ];
    const seen = async () => {
      const [axis, line, empty] = await colorsAt(app, places);
      if (!axis || !line || !empty) throw new Error('missing colours');
      return { axis: colorDistance(axis, empty), line: colorDistance(line, empty) };
    };
    const both = await seen();
    expect(both.axis).toBeGreaterThan(40);
    expect(both.line).toBeGreaterThan(3);

    await choose(app, 'axes', false);
    const onlyGrid = await seen();
    expect(onlyGrid.axis).toBeLessThan(both.axis / 2);
    expect(onlyGrid.line).toBeCloseTo(both.line, 0);

    await choose(app, 'grid', false);
    expect(await seen()).toEqual({ axis: expect.closeTo(0, 0), line: expect.closeTo(0, 0) });
    await expect(byId(app, 'viewport.gridScale')).toHaveCount(0);

    await choose(app, 'axes', true);
    const onlyAxes = await seen();
    expect(onlyAxes.axis).toBeGreaterThan(40);
    expect(onlyAxes.line).toBeLessThan(1);

    await reload(app);
    expect((await seen()).line).toBeLessThan(1);
    await app.keyboard.press('F7');
    await expect(option(app, 'grid')).not.toBeChecked();
    await expect(option(app, 'axes')).toBeChecked();
  });

  test('works with the keyboard alone and says what it is', async ({ app }) => {
    const button = byId(app, 'tool.viewSettings');
    await expect(button).toHaveAttribute('aria-haspopup', 'dialog');
    await expect(button).toHaveAttribute('aria-expanded', 'false');
    await app.keyboard.press('F7');
    await expect(button).toHaveAttribute('aria-expanded', 'true');
    const dialog = app.getByRole('dialog', { name: 'Görünüm Ayarları' });
    await expect(dialog).toBeFocused();
    await app.keyboard.press('Tab');
    await expect(option(app, 'grid')).toBeFocused();
    await app.keyboard.press('Space');
    await expect(app.getByRole('checkbox', { name: 'Izgara' })).not.toBeChecked();
    // Keys that belong to tools do nothing in here.
    await app.keyboard.press('Delete');
    expect(await getObjects(app)).toHaveLength(1);
    await app.keyboard.press('Escape');
    await expect(dialog).toHaveCount(0);

    // The same key closes it again, and nothing keeps the focus that had none before.
    await app.keyboard.press('F7');
    await expect(dialog).toBeVisible();
    await app.keyboard.press('F7');
    await expect(dialog).toHaveCount(0);
    await expect(app.locator('body')).toBeFocused();

    // Opened with the button, it gives the focus back.
    await button.focus();
    await app.keyboard.press('Enter');
    await expect(dialog).toBeFocused();
    await app.keyboard.press('Escape');
    await expect(button).toBeFocused();
    // Tab goes around inside of it.
    await app.keyboard.press('Enter');
    for (let step = 0; step < 5; step += 1) await app.keyboard.press('Tab');
    await expect(option(app, 'grid')).toBeFocused();
  });

  test('a click beside it closes it and still does what it is for', async ({ app }) => {
    await byId(app, 'tool.viewSettings').click();
    await expect(popover(app, 'view')).toBeVisible();
    const { x, y } = await pagePoint(app, [0.5, 0, 0.5]);
    await app.mouse.click(x, y);
    await expect(popover(app, 'view')).toHaveCount(0);
    expect((await getObjects(app))[0]?.selected).toBe(true);
    // The button itself opens and closes, too.
    await byId(app, 'tool.viewSettings').click();
    await expect(popover(app, 'view')).toBeVisible();
    await byId(app, 'tool.viewSettings').click();
    await expect(popover(app, 'view')).toHaveCount(0);
  });

  test('the statistics count the scene, the selection and its parts', async ({ app }) => {
    const row = async (name: string) =>
      (await byId(app, `statistics.${name}`).locator('td').allInnerTexts()).join(' ');
    const all = async () =>
      Promise.all(['objects', 'points', 'edges', 'faces', 'triangles'].map(row));
    await expect(byId(app, 'viewport.statistics')).toHaveCount(0);
    await app.keyboard.press('F7');
    await option(app, 'statistics').check();
    await app.keyboard.press('Escape');
    expect(await all()).toEqual(['0 1', '0 8', '0 12', '0 6', '0 12']);

    const shape = { kind: 'plane', size: 1, segments: 100 } as const;
    await execute(app, { name: 'object.add', params: { shape, position: [3, 0, 0] } });
    expect(await all()).toEqual([
      ...['1 2', '10.201 10.209', '20.200 20.212', '10.000 10.006', '20.000 20.012'],
    ]);
    await undo(app);
    expect(await all()).toEqual(['0 1', '0 8', '0 12', '0 6', '0 12']);

    await byId(app, 'mode.edit').click();
    const elements = { faces: [1] };
    await execute(app, { name: 'edit.select', params: { elements, how: 'replace' } });
    expect(await all()).toEqual(['1 1', '4 8', '4 12', '1 6', '2 12']);
    await execute(app, { name: 'mesh.extrude', params: { distance: 0.5 } });
    expect(await all()).toEqual(['1 1', '4 12', '4 20', '1 10', '2 20']);
  });

  test('lines show where faces look, also on a turned and stretched object', async ({ app }) => {
    const [cube] = await getObjects(app);
    await execute(app, { name: 'object.delete', params: { objects: [cube?.id ?? 0] } });
    const shape = { kind: 'icosphere', radius: 0.5, subdivisions: 2 } as const;
    await execute(app, { name: 'object.add', params: { shape, position: [0, 0, 0] } });
    const [ball] = await getObjects(app);
    const [half, part] = [Math.sin(0.35), Math.sin(0.35) / Math.sqrt(3)];
    const transform = {
      position: [0.2, 0.1, 0.9] as Vec3,
      rotation: [part, part, part, Math.sqrt(1 - half * half)] as [number, number, number, number],
      scale: [3, 1.2, 1.6] as Vec3,
    };
    const object = ball?.id ?? 0;
    await execute(app, { name: 'object.setTransform', params: { object, transform } });
    await byId(app, 'tool.select').click();
    await setCamera(app, { ...(await getCamera(app)), target: [0.2, 0.1, 0.9], distance: 7 });

    const tips = await expectedLines(app, transform);
    expect(tips.length).toBeGreaterThan(8);
    const places = tips.map(({ at }) => at);
    const before = await colorsAt(app, places);
    await app.keyboard.press('F7');
    await option(app, 'directions').check();
    await app.keyboard.press('Escape');
    const after = await colorsAt(app, places);
    const changes = places.map((_, at) => colorDistance(before[at]!, after[at]!));
    // Nothing else moves, so even a thin line in a small square of pixels is certain.
    expect(Math.min(...changes), changes.map(Math.round).join()).toBeGreaterThan(12);

    // Only what is selected has them, and in the editing mode the edited object.
    await execute(app, { name: 'selection.set', params: { objects: [] } });
    const without = await colorsAt(app, places);
    await execute(app, { name: 'selection.set', params: { objects: [object] } });
    const again = await colorsAt(app, places);
    const isLine = places.map((_, at) => colorDistance(without[at]!, again[at]!) > 12);
    expect(isLine).not.toContain(false);
  });

  test('who has changed the view finds the way back in the simple mode', async ({ app }) => {
    const button = byId(app, 'tool.viewSettings');
    await byId(app, 'level.switch').click();
    await expect(button).toHaveCount(0);
    await app.keyboard.press('F7');
    await expect(popover(app, 'view')).toHaveCount(0);

    // Whoever asks for it by name gets it all the same.
    await app.keyboard.press('Space');
    await byId(app, 'commands.query').fill('görünüm ayar');
    await app.keyboard.press('Enter');
    await expect(popover(app, 'view')).toBeVisible();
    await option(app, 'grid').uncheck();
    await app.keyboard.press('Escape');
    await expect(button).toBeVisible();
    await button.click();
    await option(app, 'grid').check();
    await app.keyboard.press('Escape');
    await expect(button).toHaveCount(0);
  });
});

/**
 * Where the lines of the faces must be that look towards the viewer: a place shortly before the
 * end of each. Calculated here in another way than in the shader: a face stays at right angles to
 * its direction when that is stretched the other way around.
 */
async function expectedLines(
  app: Page,
  { position, rotation, scale }: { position: Vec3; rotation: number[]; scale: Vec3 },
): Promise<{ at: Vec3 }[]> {
  const camera = await getCamera(app);
  const size = await byId(app, 'viewport.canvas').boundingBox();
  if (!size) throw new Error('no view');
  const { middles, areas } = await app.evaluate(() => {
    const { session } = (window as unknown as AppWindow).__polyfinch;
    const [object] = session.objects();
    return session.withFaceDirections(object?.meshId ?? 0, (found) => ({
      middles: [...found.middles],
      areas: [...found.areas],
    }));
  });
  const [x = 0, y = 0, z = 0, w = 1] = rotation;
  const turn = ([a, b, c]: Vec3): Vec3 => {
    const [p, q, r] = [2 * (y * c - z * b), 2 * (z * a - x * c), 2 * (x * b - y * a)];
    return [a + w * p + y * r - z * q, b + w * q + z * p - x * r, c + w * r + x * q - y * p];
  };
  const volume = scale[0] * scale[1] * scale[2];
  const three = (list: number[], face: number) => list.slice(3 * face, 3 * face + 3) as Vec3;
  const each = (vector: Vec3, change: (value: number, axis: 0 | 1 | 2) => number) =>
    vector.map((value, axis) => change(value, axis as 0 | 1 | 2)) as Vec3;

  return Array.from({ length: middles.length / 3 }, (_, face) => face).flatMap((face) => {
    const middle = each(
      turn(each(three(middles, face), (value, axis) => value * scale[axis])),
      (value, axis) => value + position[axis],
    );
    const area = turn(each(three(areas, face), (value, axis) => (value * volume) / scale[axis]));
    const squareMetres = Math.hypot(...area);
    const start = project(camera, size, middle);
    if (!start) return [];
    const length = Math.min(22 * metresPerPixel(start.depth, size), 0.6 * Math.sqrt(squareMetres));
    const along = (share: number) =>
      each(middle, (value, axis) => value + ((area[axis] ?? 0) / squareMetres) * length * share);
    const end = project(camera, size, along(1));
    // Turned away, or seen from so far above that the line is only a dot.
    if (!end || end.depth > start.depth) return [];
    if (Math.hypot(end.x - start.x, end.y - start.y) < 14) return [];
    return [{ at: along(0.8) }];
  });
}

test.describe('the switches above the view', () => {
  for (const language of ['tr', 'en'] as const) {
    test.describe(language, () => {
      test.use({ settings: { level: 'advanced', language } });

      test('fit into one row in the smallest window, whatever is on', async ({ app }) => {
        const views = ['wireframe', 'xray', 'material', 'viewSettings'];
        const switches = ['snap', 'soft', 'mirrorEditing', ...views];
        const rows = async (ids: string[]) => {
          const boxes = await Promise.all(ids.map((id) => byId(app, `tool.${id}`).boundingBox()));
          return new Set(boxes.map((box) => box?.y)).size;
        };
        await byId(app, 'tool.snap').click();
        const whole = switches.filter((id) => id !== 'soft' && id !== 'mirrorEditing');
        expect(await rows(whole)).toBe(1);
        // Their choices and the axes share the row below, and need no third one.
        const button = await byId(app, 'tool.viewSettings').boundingBox();
        for (const id of ['snapTo.face', 'frame.axes']) {
          const box = await byId(app, id).boundingBox();
          expect(box?.y ?? 999, id).toBeLessThan((button?.y ?? 0) + 80);
        }

        await byId(app, 'mode.edit').click();
        expect(await rows(switches)).toBe(1);
        await byId(app, 'tool.soft').click();
        expect(await rows(switches)).toBe(1);
        // What belongs to them stands in one row below, not in two.
        const cube = await byId(app, 'view.top').boundingBox();
        for (const id of ['snapTo.face', 'soft.settings', 'soft.reach']) {
          const box = await byId(app, id).boundingBox();
          expect(box?.y ?? 999, id).toBeLessThan((button?.y ?? 0) + 80);
          expect((box?.x ?? 999) + (box?.width ?? 0), id).toBeLessThan(cube?.x ?? 0);
        }
        for (const [opener, name] of [
          ['tool.viewSettings', 'view'],
          ['soft.settings', 'soft'],
        ] as const) {
          await byId(app, opener).click();
          const [view, box] = await Promise.all([
            byId(app, 'viewport.canvas').boundingBox(),
            popover(app, name).boundingBox(),
          ]);
          if (!view || !box) throw new Error(`${name} is not there`);
          expect(box.x).toBeGreaterThanOrEqual(view.x);
          expect(box.x + box.width).toBeLessThanOrEqual(view.x + view.width);
          expect(box.y + box.height).toBeLessThanOrEqual(view.y + view.height);
          await app.keyboard.press('Escape');
        }
      });
    });
  }
});

test.describe('the settings of a soft selection', () => {
  test.use({ settings: { level: 'advanced' } });

  /** Two sheets beside each other in one object; the left one has its middle at -1. */
  async function twoSheets(app: Page) {
    const [cube] = await getObjects(app);
    await execute(app, { name: 'object.delete', params: { objects: [cube?.id ?? 0] } });
    const shape = { kind: 'plane', size: 2, segments: 20 } as const;
    for (const x of [-1.05, 1.05]) {
      await execute(app, { name: 'object.add', params: { shape, position: [x, 0, 0] } });
    }
    const objects = (await getObjects(app)).map(({ id }) => id);
    const [into = 0] = objects;
    await execute(app, { name: 'object.join', params: { objects, into } });
    await byId(app, 'mode.edit').click();
    await byId(app, 'tool.move').click();
    const elements = { points: [await edge(app)] };
    await execute(app, { name: 'edit.select', params: { elements, how: 'replace' } });
  }
  /** The point in the middle of the right rim of the left sheet. */
  const edge = (app: Page) =>
    app.evaluate(() => {
      const { session } = (window as unknown as AppWindow).__polyfinch;
      const [object] = session.objects();
      return session.withEditBuffers(({ points }) => {
        const [x = 0] = object?.transform.position ?? [];
        const [stretch = 1] = object?.transform.scale ?? [];
        for (let point = 0; point < points.length / 3; point += 1) {
          const [a = 0, b = 0] = points.slice(3 * point, 3 * point + 2);
          if (Math.abs(x + a * stretch + 0.05) < 0.01 && Math.abs(b) < 0.01) return point;
        }
        throw new Error('no such point');
      });
    });
  /** How high the points on the line y = 0 are, by their distance from the chosen one. */
  const heights = (app: Page) =>
    app.evaluate(() => {
      const { session } = (window as unknown as AppWindow).__polyfinch;
      const [object] = session.objects();
      return session.withEditBuffers(({ points }) => {
        const [x = 0] = object?.transform.position ?? [];
        const found: Record<number, number> = {};
        for (let point = 0; point < points.length / 3; point += 1) {
          const [a = 0, b = 0, c = 0] = points.slice(3 * point, 3 * point + 3);
          const away = Math.round(10 * (x + a + 0.05)) / 10;
          if (Math.abs(b) < 0.01) found[away] = c;
        }
        return found;
      });
    });
  async function pullUp(app: Page) {
    const from = await pagePoint(app, [-0.05, 0, 0]);
    const to = await pagePoint(app, [-0.05, 0, 0.3]);
    await app.mouse.move(from.x, from.y);
    await app.mouse.down();
    await app.mouse.move(to.x, to.y, { steps: 5 });
    await app.keyboard.press('z');
    await app.keyboard.type('1');
    await app.keyboard.press('Enter');
    await app.mouse.up();
    await settle(app);
  }

  test('dragging follows the curve, and leaves out separate parts', async ({ app }) => {
    await twoSheets(app);
    await byId(app, 'tool.soft').click();
    await byId(app, 'soft.reach').fill('1 m');
    await byId(app, 'soft.reach').press('Enter');
    await byId(app, 'soft.settings').click();
    await byId(app, 'soft.falloff.linear').check({ force: true });
    await app.keyboard.press('Escape');
    await pullUp(app);
    const tent = await heights(app);
    expect(tent[0]).toBeCloseTo(1, 2);
    expect(tent[-0.5]).toBeCloseTo(0.5, 2);
    // The other sheet begins ten centimetres farther on.
    expect(tent[0.1]).toBeCloseTo(0.9, 2);
    await expect(byId(app, 'lastOperation.falloff')).toHaveAttribute('data-value', 'linear');
    await expect(byId(app, 'lastOperation.connected')).toHaveAttribute('data-value', 'no');
    await undo(app);

    await byId(app, 'soft.settings').click();
    await byId(app, 'soft.falloff.sharp').check({ force: true });
    await byId(app, 'soft.connected').check();
    await app.keyboard.press('Escape');
    await pullUp(app);
    const thorn = await heights(app);
    expect(thorn[-0.5]).toBeCloseTo(0.25, 2);
    expect(thorn[0.1]).toBeCloseTo(0, 5);
    await expect(byId(app, 'lastOperation.falloff')).toHaveAttribute('data-value', 'sharp');
    await expect(byId(app, 'lastOperation.connected')).toHaveAttribute('data-value', 'yes');
  });

  test('the coloured area follows at once, and the choice is remembered', async ({ app }) => {
    await twoSheets(app);
    await byId(app, 'tool.soft').click();
    await byId(app, 'soft.reach').fill('1 m');
    await byId(app, 'soft.reach').press('Enter');
    // So near that there is room between the lines around the faces.
    await setCamera(app, { ...(await getCamera(app)), target: [-0.4, 0, 0], distance: 3 });
    // Half way to the rim of the area, and on the other sheet.
    const places: Vec3[] = [
      [-0.6, 0.05, 0],
      [0.2, -0.25, 0],
    ];
    const colors: Partial<Record<Falloff, Color>> = {};
    const plain = (await colorsAt(app, [[-1.3, 0.05, 0]]))[0]!;
    for (const falloff of ['round', 'sharp'] as const) {
      await byId(app, 'soft.settings').click();
      await byId(app, `soft.falloff.${falloff}`).check({ force: true });
      await app.keyboard.press('Escape');
      colors[falloff] = (await colorsAt(app, places))[0];
    }
    expect(colorDistance(colors.round!, plain)).toBeGreaterThan(
      colorDistance(colors.sharp!, plain) + 15,
    );
    const [, beyond] = await colorsAt(app, places);
    expect(colorDistance(beyond!, plain)).toBeGreaterThan(20);
    await byId(app, 'soft.settings').click();
    await byId(app, 'soft.connected').check();
    await app.keyboard.press('Escape');
    const [, alone] = await colorsAt(app, places);
    expect(colorDistance(alone!, plain)).toBeLessThan(8);

    await reload(app);
    // To the program this was a crash; the starting cube will do.
    await byId(app, 'recovery.remove').click();
    await byId(app, 'recovery.remove').click();
    await byId(app, 'mode.edit').click();
    await byId(app, 'soft.settings').click();
    await expect(byId(app, 'soft.falloff.sharp')).toBeChecked();
    await expect(byId(app, 'soft.connected')).toBeChecked();
    // Arrow keys go through the curves.
    await byId(app, 'soft.falloff.sharp').focus();
    await app.keyboard.press('ArrowLeft');
    await expect(byId(app, 'soft.falloff.linear')).toBeChecked();
  });

  test('its settings do not open by themselves in the next editing mode', async ({ app }) => {
    await byId(app, 'mode.edit').click();
    await byId(app, 'tool.soft').click();
    await byId(app, 'soft.settings').click();
    await expect(popover(app, 'soft')).toBeVisible();
    // What happens when another file is opened from outside: no click, and no key.
    await execute(app, { name: 'edit.stop', params: {} });
    await expect(popover(app, 'soft')).toHaveCount(0);
    await byId(app, 'mode.edit').click();
    await expect(byId(app, 'soft.settings')).toHaveAttribute('aria-expanded', 'false');
    await expect(popover(app, 'soft')).toHaveCount(0);
  });

  test('the simple mode asks only how far it reaches', async ({ app }) => {
    await byId(app, 'level.switch').click();
    await byId(app, 'mode.edit').click();
    await byId(app, 'tool.soft').click();
    await expect(byId(app, 'soft.reach')).toBeVisible();
    await expect(byId(app, 'soft.settings')).toHaveCount(0);
  });
});
