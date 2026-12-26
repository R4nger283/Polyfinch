import type { Session } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { JobCancelled, type Jobs } from './jobs';
import { giveBack } from './memory';
import { callCore } from './problems';

/** A frame has about this long; whatever takes longer comes later. */
const AT_ONCE_US = 16_000;
/** An answer that nobody needs any more is worth waiting for only so long. */
const OVERTAKEN_MS = 500;

type Errands = Pick<
  Session,
  | 'letEffectsWait'
  | 'nextErrand'
  | 'isErrandOvertaken'
  | 'finishErrand'
  | 'abandonErrand'
  | 'failErrand'
>;

export interface Effects {
  /** To be called after every change of the document. */
  look(): void;
  /** Whether something may show an older result. */
  isCalculating(): boolean;
  /** Hears of it when a calculation begins and when there is no more to do. */
  watch(listener: () => void): () => void;
}

/**
 * Has effects that take long calculated beside the window: one after the other, always for the
 * newest values. What is right to show, also when an answer comes late, decides the core
 * (`errands.rs`). `announce` gets a `Change` as JSON, or `null`.
 */
export function createEffects(
  core: Errands,
  jobs: Pick<Jobs, 'calculate'>,
  announce: (change: string) => void,
  log: (message: string) => void = () => undefined,
): Effects {
  core.letEffectsWait(AT_ONCE_US);
  const listeners = new Set<() => void>();
  let running: { controller: AbortController; since: number } | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let isBusy = false;

  function setBusy(next: boolean) {
    if (isBusy === next) return;
    isBusy = next;
    listeners.forEach((listener) => {
      listener();
    });
  }

  /** Never at once: packing a large shape is not for the moment in which it has changed. */
  function schedule(delay = 0) {
    clearTimeout(timer);
    timer = setTimeout(goOn, delay);
  }

  function goOn() {
    timer = undefined;
    try {
      if (!running) {
        const question = callCore(() => core.nextErrand());
        setBusy(question !== undefined);
        if (question) void ask(question);
      } else if (core.isErrandOvertaken()) {
        const left = running.since + OVERTAKEN_MS - performance.now();
        if (left > 0) schedule(left);
        else running.controller.abort();
      }
    } catch (error) {
      // The window shows elsewhere that the core has crashed. Asking again would not help.
      log(`Effects are not calculated any more: ${String(error)}`);
      setBusy(false);
    }
  }

  async function ask(question: Uint8Array) {
    const controller = new AbortController();
    running = { controller, since: performance.now() };
    let end: () => string;
    try {
      const answer = await jobs.calculate(question, { signal: controller.signal });
      end = () => (answer.length > 0 ? take(answer) : abandon());
    } catch (error) {
      const isOurs = error instanceof JobCancelled;
      if (!isOurs) log(`An effect could not be calculated: ${String(error)}`);
      end = () => (isOurs ? abandon() : core.failErrand());
    }
    running = null;
    // Before telling anybody: a listener may change the document again.
    schedule();
    try {
      announce(callCore(end));
    } catch (error) {
      log(`The result of an effect was of no use: ${String(error)}`);
      announce(callCore(() => core.failErrand()));
    }
  }

  function take(answer: Uint8Array): string {
    try {
      return core.finishErrand(answer);
    } finally {
      giveBack(answer.buffer);
    }
  }

  function abandon(): string {
    core.abandonErrand();
    return 'null';
  }

  return {
    look: () => {
      schedule();
    },
    // Nobody has looked yet what the last change has brought.
    isCalculating: () => isBusy || timer !== undefined,
    watch: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}
