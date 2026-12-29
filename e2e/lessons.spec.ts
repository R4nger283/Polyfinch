import type { Page } from '@playwright/test';
import {
  byId,
  execute,
  getCamera,
  getObjects,
  presetSettings,
  setCamera,
  settle,
  switchLanguage,
  waitForApp,
  watchProblems,
} from './app';
import { begin, inSight, step, type } from './guide';
import { expect, test } from './test';

const frame = (app: Page, id: string) => app.locator(`[data-highlight="${id}"]`);

/** Lets the lesson do its first steps itself. */
async function doSteps(app: Page, count: number): Promise<void> {
  for (let index = 1; index <= count; index += 1) {
    await step(app, `Adım ${String(index)} `);
    await byId(app, 'lesson.doIt').click();
  }
  await step(app, `Adım ${String(count + 1)} `);
  await settle(app);
}

/** Every blue frame lies around its button, and the panel beside the edge of the 3D view. */
async function expectInPlace(app: Page): Promise<void> {
  await expect
    .poll(() =>
      app.evaluate(() => {
        const find = (id: string) => document.querySelector(`[data-tutorial-id="${id}"]`)!;
        const edges = (element: Element) => {
          const { left, top, right, bottom } = element.getBoundingClientRect();
          return [left, top, right, bottom];
        };
        const off = [...document.querySelectorAll('[data-highlight]')].flatMap((frame) => {
          const around = edges(find(frame.getAttribute('data-highlight') ?? ''));
          return edges(frame).map((edge, side) => Math.abs(edge - (around[side] ?? 0)));
        });
        const [view, panel] = [edges(find('viewport.canvas')), edges(find('lesson.panel'))];
        const isBeside = Math.abs((panel[0] ?? 0) - (view[0] ?? 0) - 12) < 1;
        return isBeside && off.length > 0 && off.every((distance) => distance < 4);
      }),
    )
    .toBe(true);
}

/** What a step points at can be seen: no panel has scrolled it away, and nothing covers it. */
async function expectInSight(app: Page): Promise<void> {
  await expect
    .poll(() =>
      app.evaluate(() => {
        const frames = [...document.querySelectorAll('[data-highlight]')];
        const hidden = frames.flatMap((frame) => {
          const id = frame.getAttribute('data-highlight') ?? '';
          const element = document.querySelector(`[data-tutorial-id="${id}"]`);
          const {
            left = 0,
            top = 0,
            width = 0,
            height = 0,
          } = element?.getBoundingClientRect() ?? {};
          const hit = document.elementFromPoint(left + width / 2, top + height / 2);
          // In the 3D view the panel of the lesson may lie over the middle.
          return id === 'viewport.canvas' || element?.contains(hit) ? [] : [id];
        });
        return frames.length > 0 ? hidden : 'no frame';
      }),
    )
    .toEqual([]);
}

/** Presses its way through the lesson that is open; every step has to come to its end. */
async function playThrough(app: Page): Promise<void> {
  const panel = byId(app, 'lesson.panel');
  for (let index = 1; ; index += 1) {
    const counter = panel.getByText(/^Adım \d+/);
    await expect(counter).toContainText(`Adım ${String(index)} `);
    const count = Number(/\/ *(\d+)/.exec((await counter.textContent()) ?? '')?.[1]);
    const next = byId(app, 'lesson.next');
    const isReading = (await next.count()) > 0;
    if (!isReading) await expectInSight(app);
    await (isReading ? next : byId(app, 'lesson.doIt')).click();
    if (index === count) return;
  }
}

test('the first start asks three questions and goes on to the welcome window', async ({ page }) => {
  const problems = watchProblems(page);
  // The whole row around the hidden button can be pressed.
  const answer = (id: string) => byId(page, `firstStart.${id}`).locator('..').click();
  await page.goto('/');
  await waitForApp(page);
  await answer('language.en');
  await expect(byId(page, 'dialog.firstStart')).toContainText('Welcome to Polyfinch');
  await answer('language.tr');
  await answer('navigation.touchpad');
  await byId(page, 'firstStart.go').click();

  // It offers the first lesson, and that one begins right away.
  await expect(byId(page, 'dialog.welcome')).toBeVisible();
  await byId(page, 'welcome.lesson.01-arayuz').click();
  await expect(byId(page, 'dialog.welcome')).toHaveCount(0);
  await step(page, 'Etrafına bak');
  await expect(frame(page, 'toolbar')).toBeVisible();

  // The answers are kept: the questions come only once.
  await page.reload();
  await waitForApp(page);
  await expect(byId(page, 'dialog.firstStart')).toHaveCount(0);
  await expect(byId(page, 'dialog.welcome')).toBeVisible();
  expect(problems).toEqual([]);
});

