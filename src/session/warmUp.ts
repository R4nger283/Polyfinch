type Helper = Pick<Worker, 'terminate' | 'onmessage' | 'onerror'>;

const startHelper = (): Helper =>
  new Worker(new URL('./warmUpWorker.ts', import.meta.url), { type: 'module' });

/**
 * The browser translates each function of the core when it is called for the first time. The first
 * click on an object needs many of them at once, and the window stood still for a tenth of a
 * second. What one thread has translated is there for all, so a thread of its own does the usual
 * things once, with a document of its own, and is gone again.
 *
 * Nothing depends on it: if it fails, the first click is slow. `log` hears about that.
 */
export function warmUpCore(
  log: (message: string) => void,
  start: (() => Helper) | null = typeof Worker === 'undefined' ? null : startHelper,
): void {
  if (!start) return;
  const giveUp = (problem: string) => {
    log(`The first click will be slow: ${problem}`);
  };
  try {
    const helper = start();
    /** Says what went wrong, or null. */
    helper.onmessage = ({ data: problem }: MessageEvent<string | null>) => {
      helper.terminate();
      if (problem !== null) giveUp(problem);
    };
    helper.onerror = (event) => {
      // Otherwise it would count as an error of the window, which has none.
      event.preventDefault();
      helper.terminate();
      giveUp(event.message || 'the file did not load');
    };
  } catch (error) {
    giveUp(String(error));
  }
}
