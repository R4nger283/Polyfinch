import type { Page } from '@playwright/test';
import type { EditInfo } from '../src/session';
import { byId, chooseFrom, execute, getEditInfo, getObjects, settle } from './app';
import { expect, test } from './test';

async function edited(app: Page): Promise<EditInfo> {
  const info = await getEditInfo(app);
  if (!info) throw new Error('nothing is being edited');
  return info;
}
const near = (values: readonly number[]) =>
  values.map((value) => expect.closeTo(value, 2) as unknown);

async function fill(app: Page, id: string, text: string) {
  const field = byId(app, `lastOperation.${id}`);
  await field.fill(text);
  await field.press('Enter');
  await settle(app);
}

/**
 * Pulls a line out of a corner of the starting cube and deletes the cube. The first piece goes with
 * it, because a corner that belonged to faces does not stay without them.
 */
async function drawProfile(app: Page, ways: [number, number, number][]) {
  await app.keyboard.press('1');
  await execute(app, { name: 'edit.select', params: { elements: { points: [0] } } });
  for (const direction of [[0.1, 0.1, 0] as const, ...ways]) {
    const distance = Math.hypot(...direction);
    await execute(app, {
      name: 'mesh.extrude',
      params: { distance, direction: [...direction] },
    });
  }
  const cube = { points: [0, 1, 2, 3, 4, 5, 6, 7] };
  await execute(app, { name: 'edit.select', params: { elements: cube } });
  await byId(app, 'tool.delete').click();
  await app.keyboard.press('2');
  await app.keyboard.press('Control+a');
}

/** Whether a list of choices is wide enough for its longest one: it cuts the text off silently. */
const fitsEveryChoice = (app: Page, id: string) =>
  byId(app, `lastOperation.${id}`).evaluate((list) => {
    const free = list.cloneNode(true) as HTMLElement;
    Object.assign(free.style, { position: 'absolute', width: 'max-content', minWidth: '0' });
    list.after(free);
    const wanted = free.offsetWidth;
    free.remove();
    return wanted > 0 && wanted <= (list as HTMLElement).offsetWidth;
  });

const VASE: [number, number, number][] = [
  [0.2, 0.2, 0],
  [-0.25, -0.25, 0.5],
  [0.3, 0.3, 0.5],
  [-0.1, -0.1, 0.2],
];

test.describe('pulling around an axis', () => {
  test.use({ settings: { level: 'advanced' } });

  test('a line becomes a vase in one step', async ({ app }) => {
    await drawProfile(app, VASE);
    const line = await edited(app);
    expect(line).toMatchObject({ kind: 'edges', selected: 4, points: 5, edges: 4, faces: 0 });

    await app.keyboard.press('Shift+g');
    await settle(app);
    const vase = await edited(app);
    // Five circles of 32 points; open are the first and the last one.
    expect(vase).toMatchObject({ points: 5 * 32, faces: 4 * 32, openEdges: 2 * 32 });
    expect(vase.selected).toBe(5 * 32 + 4 * 32);
    const [object] = await getObjects(app);
    const [width = 0, depth = 0, height] = object?.size ?? [];
    expect(width).toBeCloseTo(depth, 2);
    expect(height).toBeCloseTo(1.2, 2);

    await expect(byId(app, 'lastOperation.angle')).toHaveValue('360°');
    await fill(app, 'steps', '12');
    expect(await edited(app)).toMatchObject({ points: 5 * 12, faces: 4 * 12 });
    await fill(app, 'angle', '180');
    expect(await edited(app)).toMatchObject({ points: 5 * 13, faces: 4 * 12, selected: 4 });

    // More than once around only if it rises.
    await byId(app, 'lastOperation.angle').fill('720');
    await byId(app, 'lastOperation.angle').press('Enter');
    await expect(app.getByRole('status')).toContainText('en çok bir tam tur');
    await fill(app, 'rise', '2 m');
    await fill(app, 'angle', '720');
    const [spiral] = await getObjects(app);
    expect(spiral?.size[2]).toBeCloseTo(1.2 + 4, 2);

    await app.keyboard.press('Control+z');
    expect(await edited(app)).toMatchObject({ points: 5, edges: 4, faces: 0, selected: 4 });
  });

  test('a face that lies across the axis bends to its side', async ({ app }) => {
    await app.keyboard.press('3');
    await execute(app, { name: 'edit.select', params: { elements: { faces: [1] } } });
    expect((await edited(app)).middle).toEqual(near([0, 0, 1]));
    await byId(app, 'tool.spin').click();
    await settle(app);
    const bent = await edited(app);
    // Three walls: the fourth side is the hinge.
    expect(bent).toMatchObject({ faces: 6 + 3 * 8, openEdges: 0, selected: 1 });
    expect(bent.middle).toEqual(near([0.5, 0, 1.5]));
    // Around another axis it would only turn within itself: that is said, and nothing is lost.
    await expect(byId(app, 'lastOperation.axis')).toHaveAttribute('data-value', 'y');
    await chooseFrom(app, 'lastOperation.axis', 'z');
    await expect(app.getByRole('status')).toContainText('kendi içinde dönerdi');
    expect((await edited(app)).faces).toBe(6 + 3 * 8);
    await app.keyboard.press('Control+z');
    expect((await edited(app)).faces).toBe(6);
  });

  test('while the mirror is on it says why it does not work', async ({ app }) => {
    await app.keyboard.press('3');
    await app.keyboard.press('Control+a');
    await app.keyboard.press('a');
    await app.keyboard.press('Shift+g');
    await expect(app.getByRole('status')).toContainText('Ayna açıkken');
    expect((await edited(app)).faces).toBe(6);
  });
});

