/**
 * Runs in a thread of its own, with a core of its own: see `jobs.ts`. It gets one job at a time.
 * Nothing but the core belongs in here.
 */
import init from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { bytesToShow, carryOut, type Answer, type Job } from './job';
import { canShow, isTooMuchToKeep } from './memory';
import { isErrorReport } from './problems';

// The type of `self` would be that of a window.
const scope = self as unknown as {
  postMessage(answer: Answer, transfer?: Transferable[]): void;
  onmessage: ((event: MessageEvent<Job>) => void) | null;
};

const crashed = (thrown: unknown): Answer => ({ kind: 'crashed', detail: String(thrown) });
let bytesTaken = () => 0;

scope.onmessage = ({ data: job }) => {
  try {
    const result = carryOut(job, (part) => {
      scope.postMessage({ kind: 'progress', part });
    });
    const memory = bytesTaken();
    const soonFree = result.length + (isTooMuchToKeep(memory) ? memory : 0);
    if (job.name === 'calculate' && !canShow(bytesToShow(), soonFree)) {
      scope.postMessage(crashed('there is no memory to show the result'));
      return;
    }
    scope.postMessage({ kind: 'done', result, memory }, [result.buffer]);
  } catch (thrown) {
    scope.postMessage(
      isErrorReport(thrown)
        ? { kind: 'refused', report: thrown, memory: bytesTaken() }
        : crashed(thrown),
    );
  }
};

init().then(
  ({ memory }) => {
    bytesTaken = () => memory.buffer.byteLength;
    scope.postMessage({ kind: 'ready' });
  },
  (thrown: unknown) => {
    scope.postMessage(crashed(thrown));
  },
);