test('a lesson watches what the user does with the ordinary controls', async ({ app }) => {
  await byId(app, 'tool.lessons').click();
  await byId(app, 'lesson.start.01-arayuz').click();
  await byId(app, 'lesson.next').click();

  await expect(frame(app, 'nav.orbit')).toBeVisible();
  const turn = (await byId(app, 'nav.orbit').boundingBox())!;
  await app.mouse.move(turn.x + turn.width / 2, turn.y + turn.height / 2);
  await app.mouse.down();
  await app.mouse.move(turn.x - 200, turn.y + 20, { steps: 5 });
  await app.mouse.up();
  await expect(frame(app, 'nav.zoom')).toBeVisible();

  // Doing something else is allowed and does not disturb it.
  await byId(app, 'theme.switch').click();
  await expect(frame(app, 'nav.zoom')).toBeVisible();
  await byId(app, 'lesson.hint').click();
  await step(app, 'uzaklaşırsın');
  await byId(app, 'lesson.leave').click();
  await expect(byId(app, 'lesson.panel')).toHaveCount(0);
  await expect(app.locator('[data-highlight]')).toHaveCount(0);
});

test('an exercise begins with its own scene and is solved without being told how', async ({
  app,
}) => {
  const [cube] = await getObjects(app);
  const params = { objects: [cube!.id], offset: [1, 0, 0] as [number, number, number] };
  await execute(app, { name: 'object.move', params });
  await byId(app, 'tool.lessons').click();
  await byId(app, 'lesson.start.03b-tabure').click();
  // The work of the user comes first, as with every other file.
  await byId(app, 'unsaved.cancel').click();
  await expect(byId(app, 'lesson.panel')).toHaveCount(0);
  await begin(app, '03b-tabure', async () => byId(app, 'unsaved.discard').click());
  expect(await getObjects(app)).toHaveLength(5);
  await expect(byId(app, 'project.name')).toHaveText('Adsız');
  await expect(app.locator('[data-highlight]')).toHaveCount(0);
  for (const gone of ['lesson.skip', 'lesson.next']) await expect(byId(app, gone)).toHaveCount(0);

  const part = (id: string, state: 'Tamamlandı' | 'Henüz yok') =>
    expect(byId(app, `lesson.part.${id}`).getByRole('img', { name: state })).toBeVisible();
  await byId(app, 'lesson.hint').click();
  await step(app, 'Silindir ya da Küp ekle');
  await byId(app, 'tool.addCylinder').click();
  for (const [axis, size] of [
    ['x', '35 cm'],
    ['y', '35 cm'],
    ['z', '4 cm'],
  ] as const) {
    await type(app, `object.size.${axis}`, size);
  }
  await part('oturak', 'Tamamlandı');
  await part('yukseklik', 'Henüz yok');
  // The hint belonged to the part that is there now.
  await expect(byId(app, 'lesson.hint')).toBeVisible();
  await type(app, 'object.position.z', '42 cm');
  await part('yukseklik', 'Tamamlandı');
  await byId(app, 'edit.undo').click();
  await part('yukseklik', 'Henüz yok');
  await byId(app, 'edit.redo').click();
  const [x, y] = (await getObjects(app)).at(-1)!.transform.position;

  await byId(app, 'tool.addCylinder').click();
  for (const axis of ['x', 'y']) await type(app, `object.size.${axis}`, '4 cm');
  await type(app, 'object.size.z', '42 cm');
  for (const [index, [aside, back]] of (
    [
      [0, 0.12],
      [-0.1, -0.06],
      [0.1, -0.06],
    ] as const
  ).entries()) {
    if (index > 0) await byId(app, 'tool.duplicate').click();
    await part('ayaklar', 'Henüz yok');
    await type(app, 'object.position.x', `${String(x + aside)} m`);
    await type(app, 'object.position.y', `${String(y + back)} m`);
  }
  await step(app, 'alıştırmasını tamamladın');
  expect(await getObjects(app)).toHaveLength(9);
});

test('an exercise can be begun again and shows an example', async ({ app }) => {
  await begin(app, '03b-tabure');
  await byId(app, 'tool.addCube').click();
  await byId(app, 'lesson.restart').click();
  await expect.poll(async () => (await getObjects(app)).length).toBe(5);
  await byId(app, 'lesson.doIt').click();
  await step(app, 'alıştırmasını tamamladın');
  expect(await getObjects(app)).toHaveLength(9);
});

const lessons = [
  ...['01-arayuz', '02-masa', '03-bardak', '04-ucak', '05-vazo', '06-isimlik', '07-lamba'],
  '08-kulube',
];
for (const lesson of lessons) {
  test(`lesson ${lesson} can be played to its end`, async ({ app }) => {
    await byId(app, 'tool.lessons').click();
    await byId(app, `lesson.start.${lesson}`).click();
    await playThrough(app);
    await step(app, 'tamamladın');
    await expect(byId(app, 'lesson.following')).toHaveCount(lesson === lessons.at(-1) ? 0 : 1);
  });
}

