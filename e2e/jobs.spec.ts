import type { Page } from '@playwright/test';
import { byId, getObjects, undo, type AppWindow } from './app';
import { expect, test } from './test';

/** 32 000 triangles: enough for a worker, and still quick. */
function largeStl(): Buffer {
  const side = 128;
  const triangles = 2 * side * side;
  const file = Buffer.alloc(84 + 50 * triangles);
  file.writeUInt32LE(triangles, 80);
  let at = 84;
  const write = (corners: [number, number][]) => {
    at += 12;
    for (const [x, y] of corners) {
      for (const value of [x, y, Math.sin(x / 9) * Math.cos(y / 9) * 8]) {
        at = file.writeFloatLE(value, at);
      }
    }
    at += 2;
  };
  for (let y = 0; y < side; y += 1) {
    for (let x = 0; x < side; x += 1) {
      write([
        [x, y],
        [x + 1, y],
        [x + 1, y + 1],
      ]);
      write([
        [x, y],
        [x + 1, y + 1],
        [x, y + 1],
      ]);
    }
  }
  return file;
}

const choose = async (app: Page, entry: string) => {
  await byId(app, 'menu.file').click();
  await byId(app, `menuItem.${entry}`).click();
};

async function give(app: Page, entry: 'importFile' | 'openFile', name: string, buffer: Buffer) {
  const chooser = app.waitForEvent('filechooser');
  await choose(app, entry);
  await (await chooser).setFiles({ name, mimeType: '', buffer });
}

/** Keeps the worker from starting until the test lets it. */
async function holdWorker(app: Page): Promise<() => void> {
  let letGo = () => undefined as void;
  const gate = new Promise<void>((resolve) => (letGo = resolve));
  await app.route(/session\/worker\.ts/, async (route) => {
    await gate;
    await route.continue();
  });
  return letGo;
}

const steps = (app: Page) =>
  app.evaluate(() => (window as AppWindow).__polyfinch.session.steps().done);

/** The project file of a scene with a large grid. */
async function largeProject(app: Page): Promise<Buffer> {
  const bytes = await app.evaluate(async () => {
    const { session } = (window as AppWindow).__polyfinch;
    const before = session.snapshot();
    session.loadTestGrid?.(200);
    const file = await session.jobs.tighten(session.snapshot());
    const loose = session.snapshot();
    session.open(before);
    return { file: [...file], isLarge: loose.length > 512 * 1024 };
  });
  expect(bytes.isLarge).toBe(true);
  return Buffer.from(bytes.file);
}

test('a large import waits in front of everything, and can be called off', async ({ app }) => {
  const letGo = await holdWorker(app);
  const before = await getObjects(app);
  await give(app, 'importFile', 'tarama.stl', largeStl());
  const waiting = byId(app, 'dialog.job');
  await expect(waiting).toContainText('İçe aktarılıyor: tarama.stl');
  await expect(byId(app, 'job.progress')).toBeVisible();

  // Nothing else happens meanwhile, not even with the keyboard.
  await app.keyboard.press('Delete');
  await app.keyboard.press('Control+d');
  expect(await getObjects(app)).toEqual(before);

  await byId(app, 'job.cancel').click();
  await expect(waiting).toBeHidden();
  letGo();
  await app.waitForTimeout(300);
  expect([await getObjects(app), await steps(app)]).toEqual([before, []]);
  await expect(byId(app, 'dialog.import')).toBeHidden();
  await expect(app.getByRole('status')).toHaveText('');
});

test('a large file arrives through a worker, and its unit can be changed', async ({ app }) => {
  const workers: string[] = [];
  app.on('worker', (worker) => workers.push(worker.url()));
  await give(app, 'importFile', 'tarama.stl', largeStl());
  await expect(byId(app, 'import.size')).toContainText('12,8 cm');
  expect(workers).toHaveLength(1);
  await byId(app, 'import.unit.centimetre').check({ force: true });
  await expect(byId(app, 'import.size')).toContainText('1,28 m');
  // The same worker was still there, and the window has the focus again where it was.
  expect(workers).toHaveLength(1);
  await byId(app, 'import.keep').click();
  expect(await steps(app)).toEqual(['object.import']);
  await undo(app);
  expect(await getObjects(app)).toHaveLength(1);
});

test('a large project opens and is saved', async ({ app }) => {
  const file = await largeProject(app);
  await give(app, 'openFile', 'arazi.polyfinch', file);
  await expect(byId(app, 'project.name')).toHaveText('arazi');
  const opened = await getObjects(app);
  const [grid] = opened.map(({ id }) => id);
  await app.evaluate((id) => {
    const { session } = (window as AppWindow).__polyfinch;
    session.execute({ name: 'object.move', params: { objects: [id], offset: [1, 0, 0] } });
  }, grid as number);
  const download = app.waitForEvent('download');
  await app.keyboard.press('Control+s');
  await download;
  await expect(app.getByRole('status')).toHaveText('Kaydedildi: arazi');
});

test('the user can go on while a large file is being written', async ({ app }) => {
  const letGo = await holdWorker(app);
  await app.evaluate(() => (window as AppWindow).__polyfinch.session.loadTestGrid?.(200));
  await choose(app, 'exportFile');
  await byId(app, 'export.target.program').check({ force: true });
  await byId(app, 'export.format.obj').check({ force: true });
  await byId(app, 'export.write').click();
  const note = byId(app, 'job.note');
  await expect(note).toContainText('Dışa aktarılıyor: ');

  const count = (await getObjects(app)).length;
  await byId(app, 'tool.addCube').click();
  expect(await getObjects(app)).toHaveLength(count + 1);

  const download = app.waitForEvent('download');
  letGo();
  await download;
  await expect(note).toBeHidden();
  await expect(app.getByRole('status')).toContainText('Dışa aktarıldı: ');
});

test('a crash in the middle is explained and changes nothing', async ({ app }) => {
  await app.route(/session\/worker\.ts/, (route) =>
    route.fulfill({
      contentType: 'text/javascript',
      body: `self.onmessage = () => postMessage({ kind: 'crashed', detail: 'unreachable' });
             postMessage({ kind: 'ready' });`,
    }),
  );
  const before = await getObjects(app);
  await give(app, 'importFile', 'tarama.stl', largeStl());
  await expect(app.getByRole('status')).toContainText('Bu iş yarıda kaldı');
  expect([await getObjects(app), await steps(app)]).toEqual([before, []]);
});

test('without a worker the window does the work itself', async ({ app }) => {
  await app.route(/session\/worker\.ts/, (route) =>
    route.fulfill({
      contentType: 'text/javascript',
      body: `postMessage({ kind: 'crashed', detail: 'no core' });`,
    }),
  );
  await give(app, 'importFile', 'tarama.stl', largeStl());
  await expect(byId(app, 'import.size')).toContainText('12,8 cm');
});
