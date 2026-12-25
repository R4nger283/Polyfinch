import { platform } from '../../platform';
import { useUi } from '../state/store';
import { classifyProblem, isCoreCrash } from './classify';

/** Shows the full-screen message for a caught problem after which the window cannot continue. */
export function reportFatal(error: unknown): void {
  const problem = classifyProblem(error);
  platform.log('error', `[${problem.kind}] ${problem.detail}`);
  useUi.getState().fail(problem);
}

/**
 * React only catches errors thrown while rendering. A panic can also happen in an event handler or
 * a drawn frame, so the window is watched as well. Uncaught errors are logged by diagnostics
 * already, and ordinary ones do not close the interface.
 */
export function watchForCoreCrashes(): void {
  function failOnCrash(error: unknown) {
    if (isCoreCrash(error)) useUi.getState().fail(classifyProblem(error));
  }
  window.addEventListener('error', (event) => {
    failOnCrash(event.error);
  });
  window.addEventListener('unhandledrejection', (event) => {
    failOnCrash(event.reason);
  });
}
