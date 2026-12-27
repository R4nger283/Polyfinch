import { readFile } from 'node:fs/promises';
import type { Page } from '@playwright/test';
import type { Lesson } from '../src/tutorial/types';
import { lessonProblems } from '../src/tutorial/validate';
import { byId, pagePoint } from './app';
import { expect, test } from './test';

const panel = (app: Page) => byId(app, 'recorder.panel');
const steps = (app: Page) => panel(app).getByRole('listitem');

const near = (value: number): unknown => expect.closeTo(value, 1);

async function saveDraft(app: Page): Promise<Lesson> {
  const download = app.waitForEvent('download');
  await byId(app, 'recorder.save').click();
  const file = await download;
  expect(file.suggestedFilename()).toBe('lesson.json');
  await expect(app.getByRole('status').getByText('Kaydedildi: lesson.json')).toBeVisible();
  return JSON.parse(await readFile(await file.path(), 'utf8')) as Lesson;
}

test('beginners do not meet the recorder', async ({ app }) => {
  await app.keyboard.press('F8');
  await expect(panel(app)).toHaveCount(0);
  await byId(app, 'menu.help').click();
  await expect(byId(app, 'menuItem.lessons')).toBeVisible();
  await expect(byId(app, 'menuItem.recordLesson')).toHaveCount(0);
});

test.describe('for authors', () => {
  test.use({ settings: { level: 'advanced' } });

  test('turns work with the mouse and the keyboard into the draft of a lesson', async ({ app }) => {
    await byId(app, 'menu.help').click();
    await byId(app, 'menuItem.recordLesson').click();
    await expect(panel(app)).toContainText('Kaydediliyor');
    await expect(panel(app)).toContainText('Şimdi dersin sonundaki modeli yap');
    // It leaves the buttons for the camera and the switch below it free.
    const box = await panel(app).boundingBox();
    const [showAll, device] = [
      await byId(app, 'nav.showAll').boundingBox(),
      await byId(app, 'nav.device').boundingBox(),
    ];
    expect(box!.x + box!.width).toBeLessThan(showAll!.x);
    expect(box!.y + box!.height).toBeLessThan(device!.y);

    // Two drags of the same cube. The second begins beside the arrows that it has by then.
    for (const [from, to] of [
      [
        [0, 0, 1],
        [0.8, -0.6, 1],
      ],
      [
        [0.45, -0.95, 1],
        [0.85, 0.05, 1],
      ],
    ] as const) {
      const [a, b] = [await pagePoint(app, [...from]), await pagePoint(app, [...to])];
      await app.mouse.move(a.x, a.y);
      await app.mouse.down();
      await app.mouse.move(b.x, b.y, { steps: 4 });
      await app.mouse.up();
    }
    await expect(steps(app)).toHaveText(['1Taşı']);
    await app.keyboard.press('Shift+3');
    await expect(steps(app)).toHaveText(['1Taşı', '2Silindir']);
    await app.keyboard.press('Shift+4');
    await app.keyboard.press('Control+z');
    await expect(steps(app)).toHaveCount(2);
    const height = byId(app, 'object.size.z');
    await height.fill('70 cm');
    await height.press('Enter');
    await expect(steps(app)).toHaveCount(3);

    // What happens after the end does not count any more.
    await app.keyboard.press('Escape');
    await byId(app, 'recorder.toggle').click();
    await expect(panel(app)).toContainText('Kayıt bitti');
    await byId(app, 'tool.addCube').click();
    await expect(steps(app)).toHaveCount(3);

    const lesson = await saveDraft(app);
    expect(lessonProblems(lesson, { isDraft: true })).toEqual([]);
    expect(lesson).toMatchObject({ $schema: '../schema.json', kind: 'tip', level: 'basic' });
    expect(lesson.steps).toMatchObject([
      {
        highlight: ['tool.move', 'viewport.canvas'],
        complete: { type: 'scene', check: 'object.place', target: '@start' },
        auto: [
          { name: 'selection.set', params: { objects: ['@start'] } },
          {
            name: 'object.setPosition',
            params: { object: '@start', position: [near(1.2), near(0.4), near(0)] },
          },
        ],
      },
      { highlight: ['tool.addCylinder'], complete: { bind: 'silindir' } },
      {
        highlight: ['object.size.z'],
        complete: { check: 'object.size', target: '@silindir', where: { z: {} } },
      },
    ]);

    await byId(app, 'recorder.close').click();
    await expect(panel(app)).toHaveCount(0);
    // The key begins a new one.
    await app.keyboard.press('F8');
    await expect(panel(app)).toContainText('Bu sahne yeni bir belge değil');
  });

  test('writes a lesson down while it is played, and copies it', async ({
    app,
    context,
    browserName,
  }) => {
    test.skip(browserName !== 'chromium', 'only Chromium lets a test read the clipboard');
    await context.grantPermissions(['clipboard-read', 'clipboard-write']);
    await app.keyboard.press('F8');
    await byId(app, 'tool.lessons').click();
    await byId(app, 'lesson.start.03-bardak').click();
    for (let index = 1; index < 10; index += 1) {
      const counter = byId(app, 'lesson.panel').getByText(/^Adım \d+/);
      await expect(counter).toContainText(`Adım ${String(index)} `);
      await byId(app, 'lesson.doIt').click();
    }
    await expect(steps(app)).toHaveCount(9);
    // Both panels have their place beside each other in the smallest window.
    const [lessonBox, recorderBox] = [
      await byId(app, 'lesson.panel').boundingBox(),
      await panel(app).boundingBox(),
    ];
    expect(lessonBox!.x + lessonBox!.width).toBeLessThan(recorderBox!.x);

    await byId(app, 'recorder.copy').click();
    await expect(byId(app, 'recorder.copy')).toHaveText('Kopyalandı');
    const text = await app.evaluate(() => navigator.clipboard.readText());
    const lesson = JSON.parse(text) as Lesson;
    expect(lessonProblems(lesson, { isDraft: true })).toEqual([]);
    expect(lesson).toMatchObject({ kind: 'guided' });
  });
});
