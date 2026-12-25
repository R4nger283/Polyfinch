import type { Page } from '@playwright/test';
import type { Tip } from '../src/ui/tips/rules.ts';
import {
  byId,
  execute,
  getCamera,
  getEditInfo,
  getObjects,
  pagePoint,
  setCamera,
  waitForApp,
} from './app';
import { expect, test } from './test';

/** With the longest name and number that each may have to show. */
const everyTip: Tip[] = [
  { id: 'lost', text: 'outOfView', solve: 'showAll' },
  { id: 'lost', text: 'insideModel', solve: 'showAll' },
  { id: 'lost', text: 'allHidden', solve: 'showHidden' },
  { id: 'drag', text: 'dragObject', about: 'resize' },
  { id: 'drag', text: 'dragPart', about: 'resize' },
  { id: 'drag', text: 'dragRing' },
  { id: 'drag', text: 'dragCube' },
  { id: 'drag', text: 'dragView' },
  { id: 'parts', text: 'parts', solve: 'editMode' },
  { id: 'deleted', text: 'deleted', solve: 'undo' },
  { id: 'shortPull', text: 'shortPull', length: 0.01234, solve: 'undo' },
  { id: 'huge', text: 'huge', length: 1000.125, solve: 'settings' },
  { id: 'leftOn', text: 'snapLeftOn', solve: 'snap' },
  { id: 'leftOn', text: 'softLeftOn', solve: 'soft' },
  { id: 'insideOut', text: 'insideOut', solve: 'fixFacing' },
];

const status = (app: Page) => app.getByRole('status');
const solve = (app: Page) => byId(app, 'tip.solve');

/** The model is somewhere else: so far away that no part of it is in the picture. */
async function lookAway(app: Page): Promise<void> {
  await setCamera(app, { ...(await getCamera(app)), target: [80, 0, 0] });
}
async function drag(app: Page, from: readonly number[], dx: number, dy: number): Promise<void> {
  const { x, y } = await pagePoint(app, from);
  await app.mouse.move(x, y);
  await app.mouse.down();
  await app.mouse.move(x + dx, y + dy, { steps: 4 });
  await app.mouse.up();
}
/** A real hand never stops after a single jump, and only the next movement closes the old hint. */
async function point(app: Page, id: string): Promise<void> {
  await byId(app, id).hover();
  const box = (await byId(app, id).boundingBox())!;
  await app.mouse.move(box.x + box.width / 2 + 3, box.y + box.height / 2 + 3, { steps: 3 });
}
async function select(app: Page, objects: number[]): Promise<void> {
  await execute(app, { name: 'selection.set', params: { objects } });
}
async function onlyId(app: Page): Promise<number> {
  return (await getObjects(app))[0]!.id;
}

