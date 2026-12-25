import { defineConfig } from '@playwright/test';
import { launchArgs } from './e2e/app';

// Its own port and Vite cache: `npm run dev` and `npm run tauri dev` can stay open meanwhile. The
// port depends on the folder, so that two copies of the repository can be tested at once.
const letters = [...import.meta.dirname.toLowerCase()];
// From 7000 to 9998 there is none that browsers refuse.
const port = 7000 + letters.reduce((sum, letter) => (sum * 31 + letter.charCodeAt(0)) % 2999, 7);
const url = `http://127.0.0.1:${String(port)}/`;

export default defineConfig({
  testDir: 'e2e',
  fullyParallel: true,
  workers: 4,
  timeout: 60_000,
  reporter: 'list',
  use: {
    baseURL: url,
    viewport: { width: 1280, height: 720 }, // the smallest supported window
    locale: 'tr-TR',
    contextOptions: { reducedMotion: 'reduce' },
    launchOptions: { args: launchArgs },
    screenshot: 'only-on-failure',
    trace: 'retain-on-failure',
  },
  webServer: {
    command: `node tools/lib/serve.mjs --name e2e --port ${String(port)}`,
    url,
    reuseExistingServer: false,
    timeout: 300_000, // it may have to build the WASM core first
    stdout: 'pipe',
  },
});
