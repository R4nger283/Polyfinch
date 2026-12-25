import { test as base, expect, type Page } from '@playwright/test';
import { type AppSettings, presetSettings, waitForApp, watchProblems } from './app';

interface Fixtures {
  /** What the settings file contains when the app opens; the rest has its default. */
  settings: Partial<AppSettings>;
  /** The opened app. A console error or a request to another server fails the test. */
  app: Page;
}

export const test = base.extend<Fixtures>({
  settings: [{}, { option: true }],
  app: async ({ page, settings, baseURL }, provide) => {
    const problems = watchProblems(page);
    const outside: string[] = [];
    const check = (address: string) => {
      const url = new URL(address);
      const isLocal = url.host === new URL(baseURL ?? '').host;
      if (!isLocal && !['data:', 'blob:'].includes(url.protocol)) outside.push(address);
    };
    page.context().on('request', (request) => {
      check(request.url());
    });
    page.on('websocket', (socket) => {
      check(socket.url());
    });

    await presetSettings(page, settings);
    await page.goto('/');
    await waitForApp(page);
    await provide(page);

    expect(problems, 'errors on the page').toEqual([]);
    expect(outside, 'requests to other servers (rule 8: no network)').toEqual([]);
  },
});

export { expect };
