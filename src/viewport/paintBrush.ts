/** Paints the points of an object that are below a round brush while the button is down. */
import { CoreError, type Color, type CoreSession } from '../session';
import { createBrushRing, createPace } from './brush';
import { rayThrough, type ScreenSize } from './camera';
import type { Drag, Modifiers } from './gestures';
import { screenViewOf } from './sight';
import type { CameraState, PaintBrush, ScreenPoint, SelectionArea } from './types';

interface PainterOptions {
  session: Pick<CoreSession, 'cancel' | 'commit' | 'fineness' | 'paintQuery' | 'preview'>;
  camera: () => CameraState;
  /** Always up to date; read again at every use. */
  size: ScreenSize;
  /** Whether the surfaces can be seen through, so that the far side is painted too. */
  isThrough: () => boolean;
  requestDraw: () => void;
  onArea: (area: SelectionArea | null) => void;
  /** The wheel has changed how wide the brush is, in whole CSS pixels. */
  onBrushSize: (size: number) => void;
  onProblem: (error: CoreError) => void;
  /** The points of this object are too far from each other for what is painted to look right. */
  onFewPoints: (object: number) => void;
}

export interface BrushPainter {
  isOn(): boolean;
  setOn(isOn: boolean): void;
  setPaint(paint: PaintBrush): void;
  setBrushSize(size: number): void;
  hover(point: ScreenPoint | null): void;
  /** One stroke: a single step to undo, on the object where it has first met one. */
  start(start: ScreenPoint, modifiers: Modifiers): Drag;
  turnWheel(pixels: number): void;
  /** Like those of the selecting brush. */
  advance(): boolean;
  isWaiting(): boolean;
}

/** Places that are closer to each other change nothing, in CSS pixels. */
const CLOSEST_PLACES = 2;
/** The core takes no longer way at once. */
const LONGEST_WAY = 4096;

export function createBrushPainter(options: PainterOptions): BrushPainter {
  const { session, camera, size, isThrough, requestDraw } = options;
  let isOn = false;
  let paint: PaintBrush = { color: null, strength: 1 };
  const ring = createBrushRing({ onArea: options.onArea, onSize: options.onBrushSize });
  const pace = createPace(requestDraw);
  /** Objects that were looked at since the brush was taken. */
  const known = new Set<number>();

  const objectAt = (point: ScreenPoint) =>
    session.paintQuery(rayThrough(camera(), point, size))?.object ?? null;

  function tellIfCoarse(object: number) {
    known.add(object);
    if (session.fineness(object).isCoarse) options.onFewPoints(object);
  }

  return {
    isOn: () => isOn,
    setOn(next) {
      if (next !== isOn) known.clear();
      isOn = next;
      ring.setOn(next);
    },
    setPaint(next) {
      paint = next;
    },
    setBrushSize(next) {
      ring.setSize(next);
    },
    hover(point) {
      ring.moveTo(point);
    },
    start(start, modifiers) {
      // Nothing turns the view while the button is down.
      const view = screenViewOf(camera(), size, isThrough());
      const { strength } = paint;
      const color: Color | null = modifiers.ctrlKey ? null : paint.color;
      let object: number | null = null;
      let way = [start];
      let isPreviewed = false;
      let hasPainted = false;
      let hasFailed = false;

      /** The whole way every time: where it crosses itself, it must not get darker. */
      function put(painted: number) {
        const radius = ring.size() / 2;
        const path = way.map(({ x, y }): [number, number] => [x, y]);
        const params = { object: painted, view, path, radius, strength };
        try {
          session.preview({ name: 'object.paint', params: color ? { ...params, color } : params });
          isPreviewed = true;
          hasPainted = true;
        } catch (error) {
          if (!(error instanceof CoreError) || error.code === 'core.crashed') throw error;
          if (error.code !== 'edit.nothingChanges') {
            hasFailed = true;
            options.onProblem(error);
          } else if (isPreviewed) {
            // The brush has become smaller, and now there is nothing below it.
            session.cancel();
            isPreviewed = false;
          }
        }
      }
      const step = () => {
        if (hasFailed) return;
        if (object === null) {
          object = objectAt(way.at(-1) ?? start);
          if (object === null) {
            way = way.slice(-1);
            return;
          }
          if (color && !known.has(object)) tellIfCoarse(object);
        }
        put(object);
      };
      const keep = () => {
        if (isPreviewed) session.commit();
        isPreviewed = false;
      };
      const end = () => {
        pace.end();
        ring.press(false);
      };

      ring.moveTo(start);
      ring.press(true);
      pace.begin(step);
      return {
        move(point, _, passed = [point]) {
          for (const place of passed) {
            const last = way.at(-1) ?? start;
            if (Math.hypot(place.x - last.x, place.y - last.y) < CLOSEST_PLACES) continue;
            if (way.length >= LONGEST_WAY) {
              pace.catchUp();
              keep();
              way = [last];
            }
            way.push(place);
            pace.ask();
          }
          ring.moveTo(point);
        },
        finish() {
          pace.catchUp();
          end();
          keep();
          if (color && object !== null && !hasPainted && !hasFailed) tellIfCoarse(object);
        },
        cancel() {
          end();
          if (isPreviewed) session.cancel();
        },
      };
    },
    turnWheel(pixels) {
      ring.turnWheel(pixels);
      pace.ask();
    },
    advance: () => pace.advance(),
    isWaiting: () => pace.isWaiting(),
  };
}
