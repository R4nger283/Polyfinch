/**
 * The browser side of src/platform with a real file chooser, download and database. It also shows
 * how other tests supply and catch files. Nothing here depends on buttons of the interface.
 */
import { readFile } from 'node:fs/promises';
import type { Page } from '@playwright/test';
import { getPlatform, waitForApp } from './app';
import { expect, test } from './test';

const filters = [{ label: 'Polyfinch', extensions: ['polyfinch'] }];
const chair = { name: 'şişe.polyfinch', mimeType: '', buffer: Buffer.from([1, 2, 3]) };

async function reload(app: Page) {
  await app.reload();
  await waitForApp(app);
}

test('a chosen file is opened, saved as a download and remembered', async ({ app }) => {
  const chooser = app.waitForEvent('filechooser');
  const opened = (await getPlatform(app)).evaluate(async (platform, filters) => {
    const opened = await platform.openFile({ title: '', filters });
    if (opened) await platform.recentFiles.add(opened.file);
    return opened && { name: opened.file.name, bytes: [...opened.bytes] };
  }, filters);
  await (await chooser).setFiles(chair);
  expect(await opened).toEqual({ name: 'şişe.polyfinch', bytes: [1, 2, 3] });

  const download = app.waitForEvent('download');
  await (
    await getPlatform(app)
  ).evaluate(async (platform) => {
    const [recent] = await platform.recentFiles.list();
    if (recent) await platform.saveFile(recent.file, Uint8Array.of(4, 5));
  });
  const saved = await download;
  expect(saved.suggestedFilename()).toBe('şişe.polyfinch');
  expect([...(await readFile(await saved.path()))]).toEqual([4, 5]);

  await reload(app);
  const remembered = await (
    await getPlatform(app)
  ).evaluate(async (platform) => {
    const files = await platform.recentFiles.list();
    return Promise.all(files.map(async ({ file }) => [...(await platform.readFile(file)).bytes]));
  });
  expect(remembered).toEqual([[4, 5]]);
});

test('files can be dropped on the page', async ({ app }) => {
  const platform = await getPlatform(app);
  const seen = await platform.evaluate(async (platform) => {
    const seen: unknown[] = [];
    const dropped = new Promise<void>((resolve) => {
      platform.onFileDrop({
        onHover: (isOver) => void seen.push(isOver),
        onDrop: (files) => {
          seen.push(files.map((file) => file.name));
          resolve();
        },
      });
    });
    const dataTransfer = new DataTransfer();
    dataTransfer.items.add(new File([Uint8Array.of(1)], 'model.stl'));
    for (const type of ['dragenter', 'dragover', 'drop']) {
      const event = new DragEvent(type, { dataTransfer, bubbles: true, cancelable: true });
      document.body.dispatchEvent(event);
      if (type !== 'dragenter') seen.push(event.defaultPrevented);
    }
    await dropped;
    return seen;
  });
  expect(seen).toEqual([true, true, false, true, ['model.stl']]);
});

test('unsaved work is offered after the page is gone, but not to a second page', async ({
  app,
  context,
}) => {
  const listWork = async (page: Page) =>
    (await getPlatform(page)).evaluate(async ({ recovery }) => {
      const entries = await recovery.list();
      return Promise.all(
        entries.map(async (entry) => {
          const { autosave, journal } = await recovery.read(entry);
          return { name: entry.name, autosave: autosave && [...autosave], journal };
        }),
      );
    });

  await (
    await getPlatform(app)
  ).evaluate(async ({ recovery }) => {
    await recovery.start({ name: 'chair', file: null });
    await recovery.appendJournal('0');
    await recovery.writeAutosave(Uint8Array.of(7));
    await recovery.appendJournal('1');
  });
  const second = await context.newPage();
  await second.goto('/');
  await waitForApp(second);
  expect(await listWork(second)).toEqual([]);

  await reload(app);
  expect(await listWork(app)).toEqual([{ name: 'chair', autosave: [7], journal: ['1'] }]);
});

test('the browser asks before leaving only while there are unsaved changes', async ({ app }) => {
  const questions: string[] = [];
  app.on('dialog', (dialog) => {
    questions.push(dialog.type());
    void dialog.accept();
  });
  const setTitle = async (unsaved: boolean) => {
    // Browsers do not ask on behalf of a page that nobody has touched.
    await app.locator('body').click({ position: { x: 640, y: 5 } });
    await (
      await getPlatform(app)
    ).evaluate((platform, unsaved) => {
      platform.setTitle({ name: 'chair', unsaved });
    }, unsaved);
  };

  await setTitle(true);
  await expect(app).toHaveTitle('*chair - Polyfinch');
  await reload(app);
  expect(questions).toEqual(['beforeunload']);

  await setTitle(true);
  await setTitle(false);
  await reload(app);
  expect(questions).toEqual(['beforeunload']);
});

test('closing asks the listeners, which a test can do without a window', async ({ app }) => {
  const platform = await getPlatform(app);
  const answers = await platform.evaluate(async (platform) => {
    const first = await platform.requestClose();
    const stop = platform.onCloseRequest(() => 'stay');
    const second = await platform.requestClose();
    stop();
    return [first, second];
  });
  expect(answers).toEqual(['close', 'stay']);
});
