import { readFile } from 'node:fs/promises';
import type { Page } from '@playwright/test';
import {
  byId,
  execute,
  getCamera,
  getObjects,
  getPlatform,
  pagePoint,
  presetSettings,
  setCamera,
  settle,
  waitForApp,
} from './app';
import { expect, test } from './test';

/** Saves the report that is on the screen and gives what is in the file. */
async function saveReport(page: Page): Promise<{ name: string; text: string }> {
  const download = page.waitForEvent('download');
  await byId(page, 'report.save').click();
  const file = await download;
  return { name: file.suggestedFilename(), text: await readFile(await file.path(), 'utf8') };
}

const objectNames = async (page: Page) =>
  (await getObjects(page)).map(({ name }) => name.custom ?? name.key);

/** The corners of everything that lies outside of the 3D view. */
async function outsideOfView(page: Page): Promise<string[]> {
  const view = await byId(page, 'viewport.canvas').boundingBox();
  if (!view) throw new Error('The 3D view is not on the screen.');
  const outside: string[] = [];
  for (const { name, boundsMin, boundsMax } of await getObjects(page)) {
    for (let corner = 0; corner < 8; corner++) {
      const at = boundsMin.map((low, axis) => (corner & (1 << axis) ? boundsMax[axis] : low));
      const { x, y } = await pagePoint(page, at.map(Number));
      const isInside =
        x > view.x && x < view.x + view.width && y > view.y && y < view.y + view.height;
      if (!isInside) outside.push(`${name.custom ?? name.key}: ${at.join(' ')}`);
    }
  }
  return outside;
}

test('Ctrl + F1 tells the version and leads to the licences', async ({ app }) => {
  await app.keyboard.press('Control+F1');
  await expect(byId(app, 'about.version')).toHaveText(/^Sürüm \d+\.\d+\.\d+$/);
  await byId(app, 'about.licences').click();
  const licences = byId(app, 'dialog.licences');
  await expect(licences).toContainText('Rust standard library');
  await expect(licences).toContainText('Yazı tipi');

  await byId(app, 'licences.search').fill('THREE');
  await expect(byId(app, 'licences.package')).toHaveCount(1);
  await byId(app, 'licences.package').click();
  await expect(byId(app, 'licences.text')).toContainText('three.js authors');
  await expect(licences).toContainText('https://github.com/mrdoob/three.js');

  // Back and Esc lead to the list first, which has kept its filter.
  await app.keyboard.press('Escape');
  await expect(byId(app, 'licences.search')).toHaveValue('THREE');
  await byId(app, 'licences.search').fill('böyle bir şey yok');
  await expect(licences).toContainText('Bu süzgece uyan yazılım yok');
  await byId(app, 'licences.back').click();
  await expect(byId(app, 'dialog.about')).toBeVisible();
  await app.keyboard.press('Escape');
  await expect(app.getByRole('dialog')).toHaveCount(0);
});

test('the help menu has both windows', async ({ app }) => {
  for (const id of ['about', 'report']) {
    await byId(app, 'menu.help').click();
    await byId(app, `menuItem.${id}`).click();
    await expect(byId(app, `dialog.${id}`)).toBeVisible();
    await app.keyboard.press('Escape');
  }
});

test('Ctrl + F2 shows the report first, and saves exactly that', async ({ app, browserName }) => {
  await byId(app, 'tool.addSphere').click();
  await byId(app, 'edit.undo').click();
  // The platform writes this to the console as well, so not as an error.
  await (
    await getPlatform(app)
  ).evaluate((platform) => {
    platform.log('info', 'Looked at C:\\Users\\Ayşe Nur\\Masa.polyfinch: fine');
  });

  await app.keyboard.press('Control+F2');
  const report = byId(app, 'report.text');
  await expect(report).toContainText('object.add\nundo object.add');
  await expect(report).toContainText('language: tr');
  const card = browserName === 'chromium' ? /Ekran kartı: .*SwiftShader/ : /Ekran kartı: \S/;
  await expect(report).toContainText(card);
  await expect(report).toContainText('Looked at <path>: fine');
  await expect(report).not.toContainText('Ayşe');

  const { name, text } = await saveReport(app);
  expect(name).toMatch(/^polyfinch-hata-raporu-\d{4}-\d\d-\d\d\.txt$/);
  expect(text).toBe(await report.textContent());
  await expect(byId(app, 'report.result')).toHaveText(`Kaydedildi: ${name}`);
});

test('says what to do when the report cannot be saved', async ({ app }) => {
  await (
    await getPlatform(app)
  ).evaluate((platform) => {
    // A mistake of the user, not of the program: it must not end up as an error in the console.
    platform.log = () => undefined;
    platform.saveFile = () =>
      Promise.reject(Object.assign(new Error('full'), { code: 'file.diskFull' }));
  });
  await app.keyboard.press('Control+F2');
  await byId(app, 'report.save').click();
  await expect(byId(app, 'report.result')).toHaveRole('alert');
});

test('the crash screen offers the report, with what has happened', async ({ page }) => {
  await presetSettings(page, { language: 'en' });
  await page.addInitScript(() => {
    HTMLCanvasElement.prototype.getContext = () => null;
    OffscreenCanvas.prototype.getContext = () => null;
  });
  await page.goto('/');
  await byId(page, 'error.report').click();
  const { name, text } = await saveReport(page);
  expect(name).toMatch(/^polyfinch-problem-report-/);
  expect(text).toContain('Problem: [gpu] ');
  expect(text).toContain('Graphics card: unknown');
  await page.keyboard.press('Escape');
  await expect(byId(page, 'screen.error')).toBeVisible();
  await expect(byId(page, 'dialog.report')).toHaveCount(0);
});

