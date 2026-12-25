/** Right button on the 3D view: a click, a longer hold or a quick stroke. What it means is up to the menu. */
import type { MenuPress, ScreenPoint } from './types';

/** Who holds the button longer than this waits for the menu and does not draw a stroke. */
const HOLD_MS = 200;
const RIGHT_BUTTON = 2;
/** `buttons` orders its bits left, right, middle. */
const ONLY_RIGHT = 2;

/**
 * Must be attached after everything else that listens for a press on the canvas: a press that has
 * ended something arrives here with its default prevented. With the same mouse it does not arrive
 * at all, because a second button is reported as a movement.
 */
export function attachMenuPress(
  canvas: HTMLCanvasElement,
  onPress: (press: MenuPress) => void,
): () => void {
  let press: { pointerId: number; start: ScreenPoint; point: ScreenPoint; isHeld: boolean } | null =
    null;
  let holding: ReturnType<typeof setTimeout> | undefined;
  const listening = new AbortController();
  const { signal } = listening;

  const pointOf = (event: MouseEvent): ScreenPoint => {
    const { left, top } = canvas.getBoundingClientRect();
    return { x: event.clientX - left, y: event.clientY - top };
  };
  const tell = (kind: MenuPress['kind'], { start, point }: Omit<MenuPress, 'kind'>) => {
    onPress({ kind, start, point });
  };
  /** Forgets the press first: releasing the pointer below reports a lost capture. */
  const end = (kind: 'released' | 'cancelled') => {
    const ended = press;
    press = null;
    clearTimeout(holding);
    if (!ended) return;
    if (canvas.hasPointerCapture(ended.pointerId)) canvas.releasePointerCapture(ended.pointerId);
    tell(kind, ended);
  };
  const cancel = () => {
    end('cancelled');
  };

  canvas.addEventListener(
    'pointerdown',
    (event) => {
      if (press) {
        cancel();
        return;
      }
      if (event.button !== RIGHT_BUTTON || event.defaultPrevented) return;
      canvas.setPointerCapture(event.pointerId);
      const start = pointOf(event);
      const started = { pointerId: event.pointerId, start, point: start, isHeld: false };
      press = started;
      holding = setTimeout(() => {
        started.isHeld = true;
        tell('held', started);
      }, HOLD_MS);
    },
    { signal },
  );
  canvas.addEventListener(
    'pointermove',
    (event) => {
      if (press?.pointerId !== event.pointerId) return;
      if (event.buttons !== ONLY_RIGHT) {
        cancel();
        return;
      }
      press.point = pointOf(event);
      if (press.isHeld) tell('held', press);
    },
    { signal },
  );
  canvas.addEventListener(
    'pointerup',
    (event) => {
      if (press?.pointerId !== event.pointerId) return;
      press.point = pointOf(event);
      end('released');
    },
    { signal },
  );
  canvas.addEventListener('pointercancel', cancel, { signal });
  canvas.addEventListener('lostpointercapture', cancel, { signal });
  window.addEventListener('blur', cancel, { signal });
  window.addEventListener(
    'keydown',
    (event) => {
      if (!press) return;
      // Before all shortcuts, as during a drag: they would change what the menu is about.
      event.preventDefault();
      event.stopImmediatePropagation();
      if (event.code === 'Escape') cancel();
    },
    { signal, capture: true },
  );

  return () => {
    cancel();
    listening.abort();
  };
}
