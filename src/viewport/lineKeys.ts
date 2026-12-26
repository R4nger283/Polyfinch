/** The keys and the right button for tools that draw a line place by place. */

/** The knife, and whatever else draws a line. */
export interface LineTool {
  isOn(): boolean;
  /** From the first place until the line is finished. */
  isOpen(): boolean;
  /** Does what the line was drawn for. If the core refuses, the line stays as it is. */
  finish(): void;
  /** Takes back the last place; false if there is none. */
  stepBack(): boolean;
  /** A key that belongs to a length that is being typed. False: it means something else. */
  type?(key: string): boolean;
}

/**
 * Fields, windows and menus keep their keys. A button that has the focus does not: nobody who draws
 * looks there, and Enter would press it, while Delete would remove the selected parts.
 */
const keepsKeys = (target: EventTarget | null) =>
  target instanceof Element &&
  target.closest('input, textarea, select, [contenteditable], [role="dialog"], [role="menu"]') !==
    null;

/**
 * For as long as the tool is on. Esc and the right button take back one place at a time: a slip of
 * the hand must not cost the whole line. `leave`: there was none left.
 */
export function attachLineKeys(
  canvas: HTMLCanvasElement,
  { tool, leave }: { tool: LineTool; leave: () => void },
): () => void {
  const listening = new AbortController();
  // Before all others: the same keys delete and undo, and the right button may open a menu.
  const early = { signal: listening.signal, capture: true };
  const take = (event: Event) => {
    event.preventDefault();
    event.stopImmediatePropagation();
  };

  window.addEventListener(
    'keydown',
    (event) => {
      if (!tool.isOn() || keepsKeys(event.target)) return;
      const isPlain = !event.ctrlKey && !event.altKey && !event.metaKey;
      if (event.code === 'Escape') {
        take(event);
        // Held down it takes back everything, but the tool stays in the hand.
        if (!tool.stepBack() && !event.repeat) leave();
      } else if (!tool.isOpen()) return;
      else if (isPlain && tool.type?.(event.key)) take(event);
      else if (event.key === 'Enter') {
        take(event);
        if (!event.repeat) tool.finish();
      } else if (event.code === 'Backspace' || event.code === 'Delete') {
        take(event);
        tool.stepBack();
      }
    },
    early,
  );
  /** False after a right press in the middle of a stroke, which has already cancelled that. */
  let isOwnPress = false;
  canvas.addEventListener(
    'pointerdown',
    (event) => {
      isOwnPress = event.button === 2;
      // It takes back a place (below, in `contextmenu`), so it must not open a menu as well.
      if (isOwnPress && tool.isOpen()) event.preventDefault();
    },
    early,
  );
  canvas.addEventListener(
    'contextmenu',
    (event) => {
      if (!tool.isOn() || (isOwnPress && !tool.isOpen())) return;
      take(event);
      if (isOwnPress) tool.stepBack();
    },
    early,
  );
  return () => {
    listening.abort();
  };
}
