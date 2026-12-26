/**
 * Runs in a thread of its own, with a core of its own: see `jobs.ts`. It gets one job at a time.
 * Nothing but the core belongs in here.
 */
import init from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { carryOut, type Answer, type Job } from './job';
import { isErrorReport } from './problems';

// The type of `self` would be that of a window.
const scope = self as unknown as {
  postMessage(answer: Answer, transfer?: Transferable[]): void;
  onmessage: ((event: MessageEvent<Job>) => void) | null;
};

const crashed = (thrown: unknown): Answer => ({ kind: 'crashed', detail: String(thrown) });

scope.onmessage = ({ data: job }) => {
  try {
    const result = carryOut(job, (part) => {
      scope.postMessage({ kind: 'progress', part });
    });
    scope.postMessage({ kind: 'done', result }, [result.buffer]);
  } catch (thrown) {
    scope.postMessage(
      isErrorReport(thrown) ? { kind: 'refused', report: thrown } : crashed(thrown),
    );
  }
};

init().then(
  () => {
    scope.postMessage({ kind: 'ready' });
  },
  (thrown: unknown) => {
    scope.postMessage(crashed(thrown));
  },
);
