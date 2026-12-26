/** For work that takes several turns: in between, the browser looks after input and drawing. */
export interface NextTurn {
  /** Calls back as soon as possible, once however often it was asked. */
  ask(): void;
  isAsked(): boolean;
  cancel(): void;
  close(): void;
}

/**
 * Not `requestAnimationFrame`: that one waits for the picture, which can take long without a
 * graphics card, and does nothing while the window is hidden. Nor `setTimeout`, which adds a pause
 * of four milliseconds each time.
 */
export function createNextTurn(call: () => void): NextTurn {
  const { port1, port2 } = new MessageChannel();
  let isAsked = false;
  port1.onmessage = () => {
    if (!isAsked) return;
    isAsked = false;
    call();
  };
  return {
    ask() {
      if (!isAsked) port2.postMessage(null);
      isAsked = true;
    },
    isAsked: () => isAsked,
    cancel() {
      isAsked = false;
    },
    close() {
      isAsked = false;
      port1.close();
    },
  };
}
