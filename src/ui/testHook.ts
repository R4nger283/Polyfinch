import type { CoreSession } from '../session';
import type { Viewport } from '../viewport';

export interface PolyfinchTestHook {
  session: CoreSession;
  viewport: Viewport;
  /** Resolves when fonts are loaded and every requested frame has been drawn. */
  whenIdle(): Promise<void>;
}

declare global {
  interface Window {
    /** Only in development and in test builds (`vite build --mode test`). */
    __polyfinch?: PolyfinchTestHook;
  }
}

export function exposeTestHook(session: CoreSession, viewport: Viewport): () => void {
  if (!import.meta.env.DEV && import.meta.env.MODE !== 'test') return () => {};
  const hook: PolyfinchTestHook = {
    session,
    viewport,
    whenIdle: async () => {
      await document.fonts.ready;
      await viewport.whenIdle();
    },
  };
  window.__polyfinch = hook;
  return () => {
    if (window.__polyfinch === hook) delete window.__polyfinch;
  };
}
