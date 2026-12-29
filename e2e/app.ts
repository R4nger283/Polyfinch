/**
 * What the tests here need to open the app and to look at it.
 */
import type { JSHandle, Locator, Page } from '@playwright/test';
import type { Platform } from '../src/platform/types.ts';
import type { Command, CoreSession } from '../src/session/types.ts';
import { project } from '../src/viewport/camera.ts';
import type { CameraState, Navigation, Viewport, ViewSide } from '../src/viewport/types.ts';

export interface AppSettings {
  language: 'tr' | 'en';
  theme: 'dark' | 'light';
  level: 'basic' | 'advanced';
  navigation: Navigation;
  /** False: the questions of the first start come up. */
  introduced: boolean;
  showWelcome: boolean;
}

/** The hook that `window.__polyfinch` offers in development builds. */
interface TestHook {
  session: CoreSession;
  viewport: Viewport;
  whenIdle(): Promise<void>;
}
export type AppWindow = typeof globalThis & { __polyfinch: TestHook };

export const defaultSettings: AppSettings = {
  language: 'tr',
  theme: 'dark',
  level: 'basic',
  navigation: 'mouse',
  introduced: true,
  showWelcome: false,
};

/** Draw in software, always: every computer then produces the same picture. */
export const launchArgs = ['--use-angle=swiftshader', '--enable-unsafe-swiftshader'];

/** Opens a list of our own (`Select.tsx`) and chooses something. */
export async function chooseFrom(page: Page, tutorialId: string, value: string): Promise<void> {
  await byId(page, tutorialId).click();
  await byId(page, `${tutorialId}.${value}`).click();
}

export const byId = (page: Page, tutorialId: string): Locator =>
  page.locator(`[data-tutorial-id="${tutorialId}"]`);

/** Must be called before the page is opened. Settings that the app saved itself win on reload. */
export function presetSettings(page: Page, settings: Partial<AppSettings> = {}): Promise<unknown> {
  const contents = JSON.stringify({ version: 1, ...defaultSettings, ...settings });
  return page.addInitScript((value) => {
    if (localStorage.getItem('polyfinch.settings') === null) {
      localStorage.setItem('polyfinch.settings', value);
    }
  }, contents);
}

/** Collects everything the page complains about, from the moment of the call. */
export function watchProblems(page: Page): string[] {
  // Chromium and WebKit.
  const cancelled = ['net::ERR_ABORTED', 'Load request cancelled'];
  const problems: string[] = [];
  page.on('console', (message) => {
    if (message.type() !== 'error') return;
    const { url, lineNumber } = message.location();
    problems.push(`konsol: ${message.text()}${url ? ` (${url}:${lineNumber})` : ''}`);
  });
  page.on('pageerror', (error) => problems.push(`hata: ${error.stack ?? error.message}`));
  page.on('requestfailed', (request) => {
    const reason = request.failure()?.errorText ?? '';
    // A reload cancels what was still loading; that is not a problem of the app.
    if (cancelled.includes(reason)) return;
    problems.push(`istek: ${request.url()} ${reason}`);
  });
  return problems;
}

/**
 * Waits until the app has drawn everything it wants to draw. Fails with the text of the app's
 * own error screen when that is what came up.
 */
export async function waitForApp(page: Page, timeout = 30_000): Promise<void> {
  const errorScreen = byId(page, 'screen.error');
  const started = page.waitForFunction(() => '__polyfinch' in window, undefined, { timeout });
  const failed = errorScreen.waitFor({ state: 'visible', timeout });
  try {
    await Promise.any([started, failed]);
  } catch {
    throw new Error(
      `Uygulama ${timeout / 1000} saniyede açılmadı: ne window.__polyfinch geldi ne hata ekranı.`,
    );
  } finally {
    // The one that lost the race ends later, when the page closes; nobody listens to it then.
    started.catch(() => undefined);
    failed.catch(() => undefined);
  }
  if (await errorScreen.isVisible()) {
    throw new Error(`Uygulama hata ekranını gösteriyor: ${await errorScreen.innerText()}`);
  }
  await settle(page);
}