test.describe('tips', () => {
  test('a lost model comes back with one press', async ({ app }) => {
    const before = await byId(app, 'viewport.canvas').boundingBox();
    await lookAway(app);
    await expect(status(app)).toContainText('Modelin silinmedi: ekranın dışında');
    // The strip has room for it: the 3D view must not jump.
    expect(await byId(app, 'viewport.canvas').boundingBox()).toEqual(before);
    await expect(solve(app)).toHaveText('Tümünü Göster');
    await solve(app).click();
    await expect(status(app)).toBeEmpty();
    await expect.poll(async () => (await getCamera(app)).target[0]).toBeLessThan(1);
  });

  test('something hidden by accident is not gone', async ({ app }) => {
    await select(app, [await onlyId(app)]);
    await app.keyboard.press('KeyH');
    await expect(status(app)).toContainText('her şey şu an gizli');
    await solve(app).click();
    expect((await getObjects(app))[0]!.visible).toBe(true);
    await expect(status(app)).toBeEmpty();
  });

  test('a double click on the selected object shows the way to its parts', async ({ app }) => {
    // Beside the arrows of the Move tool, which would take the click.
    const { x, y } = await pagePoint(app, [0.35, -0.5, 0.2]);
    await app.mouse.click(x, y);
    await expect(status(app)).toBeEmpty();
    await app.waitForTimeout(700); // Two separate wishes, not one triple click.
    await app.mouse.dblclick(x, y);
    await expect(status(app)).toContainText('Bir yüz ya da kenar mı seçmek istiyorsun?');
    await expect(solve(app)).toHaveText('Düzenle moduna geç');
    await solve(app).click();
    expect(await getEditInfo(app)).not.toBeNull();
    await expect(status(app)).toBeEmpty();
  });

  test('a drag that does nothing is explained', async ({ app }) => {
    await select(app, []);
    await app.keyboard.press('KeyE');
    await drag(app, [-1.2, -1.2, 0], -60, 40);
    await expect(status(app)).toContainText('Döndür bu yüzden işe yaramadı');
    // It goes as soon as something is selected, and there is no button for what the hand must do.
    await expect(solve(app)).toHaveCount(0);
    const { x, y } = await pagePoint(app, [0, 0, 1]);
    await app.mouse.click(x, y);
    await expect(status(app)).toBeEmpty();
  });

  test('dragging the body instead of a ring is explained as well', async ({ app }) => {
    await select(app, [await onlyId(app)]);
    await app.keyboard.press('KeyR');
    await drag(app, [0.35, -0.5, 0.2], 25, 10);
    await expect(status(app)).toContainText('küplerden birini sürükle');
  });

  test('undo comes to the rescue after a large deletion', async ({ app }) => {
    const shape = { kind: 'cube', size: 1 } as const;
    for (const x of [2, 4]) {
      await execute(app, { name: 'object.add', params: { shape, position: [x, 0, 0] } });
    }
    await app.keyboard.press('Control+KeyA');
    await app.keyboard.press('Delete');
    expect(await getObjects(app)).toHaveLength(0);
    await expect(status(app)).toContainText('Az önce çok şey silindi');
    await solve(app).click();
    expect(await getObjects(app)).toHaveLength(3);
    await expect(status(app)).toBeEmpty();
  });

  test('a slip of the hand while pulling is noticed, a real pull is not', async ({ app }) => {
    const object = await onlyId(app);
    await execute(app, { name: 'edit.start', params: { object, kind: 'faces' } });
    await app.keyboard.press('KeyD');
    await drag(app, [0.2, 0.2, 1], 0, -60);
    await expect.poll(async () => (await getEditInfo(app))?.faces).toBe(10);
    await expect(status(app)).toBeEmpty();
    const height = (await getEditInfo(app))!.middle![2];
    await drag(app, [0.2, 0.2, height], 0, -5);
    await expect(status(app)).toContainText('Yüz yalnızca');
    await solve(app).click();
    await expect.poll(async () => (await getEditInfo(app))?.faces).toBe(10);
  });

  test('millimetres typed as metres are noticed', async ({ app }) => {
    await select(app, [await onlyId(app)]);
    await byId(app, 'object.size.x').fill('20');
    await byId(app, 'object.size.x').press('Enter');
    await expect(status(app)).toContainText('Bu şimdi 20 m oldu');
    await expect(solve(app)).toHaveText('Ayarlar');
  });

  test('can be switched off for good, and on again in the settings', async ({ app }) => {
    await lookAway(app);
    await byId(app, 'tip.never').click();
    await expect(status(app)).toContainText('Bu ipucu artık çıkmayacak');
    await app.reload();
    await waitForApp(app);
    await lookAway(app);
    await app.waitForTimeout(2000);
    await expect(status(app)).toBeEmpty();

    await app.keyboard.press('F9');
    const lost = byId(app, 'settings.tips.lost');
    await expect(lost).not.toBeChecked();
    await expect(byId(app, 'settings.tips.drag')).toBeChecked();
    await lost.check();
    await app.keyboard.press('Escape');
    await expect(status(app)).toContainText('Modelin silinmedi');
    await byId(app, 'tip.close').click();
    await expect(status(app)).toBeEmpty();

    await app.keyboard.press('F9');
    await byId(app, 'settings.tips.all').click();
    await expect(byId(app, 'settings.tips.drag')).not.toBeChecked();
    await byId(app, 'settings.tips.all').click();
    await expect(byId(app, 'settings.tips.drag')).toBeChecked();
  });

  test('are silent while a lesson runs', async ({ app }) => {
    await byId(app, 'tool.lessons').click();
    await byId(app, 'lesson.start.02-masa').click();
    await expect(byId(app, 'lesson.panel')).toBeVisible();
    await lookAway(app);
    await app.waitForTimeout(2000);
    await expect(status(app)).toBeEmpty();
    // The model is still out of sight when the lesson is over.
    await byId(app, 'lesson.leave').click();
    await expect(status(app)).toContainText('Modelin silinmedi');
  });
});

