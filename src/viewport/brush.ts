/** What a brush that selects and one that paints have in common. */
import type { ScreenPoint, SelectionArea } from './types';

/** CSS pixels across. */
export const BRUSH_SIZES = { smallest: 4, usual: 60, largest: 500 } as const;
/** With this many pixels of the wheel a brush gets e times as wide. */
const SIZE_PIXELS = 200;
/** With the drawing this and more would be too much for one frame, in milliseconds. */
const LONG_STEP = 6;

/** The circle around the pointer that shows how far a brush reaches. */
export interface BrushRing {
  /** CSS pixels across. */
  size(): number;
  setSize(size: number): void;
  /** Whether the brush is in the hand. */
  setOn(isOn: boolean): void;
  /** Where the pointer is; null outside of the view. */
  moveTo(place: ScreenPoint | null): void;
  press(isPressed: boolean): void;
  turnWheel(pixels: number): void;
}

interface RingOptions {
  onArea: (area: SelectionArea | null) => void;
  /** The wheel has changed how wide it is, in whole CSS pixels. */
  onSize: (size: number) => void;
}

export function createBrushRing({ onArea, onSize }: RingOptions): BrushRing {
  /** Not rounded, or the small steps of some wheels would come to nothing. */
  let size: number = BRUSH_SIZES.usual;
  let place: ScreenPoint | null = null;
  let isOn = false;
  let pressed = false;
  let isShown = false;

  function show() {
    const center = isOn ? place : null;
    if (center) onArea({ kind: 'brush', center, size, pressed });
    else if (isShown) onArea(null);
    isShown = center !== null;
  }
  return {
    size: () => size,
    setSize(next) {
      // It comes back rounded after every turn of the wheel.
      if (Math.round(size) !== next) size = next;
      show();
    },
    setOn(next) {
      isOn = next;
      show();
    },
    moveTo(next) {
      place = next;
      show();
    },
    press(isPressed) {
      pressed = isPressed;
      show();
    },
    turnWheel(pixels) {
      const next = size * Math.exp(pixels / SIZE_PIXELS);
      size = Math.min(Math.max(next, BRUSH_SIZES.smallest), BRUSH_SIZES.largest);
      onSize(Math.round(size));
      show();
    },
  };
}

/** Does what a moving brush has to do once for every frame, and not for every movement. */
export interface Pace {
  /** `step` comes before the next frame, and before every later one that was asked for. */
  begin(step: () => void): void;
  /** There is something to do; nothing happens unless it has begun. */
  ask(): void;
  /** Does right now what was asked for. */
  catchUp(): void;
  end(): void;
  /**
   * For every frame, before it is drawn. True if the step took so long that the drawing should
   * wait for the next frame.
   */
  advance(): boolean;
  /** Whether there is something to do in the next frame. */
  isWaiting(): boolean;
}

export function createPace(requestDraw: () => void): Pace {
  let step: (() => void) | null = null;
  let waits = false;
  let isDrawingDue = false;

  const pace: Pace = {
    begin(next) {
      step = next;
      pace.ask();
    },
    ask() {
      if (!step) return;
      waits = true;
      requestDraw();
    },
    catchUp() {
      if (!waits) return;
      waits = false;
      step?.();
    },
    end() {
      step = null;
      waits = false;
      isDrawingDue = false;
    },
    advance() {
      const isTurnOfDrawing = isDrawingDue;
      isDrawingDue = false;
      if (!waits || isTurnOfDrawing) return false;
      const start = performance.now();
      pace.catchUp();
      isDrawingDue = performance.now() - start > LONG_STEP;
      return isDrawingDue;
    },
    isWaiting: () => waits,
  };
  return pace;
}
