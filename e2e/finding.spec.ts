import type { Page } from '@playwright/test';
import type { EditInfo } from '../src/session';
import { byId, chooseFrom, execute, getEditInfo, pagePoint, settle } from './app';
import { expect, test } from './test';

async function edited(app: Page): Promise<EditInfo> {
  const info = await getEditInfo(app);
  if (!info) throw new Error('nothing is being edited');
  return info;
}
const found = async (app: Page) => {
  const { kind, selected } = await edited(app);
  return [kind, selected];
};
const status = (app: Page) => app.getByRole('status');
const last = (app: Page, id: string) => byId(app, `lastOperation.${id}`);

async function choose(app: Page, menu: string, entry: string) {
  await byId(app, `tool.${menu}`).click();
  await byId(app, `menuItem.${entry}`).click();
  await settle(app);
}

async function type(app: Page, id: string, text: string) {
  await last(app, id).fill(text);
  await last(app, id).press('Enter');
  await settle(app);
}

async function press(app: Page, keys: string) {
  await app.keyboard.press(keys);
  await settle(app);
}

async function editCylinder(app: Page) {
  const shape = { kind: 'cylinder', radius: 0.5, height: 1, segments: 32 } as const;
  await execute(app, { name: 'object.add', params: { shape, position: [3, 0, 0] } });
  await byId(app, 'nav.focus').click();
  await byId(app, 'mode.edit').click();
}

/** Seen from this side, a click on the cylinder. */
async function clickOn(app: Page, side: 'front' | 'top', point: number[]) {
  await byId(app, `view.${side}`).click();
  await settle(app);
  const { x, y } = await pagePoint(app, point);
  await app.mouse.click(x, y);
  await settle(app);
}

/**
 * Three rooms in a row with walls between them. The last one has no lid, and a wire sticks out.
 * Without the lid only the first wall is closed in on all four sides.
 */
async function editBrokenModel(app: Page) {
  type Place = [number, number, number];
  const rim = [0, 1, 2, 3];
  const points = rim.flatMap((x): Place[] => [
    ...[[x, 0, 0] as Place, [x, 1, 0] as Place],
    ...[[x, 1, 1] as Place, [x, 0, 1] as Place],
  ]);
  const walls = [[3, 2, 1, 0], ...[4, 8, 12].map((at) => rim.map((corner) => at + corner))];
  const sides = [0, 4, 8].flatMap((at) =>
    rim.map((a) => [at + a, at + ((a + 1) % 4), at + ((a + 1) % 4) + 4, at + a + 4]),
  );
  const mesh = {
    points: [...points, [4, 0, 0] as Place],
    faces: [...walls, ...sides.filter((face) => face.join() !== '10,11,15,14')],
    edges: [[12, 16] as [number, number]],
  };
  const position: Place = [0, 3, 0];
  const transform = {
    ...{ position, rotation: [0, 0, 0, 1] as [number, number, number, number] },
    scale: [1, 1, 1] as Place,
  };
  await execute(app, {
    name: 'object.import',
    params: { meshes: [mesh], objects: [{ name: 'Oda', mesh: 0, transform }] },
  });
  await byId(app, 'mode.edit').click();
}

