import i18next from 'i18next';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { isWebKit, platform } from '../platform';
import { createSession } from '../session';
import { warmUpCore } from '../session/warmUp';
import { App } from './App';
import type { OpenGuide } from './guide';
import { watchForCoreCrashes } from './errors/report';
import { rememberCommands } from './help/recentCommands';
import { initI18n } from './i18n';
import { detectLanguage } from './i18n/language';
import { openProject } from './project/openProject';
import { createSettingsWriter, parseSettings, type Settings } from './state/settings';
import { useUi } from './state/store';
import { watchScrews } from './tools/partTools';
import { keepUpToDate } from './updates/updates';

/** Reads the settings before drawing anything, so the first picture already has the right look. */
export async function startInterface(root: HTMLElement, openGuide: OpenGuide): Promise<void> {
  watchForCoreCrashes();
  blockBrowserMenu();
  releaseFocusAfterClick();
  if (isWebKit()) document.documentElement.dataset.bars = 'beside';
  const session = createSession((message) => {
    platform.log('warn', message);
  });
  // It may fail before React is there to catch it; App still receives the same rejection.
  session.catch(() => undefined);

  const [contents, progress] = await Promise.all([
    readOwnFile(() => platform.readSettings(), 'Settings'),
    readOwnFile(() => platform.readProgress(), 'The progress in the lessons'),
  ]);
  const settings = parseSettings(contents, detectLanguage(navigator.languages));
  useUi.setState({ settings });
  await initI18n(settings.language);
  applyToPage(settings);
  followSettings();

  const work = session.then((opened) => {
    rememberCommands(opened);
    watchScrews(opened);
    const project = openProject(opened);
    const guide = openGuide({ session: opened, project, progress, saveProgress, onProblem });
    return { session: opened, project, guide };
  });
  work.catch(() => undefined);
  warmUpAfterFirstPicture();
  keepUpToDate();
  createRoot(root).render(
    <StrictMode>
      <App work={work} />
    </StrictMode>,
  );
}

/** What the first click needs, before it comes, but so that the start takes no longer for it. */
function warmUpAfterFirstPicture(): void {
  const stop = useUi.subscribe(({ viewport }) => {
    if (!viewport) return;
    stop();
    void viewport.whenIdle().then(() => {
      warmUpCore((message) => {
        platform.log('warn', message);
      });
    });
  });
}

/**
 * The web view's own right-click menu offers "Reload", which would lose the open model.
 * Text fields keep it, because copy and paste live there.
 */
function blockBrowserMenu(): void {
  document.addEventListener('contextmenu', (event) => {
    const inTextField =
      event.target instanceof Element && event.target.closest('input, textarea') !== null;
    if (!inTextField) event.preventDefault();
  });
}

/**
 * After a click with the mouse the focus stays on the button, and Space, which opens the command
 * search, would press it again. With the keyboard (`detail` is 0) the focus stays where it is.
 */
function releaseFocusAfterClick(): void {
  const release = (what: string) => {
    const focused = document.activeElement;
    if (focused?.matches(what) && !focused.closest('[role="dialog"]')) {
      (focused as HTMLElement).blur();
    }
  };
  document.addEventListener('click', ({ detail }) => {
    if (detail === 0) return;
    release('button, input[type="range"]');
    // One of several choices gets the focus only after the click on its label.
    setTimeout(() => {
      release('input[type="radio"]');
    });
  });
}

async function readOwnFile(read: () => Promise<string | null>, name: string) {
  try {
    return await read();
  } catch (error) {
    platform.log('warn', `${name} could not be read, using defaults: ${String(error)}`);
    return null;
  }
}

function saveProgress(contents: string): void {
  platform.writeProgress(contents).catch((error: unknown) => {
    platform.log('error', `The progress in the lessons could not be saved: ${String(error)}`);
  });
}

function onProblem(problem: string): void {
  platform.log('error', `Lesson left out: ${problem}`);
}

function followSettings(): void {
  const writer = createSettingsWriter(
    (contents) => platform.writeSettings(contents),
    (error) => {
      platform.log('error', `Settings could not be saved: ${String(error)}`);
      useUi.getState().notify({ kind: 'settingsNotSaved' });
    },
  );
  useUi.subscribe(({ settings }, previous) => {
    if (settings === previous.settings) return;
    applyToPage(settings);
    if (settings.language !== previous.settings.language) {
      void i18next.changeLanguage(settings.language);
    }
    writer.schedule(settings);
  });
  window.addEventListener('pagehide', () => {
    writer.flush();
  });
}

function applyToPage({ language, theme }: Settings): void {
  document.documentElement.lang = language;
  document.documentElement.dataset.theme = theme;
  try {
    // Only a copy for the script in index.html; the settings file stays the source of truth.
    localStorage.setItem('polyfinch.theme', theme);
  } catch {
    // Storage may be blocked. The cost is one dark frame when a light window opens.
  }
}
