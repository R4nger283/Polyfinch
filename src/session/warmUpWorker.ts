/** Runs in a thread of its own, with a core of its own: see `warmUp.ts`. */
import { createSession } from './index';
import { takeFirstSteps } from './firstSteps';

// The type of `self` would be that of a window.
const scope = self as unknown as { postMessage(problem: string | null): void };

createSession()
  .then(takeFirstSteps)
  .then(
    () => {
      scope.postMessage(null);
    },
    (problem: unknown) => {
      scope.postMessage(String(problem));
    },
  );
