/** Puts things on the ground or on a face of another object, wherever the pointer is. */
import {
  CoreError,
  type Command,
  type CoreSession,
  type Footing,
  type ObjectId,
  type Shape,
  type Surface,
} from '../session';
import { metresPerPixel, project, rayThrough, type ScreenSize } from './camera';
import type { Drag, Modifiers } from './gestures';
import type { Brought } from './pull';
import { snapStep } from './transform-drag';
import type { CameraState, DragInfo, ScreenPoint, SnapTarget } from './types';
import { amountIn, typeInto } from './typing';
import { acrossFrom, cross, dot, moved, subtract, type Vec3 } from './vectors';

/** How near to the middle of a face things find it, in CSS pixels. */
const MIDDLE_REACH = 14;
/** One step of the wheel or of an arrow key turns by this, in degrees. */
const TURN_STEP = 15;
/** One step of the wheel, as far as zooming would go with it: a notch of most mice is 30. */
const STEP_PIXELS = 24;
/** After so many pixels the base of what was taken has come to the pointer. */
const GATHERING = 120;
const TURN_KEYS: Partial<Record<string, number>> = { ArrowLeft: 1, ArrowRight: -1 };

interface PlacerOptions {
  session: Pick<
    CoreSession,
    'objects' | 'restOf' | 'surfaceQuery' | 'preview' | 'commit' | 'cancel'
  >;
  camera: () => CameraState;
  /** Always up to date; read again at every use. */
  size: ScreenSize;
  onDrag: (info: DragInfo | null) => void;
  onProblem: (error: CoreError) => void;
}

export interface Placer {
  setSnapping(snapping: boolean, target: SnapTarget): void;
  /** Takes what is selected; null without anything. */
  start(pointer: ScreenPoint): Drag | null;
  /** Something new, which is there as soon as the pointer is over the 3D view. */
  bring(shape: Shape): Brought;
  isDragging(): boolean;
  /** In the middle of a drag: turns on its surface what is put there. */
  turnWheel(pixels: number): void;
}

/** Where on a surface something comes to stand. */
interface Spot {
  at: Vec3;
  isCentered: boolean;
}