test('frames and panel follow the mode, the language, the level and the window', async ({
  app,
}) => {
  await begin(app, '03-bardak');
  await doSteps(app, 2);
  await expectInPlace(app);
  await byId(app, 'mode.edit').click();
  await step(app, 'Adım 4 ');
  await expectInPlace(app);
  await byId(app, 'lesson.doIt').click();
  await step(app, 'Adım 5 ');
  await switchLanguage(app, 'en');
  await expectInPlace(app);
  for (const change of ['level.switch', 'theme.switch']) {
    await byId(app, change).click();
    await expectInPlace(app);
  }
  await expect(byId(app, 'lesson.panel')).toContainText('Step 5 of 10');
  await expect(frame(app, 'tool.inset')).toBeVisible();
  await app.setViewportSize({ width: 1500, height: 900 });
  await expectInPlace(app);
  await switchLanguage(app, 'tr');

  // In the other mode the tool is not there: the frame shows the way back to it.
  await byId(app, 'mode.object').click();
  await expect(frame(app, 'mode.edit')).toBeVisible();
  await expectInPlace(app);
  await step(app, 'Adım 5 ');
});

test('another document ends a lesson, but not before the user agrees', async ({ app }) => {
  await begin(app, '02-masa');
  await doSteps(app, 2);
  const newFile = async () => {
    await byId(app, 'menu.file').click();
    await byId(app, 'menuItem.newFile').click();
  };
  await newFile();
  await byId(app, 'unsaved.cancel').click();
  await step(app, 'Adım 3 ');
  await newFile();
  await byId(app, 'unsaved.discard').click();
  await expect(byId(app, 'lesson.panel')).toHaveCount(0);
  await expect(app.locator('[data-highlight]')).toHaveCount(0);
});

test('what a step needs can be deleted, undone and built anew', async ({ app }) => {
  await begin(app, '02-masa');
  await doSteps(app, 5);
  await byId(app, 'tool.delete').click();
  await step(app, 'gereken nesne artık sahnede yok');
  await byId(app, 'lesson.restart').click();
  await expect(byId(app, 'lesson.panel')).not.toContainText('artık sahnede yok');
  expect(await getObjects(app)).toHaveLength(2);

  // Back beyond the beginning of the step and on another way: no history leads to the leg again.
  await byId(app, 'edit.undo').click();
  const [table] = await getObjects(app);
  const params = { objects: [table!.id], offset: [0.1, 0, 0] as [number, number, number] };
  await execute(app, { name: 'object.move', params });
  await byId(app, 'lesson.doIt').click();
  await step(app, 'baştan kurulur');
  expect(await getObjects(app)).toHaveLength(1);
  await byId(app, 'lesson.rebuild').click();
  await byId(app, 'unsaved.discard').click();
  await step(app, 'Adım 6 ');
  await expect(byId(app, 'lesson.rebuild')).toHaveCount(0);
  await byId(app, 'lesson.doIt').click();
  await step(app, 'Adım 7 ');
});

test('a lesson begins with the window of a new user, whatever was switched on', async ({ app }) => {
  for (const tool of ['tool.measure', 'nav.flat', 'tool.wireframe']) await byId(app, tool).click();
  await byId(app, 'view.front').click();
  await begin(app, '02-masa');
  for (const tool of ['tool.measure', 'nav.flat', 'tool.wireframe']) {
    await expect(byId(app, tool)).toHaveAttribute('aria-pressed', 'false');
  }
  expect((await getCamera(app)).flat).toBe(false);
  const cube = await inSight(app, [0, 0, 0.5]);
  await app.mouse.click(cube.x, cube.y);
  await step(app, 'Adım 2 ');
});

test('new shapes have the size that a lesson counts on, also from close by', async ({ app }) => {
  await begin(app, '03-bardak');
  const camera = await getCamera(app);
  await setCamera(app, { ...camera, distance: 0.6 });
  await byId(app, 'tool.addCylinder').click();
  expect((await getObjects(app)).at(-1)?.size).toEqual([1, 1, 1]);
  await byId(app, 'lesson.leave').click();
  await setCamera(app, { ...camera, distance: 0.6 });
  await byId(app, 'tool.addCylinder').click();
  expect((await getObjects(app)).at(-1)?.size[2]).toBeLessThan(0.1);
});

test('a lesson goes on where it was left, also after the program was closed', async ({ page }) => {
  await presetSettings(page);
  await page.goto('/');
  await waitForApp(page);
  await byId(page, 'tool.lessons').click();
  await byId(page, 'lesson.start.02-masa').click();
  await byId(page, 'lesson.panel').getByText('Adım 1 ').waitFor();
  const forward = byId(page, 'lesson.next').or(byId(page, 'lesson.doIt'));
  await forward.click();
  await byId(page, 'lesson.panel').getByText('Adım 2 ').waitFor();
  await forward.click();
  await byId(page, 'lesson.panel').getByText('Adım 3 ').waitFor();

  await page.reload();
  await waitForApp(page);
  // To the program this was a crash, so it offers the model first.
  await byId(page, 'recovery.remove').click();
  await byId(page, 'recovery.remove').click();
  await byId(page, 'tool.lessons').click();
  await byId(page, 'lesson.start.02-masa').click();
  await step(page, 'Adım 3 ');
});