/** Where a point of the model appears, in CSS pixels of the page. */
export async function pagePoint(page: Page, point: readonly number[]): Promise<Point> {
  const box = await byId(page, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('3D görünüm (viewport.canvas) ekranda değil.');
  const place = project(await getCamera(page), box, [point[0] ?? 0, point[1] ?? 0, point[2] ?? 0]);
  if (!place) throw new Error('Nokta kameranın arkasında kalıyor.');
  return { x: box.x + place.x, y: box.y + place.y };
}

/**
 * The very `platform` object that the app uses: `(await getPlatform(page)).evaluate((platform) => …)`.
 * Replacing one of its methods there makes the app see a full disk or a cancelled dialog.
 * Only with a development server, which serves every module under its own address.
 */
/** The way a user does it: in the settings window, which it closes again. */
export async function switchLanguage(page: Page, language: AppSettings['language']): Promise<void> {
  await page.keyboard.press('F9');
  await byId(page, `settings.language.${language}`).locator('..').click();
  await page.keyboard.press('Escape');
  await byId(page, 'dialog.settings').waitFor({ state: 'detached' });
}

export const getPlatform = (page: Page): Promise<JSHandle<Platform>> =>
  page.evaluateHandle("import('/src/platform/index.ts').then((module) => module.platform)");

/** Waits for fonts and for every requested frame. */
export async function settle(page: Page): Promise<void> {
  await page.evaluate(async () => {
    await document.fonts.ready;
    await (window as unknown as AppWindow).__polyfinch.whenIdle();
  });
}

export const getCamera = (page: Page): Promise<CameraState> =>
  page.evaluate(() => (window as unknown as AppWindow).__polyfinch.viewport.getCamera());

export async function setCamera(page: Page, camera: CameraState): Promise<void> {
  await page.evaluate(
    (next) => (window as unknown as AppWindow).__polyfinch.viewport.setCamera(next),
    camera,
  );
  await settle(page);
}

export async function viewFrom(page: Page, side: ViewSide): Promise<void> {
  await page.evaluate(
    (next) => (window as unknown as AppWindow).__polyfinch.viewport.viewFrom(next),
    side,
  );
  await settle(page);
}

export const getObjects = (page: Page): Promise<ReturnType<CoreSession['objects']>> =>
  page.evaluate(() => (window as unknown as AppWindow).__polyfinch.session.objects());

/** What is selected of the object that is being edited; null outside of the editing mode. */
export const getEditInfo = (page: Page): Promise<ReturnType<CoreSession['editInfo']>> =>
  page.evaluate(() => (window as unknown as AppWindow).__polyfinch.session.editInfo());

/** Carries out one command, as a tool of the app would, and waits until it is on the screen. */
export async function execute(page: Page, command: Command): Promise<void> {
  await page.evaluate(
    (next) => (window as unknown as AppWindow).__polyfinch.session.execute(next),
    command,
  );
  await settle(page);
}

export async function undo(page: Page): Promise<void> {
  await page.evaluate(() => (window as unknown as AppWindow).__polyfinch.session.undo());
  await settle(page);
}

export type Color = [red: number, green: number, blue: number];
export interface Point {
  x: number;
  y: number;
}

/**
 * Colours (0-255) at places given as fractions of the 3D view: `{ x: 0.5, y: 0.5 }` is its middle.
 * Each one is the average of 5x5 pixels. Read from a screenshot, because a WebGL canvas is
 * empty when it is read outside its own frame.
 */
export async function viewColors(page: Page, places: Point[]): Promise<Color[]> {
  const box = await byId(page, 'viewport.canvas').boundingBox();
  if (!box) throw new Error('3D görünüm (viewport.canvas) ekranda değil.');
  const png = await page.screenshot({ clip: box, scale: 'css', animations: 'disabled' });
  return page.evaluate(
    async ({ base64, at }) => {
      const bytes = Uint8Array.from(atob(base64), (char) => char.charCodeAt(0));
      const image = await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
      const context = new OffscreenCanvas(image.width, image.height).getContext('2d');
      if (!context) throw new Error('2D canvas yok');
      context.drawImage(image, 0, 0);
      return at.map(({ x, y }) => {
        const left = Math.round(x * image.width) - 2;
        const top = Math.round(y * image.height) - 2;
        const { data } = context.getImageData(left, top, 5, 5);
        const average = (channel: number) => {
          let sum = 0;
          for (let i = channel; i < data.length; i += 4) sum += data[i] ?? 0;
          return sum / (data.length / 4);
        };
        return [average(0), average(1), average(2)] satisfies [number, number, number];
      });
    },
    { base64: png.toString('base64'), at: places },
  );
}

/** 0 for the same colour, about 441 between black and white. */
export const colorDistance = (a: Color, b: Color): number =>
  Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