export function createPlacer(options: PlacerOptions): Placer {
  const { session, camera, size, onDrag, onProblem } = options;
  let snapping = false;
  let snapTarget: SnapTarget = 'grid';
  /** Set while something is being dragged. */
  let turnWheel: ((pixels: number) => void) | null = null;

  function start(pointer: ScreenPoint): Drag | null {
    const objects = session.objects().flatMap(({ id, selected }) => (selected ? [id] : []));
    if (objects.length === 0) return null;
    const { side, at } = session.restOf(objects);
    const foot = project(camera(), size, at);
    return follow({
      objects,
      aim: foot ? gathering(pointer, foot) : (point) => point,
      commandFor: (surface, at, turn) => ({
        name: 'object.placeOn',
        params: { objects, at, on: footingOn(surface, turn), side },
      }),
    });
  }

  const bring = (shape: Shape) =>
    follow({
      objects: [],
      aim: (point) => point,
      commandFor(surface, position, turn) {
        const isUpright = surface.object === null && turn === 0;
        const on = isUpright ? {} : { on: footingOn(surface, turn) };
        return { name: 'object.add', params: { shape, position, ...on } };
      },
    });

  function follow({ objects, aim, commandFor }: Following): Brought {
    let wheel = 0;
    let steps = 0;
    /** In degrees. As long as there is a number, it counts instead of the steps. */
    let typed = '';
    /** From then on the core waits for the end, also if something goes wrong. */
    let hasBegun = false;
    let stands = false;
    /** Said once is enough. */
    let refused = false;
    let last: { pointer: ScreenPoint; modifiers: Modifiers } | null = null;

    function update(pointer: ScreenPoint, modifiers: Modifiers) {
      last = { pointer, modifiers };
      const place = aim(pointer);
      const surface = session.surfaceQuery(rayThrough(camera(), place, size), objects);
      if (!surface) return; // The sky holds nothing; the last place stays.
      const degrees = amountIn(typed).typed ?? steps * TURN_STEP;
      const { at, isCentered } = spotOn(surface, place, modifiers);
      hasBegun = true;
      try {
        session.preview(commandFor(surface, at, (degrees * Math.PI) / 180));
      } catch (error) {
        if (!(error instanceof CoreError) || error.code === 'core.crashed') throw error;
        // Too far away: the last possible place stays.
        if (error.code === 'object.outOfRange') return;
        if (!refused) onProblem(error);
        refused = true;
        return;
      }
      stands = true;
      onDrag({
        ...{ kind: 'place', ...pointer, isCentered, degrees },
        on: surface.object === null ? 'ground' : 'face',
        dock: isCentered ? project(camera(), size, at) : null,
        ...{ reach: null, typed: typed || null },
      });
    }
    const again = () => {
      if (last) update(last.pointer, last.modifiers);
    };
    const end = () => {
      turnWheel = null;
      onDrag(null);
    };
    turnWheel = (pixels) => {
      wheel += pixels;
      const more = Math.trunc(wheel / STEP_PIXELS);
      if (more === 0) return;
      wheel -= more * STEP_PIXELS;
      [steps, typed] = [steps + more, ''];
      again();
    };

    return {
      move: update,
      // Without a last update: the hand often twitches while letting go of the button.
      finish() {
        end();
        if (hasBegun) session.commit();
      },
      cancel() {
        end();
        if (hasBegun) session.cancel();
      },
      leave() {
        if (hasBegun) session.cancel();
        [hasBegun, stands] = [false, false];
        last = null; // No key may bring it back there.
        onDrag(null);
      },
      stands: () => stands,
      press({ code, key, ctrlKey }) {
        if (ctrlKey) return; // Ctrl + Z is a wish to undo.
        const step = TURN_KEYS[code];
        if (step) [steps, typed] = [steps + step, ''];
        else typed = typeInto(typed, key);
        again();
      },
    };
  }

  /** The place itself, a round one, or the middle of the face. */
  function spotOn(surface: Surface, aim: ScreenPoint, { ctrlKey }: Modifiers): Spot {
    const { at, facing, along, middle, room } = surface;
    const seen = middle && project(camera(), size, middle);
    // Ctrl alone always means round places: there is no other kind to snap to here.
    if (snapping ? snapTarget === 'grid' && !ctrlKey : ctrlKey) {
      // On the ground the lines of the grid; on a face round distances from its middle.
      const from = surface.object === null ? NOWHERE : middle;
      const right = surface.object === null ? RIGHT : along;
      const depth = project(camera(), size, at)?.depth;
      if (from && right && depth) {
        const step = snapStep(metresPerPixel(depth, size));
        const way = subtract(at, from);
        const up = cross(facing, right);
        const x = Math.round(dot(way, right) / step) * step;
        const y = Math.round(dot(way, up) / step) * step;
        const isCentered = middle !== null && x === 0 && y === 0;
        return { at: moved(moved(from, right, x), up, y), isCentered };
      }
    }
    // Whoever switches the help off for a moment wants none at all.
    if (!seen || (snapping && ctrlKey)) return { at, isCentered: false };
    // Beside the middle of a small face there has to be some room left.
    const rims = acrossFrom(facing).map((way) => project(camera(), size, moved(middle, way, room)));
    const rooms = rims.map((rim) => (rim ? Math.hypot(rim.x - seen.x, rim.y - seen.y) : 0));
    const reach = Math.min(MIDDLE_REACH, ...rooms.map((pixels) => pixels / 2));
    const isCentered = Math.hypot(seen.x - aim.x, seen.y - aim.y) < reach;
    return { at: isCentered ? middle : at, isCentered };
  }

  return {
    setSnapping(next, target) {
      [snapping, snapTarget] = [next, target];
    },
    start,
    bring,
    isDragging: () => turnWheel !== null,
    turnWheel(pixels) {
      turnWheel?.(pixels);
    },
  };
}

interface Following {
  /** Not in the way of themselves. */
  objects: readonly ObjectId[];
  /** Which place is meant by the pointer. */
  aim: (pointer: ScreenPoint) => ScreenPoint;
  /** `turn` is in radians, counter-clockwise for whoever looks at the surface. */
  commandFor: (surface: Surface, at: Vec3, turn: number) => Command;
}

const NOWHERE: Vec3 = [0, 0, 0];
const RIGHT: Vec3 = [1, 0, 0];

const footingOn = ({ facing, along }: Surface, turn: number): Footing => ({
  facing,
  ...(along && { along }),
  ...(turn !== 0 && { turn }),
});

/**
 * Where the base goes of something that was taken somewhere else. At first it stays where it is, so
 * that nothing jumps; with every pixel it comes nearer to the pointer, which then shows the place.
 */
function gathering(start: ScreenPoint, foot: ScreenPoint) {
  const [dx, dy] = [foot.x - start.x, foot.y - start.y];
  // Not so quickly that the base would go the other way than the hand.
  const length = Math.max(GATHERING, 2 * Math.hypot(dx, dy));
  return ({ x, y }: ScreenPoint): ScreenPoint => {
    const share = Math.max(1 - Math.hypot(x - start.x, y - start.y) / length, 0);
    return { x: x + dx * share, y: y + dy * share };
  };
}
