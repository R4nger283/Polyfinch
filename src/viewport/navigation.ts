import type { Navigation } from './types';

export type NavigationAction =
  { kind: 'orbit' | 'pan'; dx: number; dy: number } | { kind: 'zoom'; pixels: number };

type DragKind = 'orbit' | 'pan';

const MIDDLE_BUTTON = 1;
const LEFT_BUTTON = 0;

/** Zoom pixels per wheel pixel: one notch (100) changes the distance by about 14%. */
const WHEEL_ZOOM = 0.3;
/**
 * Browsers report a pinch as a wheel event with `ctrlKey` and deltaY = -100 * ln(scale).
 * With `ZOOM_PER_PIXEL` = 0.005 a factor of 2 makes the model grow exactly with the fingers.
 */
const PINCH_ZOOM = 2;
/** Ctrl + a real wheel looks like a pinch, but a notch is 100 where a pinch step is a few pixels. */
const PINCH_LIMIT = 20;

const PIXELS_PER_LINE = 16;
const PIXELS_PER_PAGE = 800;

type WheelInput = Pick<WheelEvent, 'deltaX' | 'deltaY' | 'deltaMode' | 'ctrlKey' | 'shiftKey'>;
type ButtonInput = Pick<PointerEvent, 'button' | 'altKey' | 'shiftKey'>;

export function wheelAction(event: WheelInput, navigation: Navigation): NavigationAction {
  const unit = [1, PIXELS_PER_LINE, PIXELS_PER_PAGE][event.deltaMode] ?? 1;
  const [dx, dy] = [event.deltaX * unit, event.deltaY * unit];

  if (event.ctrlKey) {
    const step = Math.min(Math.max(dy, -PINCH_LIMIT), PINCH_LIMIT);
    return { kind: 'zoom', pixels: -step * PINCH_ZOOM };
  }
  if (navigation === 'mouse') {
    // With Shift held the browser turns the wheel sideways; it should still zoom.
    return { kind: 'zoom', pixels: -(dy || dx) * WHEEL_ZOOM };
  }
  // Scrolling moves content against the delta: negated, the model follows the fingers.
  // `0 - x` rather than `-x`, which would give -0.
  return { kind: event.shiftKey ? 'pan' : 'orbit', dx: 0 - dx, dy: 0 - dy };
}

/** Plain left and right buttons return null: selection and the context menu need them later. */
export function dragKind(event: ButtonInput): DragKind | null {
  const navigates =
    event.button === MIDDLE_BUTTON || (event.button === LEFT_BUTTON && event.altKey);
  if (!navigates) return null;
  return event.shiftKey ? 'pan' : 'orbit';
}

export interface NavigationHandlers {
  navigation: () => Navigation;
  /**
   * `byWheel`: with the plain wheel of a mouse, which some tools want for themselves. With Ctrl
   * it is always for the camera.
   */
  act: (action: NavigationAction, byWheel: boolean) => void;
}

/** Connects the canvas to camera movement; returns the function that disconnects it. */
export function attachNavigation(
  canvas: HTMLCanvasElement,
  { navigation, act }: NavigationHandlers,
): () => void {
  let drag: { kind: DragKind; pointerId: number; button: number; x: number; y: number } | null =
    null;
  const listening = new AbortController();
  const { signal } = listening;

  const endDrag = () => {
    if (!drag) return;
    const { pointerId } = drag;
    drag = null;
    if (canvas.hasPointerCapture(pointerId)) canvas.releasePointerCapture(pointerId);
  };

  const onPointerDown = (event: PointerEvent) => {
    const kind = drag ? null : dragKind(event);
    if (!kind) return;
    event.preventDefault();
    canvas.setPointerCapture(event.pointerId);
    drag = {
      kind,
      pointerId: event.pointerId,
      button: event.button,
      x: event.clientX,
      y: event.clientY,
    };
  };

  const onPointerMove = (event: PointerEvent) => {
    if (drag?.pointerId !== event.pointerId) return;
    // While another button is still down, releasing ours arrives as a move, not as pointerup.
    if (!isHeld(event.buttons, drag.button)) {
      endDrag();
      return;
    }
    // Not movementX/Y: their unit depends on the display scale in some browsers.
    const [dx, dy] = [event.clientX - drag.x, event.clientY - drag.y];
    [drag.x, drag.y] = [event.clientX, event.clientY];
    if (dx !== 0 || dy !== 0) act({ kind: drag.kind, dx, dy }, false);
  };

  const onPointerEnd = (event: PointerEvent) => {
    if (drag?.pointerId === event.pointerId) endDrag();
  };

  canvas.addEventListener('pointerdown', onPointerDown, { signal });
  canvas.addEventListener('pointermove', onPointerMove, { signal });
  canvas.addEventListener('pointerup', onPointerEnd, { signal });
  canvas.addEventListener('pointercancel', onPointerEnd, { signal });
  canvas.addEventListener('lostpointercapture', onPointerEnd, { signal });
  window.addEventListener('blur', endDrag, { signal });

  // The middle button starts autoscroll on mousedown; cancelling pointerdown does not prevent it.
  canvas.addEventListener(
    'mousedown',
    (event) => {
      if (event.button === MIDDLE_BUTTON) event.preventDefault();
    },
    { signal },
  );
  // Not passive: Ctrl + wheel and pinching would zoom the whole page otherwise.
  canvas.addEventListener(
    'wheel',
    (event) => {
      event.preventDefault();
      act(wheelAction(event, navigation()), navigation() === 'mouse' && !event.ctrlKey);
    },
    { signal, passive: false },
  );

  return () => {
    endDrag();
    listening.abort();
  };
}

/** `buttons` orders its bits left, right, middle; `button` counts left, middle, right. */
function isHeld(buttons: number, button: number): boolean {
  return (buttons & (button === MIDDLE_BUTTON ? 4 : 1)) !== 0;
}