test.describe('in the advanced mode', () => {
  test.use({ settings: { level: 'advanced' } });

  test('a broken model shows where it is broken', async ({ app }) => {
    await editBrokenModel(app);
    const before = await edited(app);
    // All that is drawn pink: three edges around the hole, seven with too many faces, the wire.
    expect(before).toMatchObject({ kind: 'faces', selected: 0, faces: 15, openEdges: 11 });

    // Right where the panel says that there are open edges.
    await byId(app, 'tool.findOpenEdges').click();
    expect(await found(app)).toEqual(['edges', 3]);
    expect((await edited(app)).boundsMin?.[2]).toBeCloseTo(1, 5);
    // The switch for points, edges and faces follows.
    await expect(byId(app, 'tool.editEdges')).toHaveAttribute('aria-pressed', 'true');
    await expect(byId(app, 'tool.editFaces')).toHaveAttribute('aria-pressed', 'false');
    await byId(app, 'tool.findOpenEdges').click();
    await expect(status(app)).toContainText('zaten istediğin gibi');

    await choose(app, 'selectTrait', 'findInterior');
    expect(await found(app)).toEqual(['faces', 1]);
    const { boundsMin, boundsMax } = await edited(app);
    expect([boundsMin?.[0], boundsMax?.[0]]).toEqual([1, 1]);
    await expect(byId(app, 'tool.editFaces')).toHaveAttribute('aria-pressed', 'true');

    // Something else instead, from what was selected before: still one step.
    await chooseFrom(app, 'lastOperation.which', 'crowdedEdges');
    expect(await found(app)).toEqual(['edges', 7]);
    await expect(last(app, 'angle')).toHaveCount(0);
    await press(app, 'Control+z');
    expect(await found(app)).toEqual(['edges', 3]);

    await choose(app, 'selectTrait', 'findLoose');
    expect(await found(app)).toEqual(['edges', 1]);
    await choose(app, 'selectTrait', 'findTriangles');
    await expect(status(app)).toHaveText('Üç köşeli yüz yok.');
    await expect(byId(app, 'notice.lookWider')).toHaveCount(0);
    expect(await edited(app)).toMatchObject({ selected: 1, faces: 15, points: 17 });
  });

  test('sharp edges are found with the keyboard and by another angle', async ({ app }) => {
    await press(app, 'Control+Shift+l');
    await expect(status(app)).toContainText('Özelliğe Göre Seç');
    await expect(app.getByRole('menu')).toHaveCount(0);

    await editCylinder(app);
    await press(app, 'Control+Shift+l');
    await expect(byId(app, 'menuItem.findOpenEdges')).toBeFocused();
    await press(app, 'Escape');
    await expect(app.getByRole('menu')).toHaveCount(0);
    expect(await found(app)).toEqual(['faces', 0]);

    // Another file, or anything else that ends editing, takes an open menu along for good.
    await press(app, 'Control+Shift+l');
    await expect(app.getByRole('menu')).toBeVisible();
    await execute(app, { name: 'edit.stop', params: {} });
    await expect(app.getByRole('menu')).toHaveCount(0);
    await byId(app, 'mode.edit').click();
    await settle(app);
    await expect(byId(app, 'tool.selectTrait')).toBeVisible();
    await expect(app.getByRole('menu')).toHaveCount(0);

    // Also when the panel with the button is closed.
    await byId(app, 'panel.properties').getByRole('button', { name: 'Özellikler' }).click();
    await expect(byId(app, 'tool.selectTrait')).toBeHidden();
    await press(app, 'Control+Shift+l');
    await expect(byId(app, 'menuItem.findOpenEdges')).toBeFocused();
    await app.keyboard.type('kes');
    await expect(byId(app, 'menuItem.findSharp')).toBeFocused();
    await press(app, 'Enter');
    expect(await found(app)).toEqual(['edges', 64]);
    await expect(last(app, 'angle')).toHaveValue('30°');
    await type(app, 'angle', '10');
    expect(await found(app)).toEqual(['edges', 96]);
    await press(app, 'Control+z');
    expect(await found(app)).toEqual(['faces', 0]);
  });

  test('similar parts are found, and farther away on request', async ({ app }) => {
    await editCylinder(app);
    await press(app, 'Control+Shift+f');
    await byId(app, 'menuItem.similarSize').click();
    await expect(status(app)).toContainText('Hiçbir parça seçili değil');

    await clickOn(app, 'front', [3.03, -0.5, 0.5]);
    expect(await found(app)).toEqual(['faces', 1]);
    await choose(app, 'selectSimilar', 'similarCount');
    expect(await found(app)).toEqual(['faces', 32]);
    await press(app, 'Control+z');
    expect(await found(app)).toEqual(['faces', 1]);

    await choose(app, 'selectSimilar', 'similarDirection');
    await expect(status(app)).toContainText('Bu yönde başka parça yok.');
    expect(await found(app)).toEqual(['faces', 1]);
    await byId(app, 'notice.lookWider').click();
    await expect(status(app)).toBeEmpty();
    expect(await found(app)).toEqual(['faces', 3]);
    await expect(last(app, 'angle')).toHaveValue('15°');
    // Counted from the face that was clicked, not from the three; also back to that one alone.
    await type(app, 'angle', '5');
    expect(await found(app)).toEqual(['faces', 1]);
    await expect(status(app)).toBeEmpty();
    await type(app, 'angle', '25');
    expect(await found(app)).toEqual(['faces', 5]);
    await chooseFrom(app, 'lastOperation.by', 'size');
    expect(await found(app)).toEqual(['faces', 32]);
    await expect(last(app, 'difference')).toHaveValue('1 %');

    // The wall is a quarter turn away from the end: only the widest search reaches it.
    await clickOn(app, 'top', [3, 0, 1]);
    await choose(app, 'selectSimilar', 'similarDirection');
    await byId(app, 'notice.lookWider').click();
    expect(await found(app)).toEqual(['faces', 33]);
    await press(app, 'Control+z');
    expect(await found(app)).toEqual(['faces', 1]);
  });

  test('the way between two parts, and every n-th of a row', async ({ app }) => {
    await editCylinder(app);
    await execute(app, { name: 'edit.select', params: { elements: { points: [0] } } });
    await press(app, 'Control+Shift+k');
    await expect(status(app)).toContainText('tam iki parça');
    await byId(app, 'tool.editFaces').click();
    await clickOn(app, 'top', [3, 0, 1]);
    await press(app, 'Control+Shift+e');
    await expect(status(app)).toContainText('yan yana birkaç parça');

    await byId(app, 'tool.editEdges').click();
    expect(await found(app)).toEqual(['edges', 32]);
    await press(app, 'Control+Shift+e');
    expect(await found(app)).toEqual(['edges', 16]);
    await expect(last(app, 'step')).toHaveValue('2');
    await type(app, 'step', '4');
    expect(await found(app)).toEqual(['edges', 8]);
    const at = (await edited(app)).middle;
    await app.getByRole('button', { name: 'Baştan atla: azalt' }).click();
    await expect(last(app, 'first')).toHaveValue('3');
    expect(await found(app)).toEqual(['edges', 8]);
    expect((await edited(app)).middle).not.toEqual(at);
    await type(app, 'step', '1');
    await expect(status(app)).toContainText('2 ile 1000 arasında');
    await press(app, 'Control+z');
    expect(await found(app)).toEqual(['edges', 32]);

    // From the end above to the one below over a wall.
    await byId(app, 'tool.editFaces').click();
    await choose(app, 'selectTrait', 'findManySided');
    expect(await found(app)).toEqual(['faces', 2]);
    await press(app, 'Control+Shift+k');
    expect(await found(app)).toEqual(['faces', 3]);
    await expect(byId(app, 'panel.lastOperation')).toContainText('ayarlanacak bir sayısı yok');
  });
});

test('beginners do not see them, but find them by name', async ({ app }) => {
  await byId(app, 'mode.edit').click();
  await expect(byId(app, 'tool.selectLinked')).toBeVisible();
  for (const id of ['selectTrait', 'selectSimilar', 'selectPath', 'selectEvery']) {
    await expect(byId(app, `tool.${id}`)).toHaveCount(0);
  }
  const search = async (text: string) => {
    await press(app, 'Space');
    await app.keyboard.type(text);
    await press(app, 'Enter');
  };
  await search('interior faces');
  await expect(status(app)).toContainText('İçeride kapalı kalan yüz bulunamadı.');
  await search('non manifold');
  await expect(status(app)).toContainText('Delik yok.');

  // The menu needs its button; that goes away again with the menu.
  await press(app, 'Control+a');
  await search('select similar');
  await expect(byId(app, 'tool.selectSimilar')).toBeVisible();
  await press(app, 'Escape');
  await expect(byId(app, 'tool.selectSimilar')).toHaveCount(0);
  await expect(app.getByRole('menu')).toHaveCount(0);
});
