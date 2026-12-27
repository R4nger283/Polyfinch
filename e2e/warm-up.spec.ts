import type { CDPSession, Page } from '@playwright/test';
import type { PolyfinchTestHook } from '../src/ui/testHook';
import { byId, getObjects, presetSettings, waitForApp, watchProblems } from './app';
import { expect, test } from './test';

const history = (app: Page) =>
  app.evaluate(() => {
    const { session } = (window as unknown as { __polyfinch: PolyfinchTestHook }).__polyfinch;
    return {
      ...session.steps(),
      modified: session.isModified(),
      objects: session.objects().length,
    };
  });

/** How many functions of the core the window itself has to translate meanwhile. */
async function translated(browser: CDPSession, app: Page, work: () => Promise<void>) {
  type Event = { name: string; pid: number; tid: number };
  const events: Event[] = [];
  const collect = ({ value }: { value: object[] }) => events.push(...(value as Event[]));
  browser.on('Tracing.dataCollected', collect);
  const includedCategories = ['disabled-by-default-v8.wasm.detailed'];
  await browser.send('Tracing.start', {
    transferMode: 'ReportEvents',
    traceConfig: { includedCategories },
  });
  await work();
  await app.evaluate(() =>
    (window as unknown as { __polyfinch: PolyfinchTestHook }).__polyfinch.whenIdle(),
  );
  const complete = new Promise((resolve) => browser.once('Tracing.tracingComplete', resolve));
  await browser.send('Tracing.end');
  await complete;
  browser.off('Tracing.dataCollected', collect);
  return events.filter(({ name }) => name === 'wasm.CompileLazy').length;
}

test('the first click does not have to wait for the core', async ({
  app,
  browser,
  browserName,
}) => {
  test.skip(browserName !== 'chromium', 'only Chromium tells what it compiles');
  // The thread that has prepared it is gone again, and the document knows nothing about it.
  await expect.poll(() => app.workers().length).toBe(0);
  expect(await history(app)).toEqual({ done: [], undone: [], modified: false, objects: 1 });

  const cdp = await browser.newBrowserCDPSession();
  const box = await byId(app, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('the 3D view is not on the screen');
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  const select = await translated(cdp, app, async () => {
    await app.mouse.click(box.x + 40, box.y + 40);
    await app.mouse.click(x, y);
  });
  expect(select, 'selecting').toBeLessThanOrEqual(5);

  // Proves that it would have been noticed: nothing has prepared this.
  const edit = await translated(cdp, app, () => app.keyboard.press('Tab'));
  expect(edit, 'editing').toBeGreaterThan(5);
});

const troubles = {
  'breaks off': `setTimeout(() => { throw new Error('gone'); }, 50);`,
  'has no core': `postMessage('RuntimeError: unreachable');`,
  'never answers': `setInterval(() => undefined, 50);`,
};
for (const [trouble, body] of Object.entries(troubles)) {
  test(`nobody notices a helper that ${trouble}`, async ({ page }) => {
    const problems = watchProblems(page);
    await page.route(/warmUpWorker/, (route) =>
      route.fulfill({ contentType: 'text/javascript', body }),
    );
    await presetSettings(page);
    await page.goto('/');
    await waitForApp(page);
    await expect.poll(() => page.workers().length).toBe(trouble === 'never answers' ? 1 : 0);
    const box = await byId(page, 'viewport.canvas').boundingBox();
    if (!box) throw new Error('the 3D view is not on the screen');
    await page.mouse.click(box.x + 40, box.y + 40);
    expect((await getObjects(page)).filter(({ selected }) => selected)).toEqual([]);
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
    expect((await getObjects(page)).filter(({ selected }) => selected)).toHaveLength(1);
    await expect(byId(page, 'screen.error')).toBeHidden();
    await expect(page.getByRole('dialog')).toBeHidden();
    await expect(page.getByRole('alert')).toBeHidden();
    expect(problems).toEqual([]);
  });
}