for (const language of ['tr', 'en'] as const) {
  test.describe(`in ${language}`, () => {
    test.use({ settings: { language } });

    test('every tip fits into the strip', async ({ app }) => {
      // The very store of the app; only a development server has it under this address.
      const store = await app.evaluateHandle<{ setState(state: { tip: Tip }): void }>(
        "import('/src/ui/state/store.ts').then((module) => module.useUi)",
      );
      const canvas = byId(app, 'viewport.canvas');
      const before = await canvas.boundingBox();
      for (const tip of everyTip) {
        await store.evaluate((useUi, next) => {
          useUi.setState({ tip: next });
        }, tip);
        await expect(byId(app, `tip.${tip.id}`)).not.toBeEmpty();
        expect(await canvas.boundingBox(), tip.text).toEqual(before);
        const width = await app.locator('footer').evaluate((strip) => strip.scrollWidth);
        expect(width, tip.text).toBeLessThanOrEqual(1280);
        const end = (await byId(app, 'tip.close').boundingBox())!;
        expect(end.x + end.width, tip.text).toBeLessThanOrEqual(1280);
      }
    });
  });
}

test.describe('from a tool to its lesson', () => {
  test('the hint leads there, but not during a lesson', async ({ app }) => {
    const hint = byId(app, 'hint.lesson');
    await point(app, 'tool.measure');
    await expect(app.getByRole('tooltip')).toContainText('Ölç');
    await expect(hint).toHaveCount(0);
    await point(app, 'tool.addCylinder');
    await expect(app.getByRole('tooltip')).toContainText('Shift + 3');
    // The pointer can go over to the hint without losing it.
    await expect(hint).toContainText('İlk modelin: masa');
    await hint.click();
    await expect(byId(app, 'lesson.panel')).toContainText('İlk modelin: masa');
    await expect(app.getByRole('tooltip')).toHaveCount(0);
    await point(app, 'tool.addCylinder');
    await expect(app.getByRole('tooltip')).toContainText('Silindir');
    await expect(hint).toHaveCount(0);
  });

  test('so do the buttons that move the view', async ({ app }) => {
    await point(app, 'nav.orbit');
    await expect(byId(app, 'hint.lesson')).toBeVisible();
    await point(app, 'mode.edit');
    await expect(byId(app, 'hint.lesson')).toContainText('bardak');
  });

  test('the command search finds lessons by title and through their tools', async ({ app }) => {
    const query = byId(app, 'commands.query');
    await app.keyboard.press('Space');
    // Without a query it is a list of tools.
    await expect(app.locator('[data-tutorial-id^="command.lesson."]')).toHaveCount(0);
    await query.fill('masa');
    await expect(byId(app, 'command.lesson.02-masa')).toHaveAttribute('aria-selected', 'true');
    await query.press('Enter');
    await expect(byId(app, 'lesson.panel')).toContainText('İlk modelin: masa');
    await byId(app, 'lesson.leave').click();

    await app.keyboard.press('Space');
    await query.fill('extrude');
    await expect(query).toHaveAccessibleDescription(/Shift \+ Enter/);
    await query.press('Shift+Enter');
    await expect(byId(app, 'lesson.panel')).toContainText('bardak');
    await byId(app, 'lesson.leave').click();

    await app.keyboard.press('Space');
    await query.fill('extrude');
    await byId(app, 'command.extrude.lesson').click();
    await expect(byId(app, 'lesson.panel')).toContainText('bardak');
  });
});
