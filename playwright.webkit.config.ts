import { defineConfig } from '@playwright/test';
import chromium from './playwright.config';

/** The same tests in the engine that draws the window in Linux and macOS. */
export default defineConfig(chromium, {
  use: { browserName: 'webkit', launchOptions: { args: [] }, trace: 'off' },
});