test('an example opens as a copy without a file, after asking about unsaved work', async ({
  app,
}) => {
  await byId(app, 'tool.addSphere').click();
  await app.keyboard.press('F4');
  for (const id of ['table', 'breakfast', 'house', 'rocket']) {
    const picture = byId(app, `welcome.example.${id}`).locator('img');
    await expect(picture).toHaveJSProperty('naturalWidth', 256);
  }
  await byId(app, 'welcome.example.rocket').click();
  await expect(byId(app, 'dialog.unsaved')).toBeVisible();
  await byId(app, 'unsaved.discard').click();
  await expect.poll(() => objectNames(app)).toContain('Burun');
  await expect(byId(app, 'project.name')).toHaveText('Roket');

  // Saving asks for a place, as for every new model.
  const download = app.waitForEvent('download');
  await app.keyboard.press('Control+s');
  expect((await download).suggestedFilename()).toBe('Roket.polyfinch');
});

test('an example speaks the language of the user', async ({ page }) => {
  await presetSettings(page, { language: 'en', theme: 'light', showWelcome: true });
  await page.goto('/');
  await byId(page, 'welcome.example.house').click();
  await expect(byId(page, 'project.name')).toHaveText('Little house');
  expect(await objectNames(page)).toContain('Chimney');
});

for (const [id, name] of [
  ['table', 'Masa ve sandalyeler'],
  ['breakfast', 'Kahve ve çörek'],
  ['house', 'Küçük ev'],
  ['rocket', 'Roket'],
] as const) {
  test(`all of the example "${id}" can be seen, wherever the view was before`, async ({ app }) => {
    await setCamera(app, { ...(await getCamera(app)), target: [30, -20, 5], distance: 0.4 });
    await app.keyboard.press('F4');
    await byId(app, `welcome.example.${id}`).click();
    await expect(byId(app, 'project.name')).toHaveText(name);
    await settle(app);
    expect(await outsideOfView(app)).toEqual([]);
  });
}

test('a newer version waits in "About" and closes only with the consent of the user', async ({
  app,
}) => {
  const offer = (found: object) =>
    app.evaluate((value) => {
      localStorage.setItem('polyfinch.update', value);
    }, JSON.stringify(found));
  await offer({ kind: 'offline' });
  await app.keyboard.press('Control+F1');
  const note = byId(app, 'about.update');
  await expect(note).toBeEmpty();
  await byId(app, 'about.search').click();
  await expect(note).toContainText('Sunucuya ulaşılamadı');

  await offer({ kind: 'upToDate' });
  await byId(app, 'about.search').click();
  await expect(note).toHaveText('En yeni sürümü kullanıyorsun.');

  await offer({ kind: 'ready', version: '9.9.9' });
  await byId(app, 'about.search').click();
  await expect(note).toHaveText('9.9.9 sürümü hazır. Programı kapatınca kurulacak.');
  await expect(byId(app, 'about.search')).toHaveCount(0);

  // The model in the window has never been saved.
  await app.keyboard.press('Escape');
  await execute(app, {
    name: 'object.add',
    params: { shape: { kind: 'cube', size: 1 }, position: [3, 0, 0] },
  });
  await app.keyboard.press('Control+F1');
  await byId(app, 'about.restart').click();
  await byId(app, 'unsaved.cancel').click();
  await app.keyboard.press('Control+F1');
  await expect(byId(app, 'about.restart')).toBeVisible();
});

test('a version that was not installed is told at the next start, with the way to it', async ({
  app,
}) => {
  // Otherwise the search that follows soon would have the last word in "About".
  await app.keyboard.press('F9');
  await byId(app, 'settings.automaticUpdates.false').check({ force: true });
  await app.evaluate(() => {
    const missed = { version: '9.9.9', noPassword: true };
    localStorage.setItem('polyfinch.updateState', JSON.stringify({ byHand: true, missed }));
  });
  await app.reload();
  await waitForApp(app);
  const strip = app.getByRole('status').filter({ hasText: 'parola girilmedi' });
  await expect(strip).toHaveText(/^9\.9\.9 sürümü kurulmadı/);
  // One line: a taller strip would push the 3D view while somebody is working in it.
  expect((await strip.boundingBox())?.height).toBeLessThanOrEqual(32);

  await app.keyboard.press('Control+F1');
  await expect(byId(app, 'about.update')).toHaveText(/^9\.9\.9 sürümü kurulmadı/);
  await expect(byId(app, 'about.search')).toBeVisible();
  await app.keyboard.press('Escape');

  // It does not come by itself here, so the settings must not promise that.
  await app.keyboard.press('F9');
  await expect(byId(app, 'dialog.settings')).toContainText('bilgisayarının parolası sorulur');
  await expect(byId(app, 'dialog.settings')).not.toContainText('programı kapatınca kurulur');
});

test('new versions can be switched off, and that is remembered', async ({ app }) => {
  await app.keyboard.press('F9');
  await byId(app, 'settings.automaticUpdates.false').check({ force: true });
  await expect
    .poll(() => app.evaluate(() => localStorage.getItem('polyfinch.settings')))
    .toContain('"automaticUpdates": false');
});