test.describe('leaning', () => {
  test.use({ settings: { level: 'advanced' } });

  test('the top moves sideways and the bottom stays', async ({ app }) => {
    await app.keyboard.press('3');
    await app.keyboard.press('Control+a');
    await app.keyboard.press('Control+Shift+Digit0');
    await settle(app);
    const leans = async () => {
      const { boundsMin, boundsMax } = await edited(app);
      return [...(boundsMin ?? []), ...(boundsMax ?? [])];
    };
    expect(await leans()).toEqual(near([-0.5, -0.5, 0, 0.5 + Math.tan(Math.PI / 12), 0.5, 1]));
    await fill(app, 'angle', '45');
    expect(await leans()).toEqual(near([-0.5, -0.5, 0, 1.5, 0.5, 1]));
    await chooseFrom(app, 'lastOperation.along', 'y');
    expect(await leans()).toEqual(near([-0.5, -0.5, 0, 0.5, 1.5, 1]));
    // The one that is taken changes places with the other.
    await chooseFrom(app, 'lastOperation.up', 'y');
    await expect(byId(app, 'lastOperation.along')).toHaveAttribute('data-value', 'z');
    expect(await leans()).toEqual(near([-0.5, -0.5, 0, 0.5, 0.5, 2]));
    await fill(app, 'angle', '90');
    await expect(app.getByRole('status')).toContainText('89 derece');
    await app.keyboard.press('Control+z');
    expect(await leans()).toEqual(near([-0.5, -0.5, 0, 0.5, 0.5, 1]));
  });

  test('a sheet on the ground leans to its side', async ({ app }) => {
    await execute(app, {
      name: 'object.add',
      params: { shape: { kind: 'plane', size: 1, segments: 1 }, position: [3, 0, 0] },
    });
    await app.keyboard.press('Tab');
    await app.keyboard.press('3');
    await app.keyboard.press('Control+a');
    await byId(app, 'tool.shear').click();
    await settle(app);
    await expect(byId(app, 'lastOperation.up')).toHaveAttribute('data-value', 'y');
    const { boundsMin, boundsMax } = await edited(app);
    expect(boundsMin).toEqual(near([2.5, -0.5, 0]));
    expect(boundsMax).toEqual(near([3.5 + Math.tan(Math.PI / 12), 0.5, 0]));
  });
});

test('the Easy mode does not show either of them', async ({ app }) => {
  await app.keyboard.press('3');
  await expect(byId(app, 'edit.properties')).toBeVisible();
  await expect(byId(app, 'tool.spin')).toHaveCount(0);
  await expect(byId(app, 'tool.shear')).toHaveCount(0);
});

for (const [language, theme] of [
  ['tr', 'dark'],
  ['en', 'light'],
] as const) {
  test.describe(`in ${language}`, () => {
    test.use({ settings: { level: 'advanced', language, theme } });

    test('everything has its place in the smallest window', async ({ app }) => {
      await drawProfile(app, VASE);
      await app.keyboard.press('Shift+g');
      await settle(app);
      for (const id of ['tool.spin', 'tool.shear', 'lastOperation.angle', 'lastOperation.axis']) {
        const button = byId(app, id);
        await button.scrollIntoViewIfNeeded();
        await expect(button).toBeInViewport({ ratio: 1 });
        const isCut = await button.evaluate((it) => it.scrollWidth > it.clientWidth + 1);
        expect(isCut, id).toBe(false);
      }
      expect(await fitsEveryChoice(app, 'axis')).toBe(true);
      await byId(app, 'tool.shear').click();
      await settle(app);
      for (const id of ['along', 'up']) expect(await fitsEveryChoice(app, id), id).toBe(true);
    });
  });
}
