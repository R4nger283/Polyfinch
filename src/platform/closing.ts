import type { CloseAnswer, CloseListener } from './types';

export interface CloseListeners {
  add(listener: CloseListener): () => void;
  /** Several calls while the user is still deciding share one question. */
  ask(): Promise<CloseAnswer>;
}

export function createCloseListeners(): CloseListeners {
  const listeners = new Set<CloseListener>();
  let question: Promise<CloseAnswer> | null = null;

  async function askAll(): Promise<CloseAnswer> {
    for (const listener of [...listeners]) {
      try {
        if ((await listener()) === 'stay') return 'stay';
      } catch (error) {
        // A broken interface must not keep the window open; the recovery data stays.
        console.error('A close listener failed', error);
      }
    }
    return 'close';
  }

  return {
    add: (listener) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    ask: () => {
      question ??= askAll().finally(() => {
        question = null;
      });
      return question;
    },
  };
}
