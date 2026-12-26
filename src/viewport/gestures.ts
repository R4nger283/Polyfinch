/** Left button on the 3D view: press, click and drag, and everything that ends a drag early. */
import type { ScreenPoint } from './types';

export type Modifiers = Pick<PointerEvent, 'shiftKey' | 'ctrlKey'>;

/** Something that follows the pointer from the press to the release. */
export interface Drag {
  /**
   * `passed`: all places since the last call, up to `point`. A quick hand gets far between two
   * pictures, and whoever draws wants all of its way.
   */
  move(point: ScreenPoint, modifiers: Modifiers, passed?: readonly ScreenPoint[]): void;
  finish(modifiers: Modifiers): void;
  /** Must leave no trace. */
  cancel(): void;
  /** While dragging every key belongs to the drag. Esc and Enter never arrive here. */
  press?(event: KeyboardEvent): void;
  /** Without any movement it was a click on whatever lies below the handle. */
  mayBeClick?: boolean;
  /** Asked at the release: whether it was a click after all, whose pointer has slipped. */
  isClick?(): boolean;
}

export interface GestureHandlers {
  /** Right at the press, for things that only exist to be dragged. */
  grab(point: ScreenPoint, modifiers: Modifiers): Drag | null;
  /** The pointer moved with the button down, and `grab` had nothing. */
  drag(start: ScreenPoint): Drag;
  click(point: ScreenPoint, modifiers: Modifiers): void;
  /** After its two clicks were handled as clicks. */
  doubleClick(point: ScreenPoint, modifiers: Modifiers): void;
  /** Movement without any button; null when the pointer leaves or does something else. */
  hover(point: ScreenPoint | null, modifiers: Modifiers): void;
}

export interface Gestures {
  /** True from the first movement on, or while a handle is held. */
  isDragging(): boolean;
  detach(): void;
}

/** Hands shake a little while clicking; less movement than this is no drag. */
const CLICK_SLACK = 4;

export function attachGestures(canvas: HTMLCanvasElement, handlers: GestureHandlers): Gestures {
  let press: {
    pointerId: number;
    start: ScreenPoint;
    last: ScreenPoint;
    drag: Drag | null;
    moved: boolean;
  } | null = null;
  const listening = new AbortController();
  const { signal } = listening;

  const pointOf = (event: MouseEvent): ScreenPoint => {
    const { left, top } = canvas.getBoundingClientRect();
    return { x: event.clientX - left, y: event.clientY - top };
  };
  /** Forgets the press first: releasing the pointer below reports a lost capture. */
  const end = () => {
    const ended = press;
    press = null;
    if (ended && canvas.hasPointerCapture(ended.pointerId)) {
      canvas.releasePointerCapture(ended.pointerId);
    }
    return ended;
  };
  const cancel = () => end()?.drag?.cancel();

  canvas.addEventListener(
    'pointerdown',
    (event) => {
      if (press) {
        cancel();
        event.preventDefault(); // It has ended something, and that is all it does.
        return;
      }
      if (event.button !== 0 || event.altKey || event.defaultPrevented) return;
      canvas.setPointerCapture(event.pointerId);
      const start = pointOf(event);
      press = {
        pointerId: event.pointerId,
        start,
        last: start,
        drag: handlers.grab(start, event),
        moved: false,
      };
    },
    { signal },
  );
  canvas.addEventListener(
    'pointermove',
    (event) => {
      const point = pointOf(event);
      if (!press) {
        handlers.hover(event.buttons === 0 ? point : null, event);
        return;
      }
      if (press.pointerId !== event.pointerId) return;
      // Any other button means "stop". During a drag it arrives as a move, not as pointerdown.
      if (event.buttons !== 1) {
        cancel();
        return;
      }
      const { start } = press;
      press.last = point;
      const isStill = Math.hypot(point.x - start.x, point.y - start.y) < CLICK_SLACK;
      if (!press.moved && isStill && (!press.drag || press.drag.mayBeClick)) return;
      press.moved = true;
      press.drag ??= handlers.drag(start);
      press.drag.move(point, event, [...event.getCoalescedEvents().map(pointOf), point]);
    },
    { signal },
  );
  canvas.addEventListener(
    'pointerup',
    (event) => {
      if (!press && event.buttons === 0) handlers.hover(pointOf(event), event);
      if (press?.pointerId !== event.pointerId) return;
      const ended = end();
      const drag = ended?.drag;
      if (drag && (ended.moved || !drag.mayBeClick) && !drag.isClick?.()) drag.finish(event);
      else if (ended) {
        ended.drag?.cancel();
        handlers.click(ended.start, event);
      }
    },
    { signal },
  );
  canvas.addEventListener(
    'dblclick',
    (event) => {
      if (event.button === 0 && !event.altKey) handlers.doubleClick(pointOf(event), event);
    },
    { signal },
  );
  canvas.addEventListener('pointerleave', (event) => press ?? handlers.hover(null, event), {
    signal,
  });
  canvas.addEventListener('pointercancel', cancel, { signal });
  canvas.addEventListener('lostpointercapture', cancel, { signal });
  window.addEventListener('blur', cancel, { signal });

  const onKey = (event: KeyboardEvent) => {
    if (!press) return;
    const { drag, last } = press;
    if (!drag && event.code !== 'Escape') return;
    // Before all shortcuts: undoing or deleting in the middle of a drag makes no sense.
    event.preventDefault();
    event.stopImmediatePropagation();
    if (event.key === 'Shift' || event.key === 'Control') drag?.move(last, event);
    else if (event.type === 'keyup') return;
    else if (event.code === 'Escape') cancel();
    else if (event.key === 'Enter') end()?.drag?.finish(event);
    else drag?.press?.(event);
  };
  window.addEventListener('keydown', onKey, { signal, capture: true });
  window.addEventListener('keyup', onKey, { signal, capture: true });

  return {
    isDragging: () => Boolean(press?.drag),
    detach() {
      cancel();
      listening.abort();
    },
  };
}
