/**
 * Turns the movement of the pointer, or a typed number, into the parameters of a command. Everything is measured from the start of the drag, so nothing adds up on the way.
 */
import type { Command, CommandParams, PointRails, SlideRail } from '../session';
import { cameraBasis, metresPerPixel, project, rayThrough, type ScreenSize } from './camera';
import {
  AXES,
  RING_RADIUS,
  handleAxes,
  pullArrow,
  type Axis,
  type Handle,
  type TransformTarget,
} from './handles';
import type { CameraState, DragInfo, ScreenPoint } from './types';
import { WORLD_AXES, acrossFrom, cross, dot, moved, subtract, type Vec3 } from './vectors';

export interface Dock {
  from: Vec3;
  to: Vec3;
}

export interface DragInput {
  pointer: ScreenPoint;
  /** Shift: a tenth of the speed. */
  fine: boolean;
  /** Round values only. */
  snap: boolean;
  /** Replaces the pointer: this point of what is moved goes there. */
  dock?: Dock | null;
  /** Replaces the pointer: metres, degrees, or a factor where there is no size to speak of. */
  typed?: number | null;
  /** Metres that a typed 1 stands for if its unit was typed, too; otherwise `typedLength`. */
  unit?: number;
}

type Without<T, Key extends PropertyKey> = T extends unknown ? Omit<T, Key> : never;
/** What is known without the pointer. */
export type TransformInfo = Without<DragInfo, 'x' | 'y' | 'typed' | 'dock' | 'reach'>;
export interface TransformStep {
  command: Command;
  info: TransformInfo;
}

export interface TransformDrag {
  /** Null while there is no sensible answer, e.g. when the pointer is above the horizon. */
  update(input: DragInput): TransformStep | null;
  /** Locks the movement to an axis, or frees it again. Only moving has a use for that. */
  toggleAxis(axis: Axis): void;
}

export interface DragStart {
  handle: Handle;
  target: TransformTarget;
  camera: CameraState;
  size: ScreenSize;
  pointer: ScreenPoint;
  /** The point of the model that was grabbed; without one the middle of the target. */
  grabbed?: Vec3;
  /** Metres that a typed 1 stands for. */
  typedLength?: number;
  /** For lines that slide along the edges beside them, also new ones. */
  rail?: SlideRail;
  /** For a single point, which slides along one of its edges. */
  pointRails?: PointRails;
  /** The one that a new line crosses. */
  edge?: [number, number];
  /** How far edges can be rounded, in metres; without it there is no limit. */
  room?: number | null;
}

const FINE = 0.1;
export const ANGLE_STEP = Math.PI / 12;
/** The object doubles its size roughly every 100 pixels. */
const UNIFORM_PIXELS = 150;
const SMALLEST_FACTOR = 0.001;
/** Nearer to the middle than this many pixels there is no "towards the middle". */
const MIDDLE_ROOM = 24;
/** However short an edge is on the screen, the pointer goes this far to slide along it. */
const SHORTEST_RAIL = 40;
/** A new line that arrives at the next one would lie on top of it. */
const FARTHEST_CUT = 0.95;
const MOST_CUTS = 100;
/** Looks round at once. An even number leaves only faces with four corners where edges meet. */
const BEVEL_SEGMENTS = 4;
/** Beyond this many view distances the pointer is as good as at the horizon. */
const FARTHEST = 50;

/** Whether something that is taken from the one place to the other would be lost out of sight. */
export const isTooFar = (from: Vec3, to: Vec3, { distance }: CameraState): boolean =>
  Math.hypot(...subtract(to, from)) > FARTHEST * distance;

/** A round length near ten pixels: 1, 2 or 5 times a power of ten. */
export function snapStep(metresPerPixelThere: number): number {
  const wanted = metresPerPixelThere * 10;
  const power = 10 ** Math.floor(Math.log10(wanted));
  const factor = [1, 2, 5].find((step) => step * power >= wanted * 0.999) ?? 10;
  // Through text, so that 3 * 0.1 does not become 0.30000000000000004.
  return Number((factor * power).toPrecision(1));
}

/** Works on pointer places that Shift has already slowed down. */
interface PlainDrag {
  follow(pointer: ScreenPoint, snap: boolean): TransformStep | null;
  /** Only for tools that can dock. */
  dock?(dock: Dock): TransformStep;
  /** The first number of a drag decides the direction: where the object has been going so far. */
  type(value: number, metres?: number): TransformStep | null;
  toggleAxis?(axis: Axis): void;
}

export function startTransformDrag(start: DragStart): TransformDrag {
  let real = start.pointer;
  let counted = start.pointer;
  const starters = {
    ...{ move: startMove, rotate: startRotate, resize: startResize },
    ...{ extrude: startExtrude, inset: startInset, bevel: startBevel },
    ...{ slide: startSlide, cutLoop: startCut },
    rip: startRip,
  };
  const drag = starters[start.handle.tool](start);
  return {
    update({ pointer, fine, snap, dock = null, typed = null, unit }) {
      const speed = fine ? FINE : 1;
      counted = {
        x: counted.x + (pointer.x - real.x) * speed,
        y: counted.y + (pointer.y - real.y) * speed,
      };
      real = pointer;
      if (typed !== null) return drag.type(typed, unit);
      return (dock && drag.dock?.(dock)) ?? drag.follow(counted, snap);
    },
    toggleAxis: (axis) => drag.toggleAxis?.(axis),
  };
}

function startMove(start: DragStart): PlainDrag {
  const { handle, target, camera, size, pointer, grabbed, typedLength = 1 } = start;
  const from = handle.axis === null ? (grabbed ?? target.center) : target.center;
  let locked = handle.axis;
  let last: Vec3 = [0, 0, 0];
  const step = stepAt(camera, size, from);
  const axes = handleAxes('move', target) ?? WORLD_AXES;
  const isOwn = axes !== WORLD_AXES;
  /** How far a way goes along each of the axes. */
  const along = (way: Vec3): Vec3 =>
    isOwn ? (axes.map((axis) => tidy(dot(way, axis))) as Vec3) : way;

  const placeOf = (at: ScreenPoint): Vec3 | null => {
    const ray = rayThrough(camera, at, size);
    const point =
      locked === null
        ? meetPlane(ray, from, freePlane(camera))
        : nearestOnLine(ray, from, axes[locked]);
    return point && !isTooFar(from, point, camera) ? point : null;
  };
  const by = (offset: Vec3): TransformStep => {
    const { objects } = target;
    return {
      command: objects
        ? { name: 'object.move', params: { objects, offset } }
        : { name: 'mesh.move', params: { offset } },
      info: { kind: 'move', axis: locked, offset, ...(isOwn && { own: along(offset) }) },
    };
  };

  return {
    follow(at, snap) {
      // The start is looked up again as well, because a new axis lock changes its meaning.
      const [now, before] = [placeOf(at), placeOf(pointer)];
      if (!now || !before) return null;
      const offset = subtract(now, before);
      if (isOwn && locked !== null) {
        const length = dot(offset, axes[locked]);
        last = moved([0, 0, 0], axes[locked], snap ? roundTo(length, step) : length);
        return by(last);
      }
      for (const axis of AXES) {
        if (locked !== null && axis !== locked) offset[axis] = 0;
        else if (snap && Math.abs(offset[axis]) > 1e-9) {
          // Onto the grid, not only in steps: crooked positions become round ones.
          offset[axis] = roundTo(target.base[axis] + offset[axis], step) - target.base[axis];
        }
      }
      last = offset;
      return by(offset);
    },
    dock({ from: own, to }) {
      last = subtract(to, own);
      if (locked !== null) last = moved([0, 0, 0], axes[locked], dot(last, axes[locked]));
      return by(last);
    },
    type(value, metres = typedLength) {
      const way = along(last);
      locked ??= longest(way);
      const length = value * metres;
      return by(moved([0, 0, 0], axes[locked], way[locked] < 0 ? -length : length));
    },
    toggleAxis(axis) {
      locked = locked === axis ? null : axis;
      last = [0, 0, 0];
    },
  };
}

/** Parts are torn off and go along with the pointer as if they were moved. */
function startRip(start: DragStart): PlainDrag {
  const drag = startMove(start);
  const torn = (step: TransformStep | null): TransformStep | null => {
    if (step?.info.kind !== 'move') return step;
    const { offset } = step.info;
    return { command: { name: 'mesh.rip', params: { offset } }, info: step.info };
  };
  return {
    follow: (at, snap) => torn(drag.follow(at, snap)),
    type: (value, metres) => torn(drag.type(value, metres)),
    toggleAxis: (axis) => drag.toggleAxis?.(axis),
  };
}

function startRotate({ handle, target, camera, size, pointer }: DragStart): PlainDrag {
  const axis = handle.axis ?? 2;
  const direction = (handleAxes('rotate', target) ?? WORLD_AXES)[axis];
  const angleOf = isEdgeOn(direction, camera)
    ? angleAlongRing(direction, camera, pointer)
    : angleInPlane(direction, target.center, camera, size);
  let last = angleOf(pointer) ?? 0;
  let turned = 0;
  const by = (angle: number): TransformStep => {
    const { objects, center: pivot, frame } = target;
    const turn: CommandParams<'mesh.rotate'> = { axis: [...direction], angle, pivot };
    // The core counts along the axes that are named beside it.
    const framed = frame && { axis: [...WORLD_AXES[axis]] as Vec3, ...frame.params };
    return {
      command: objects
        ? { name: 'object.rotate', params: { objects, ...turn, ...framed } }
        : { name: 'mesh.rotate', params: turn },
      info: { kind: 'rotate', axis, angle },
    };
  };
  return {
    follow(at, snap) {
      const angle = angleOf(at);
      if (angle === null) return null;
      // Small steps instead of the difference, so that several full turns are possible.
      const change = angle - last;
      turned += change - 2 * Math.PI * Math.round(change / (2 * Math.PI));
      last = angle;
      return by(snap ? roundTo(turned, ANGLE_STEP) : turned);
    },
    type(degrees) {
      const angle = (degrees * Math.PI) / 180;
      return by(turned < 0 ? -angle : angle);
    },
  };
}

/** The ring is seen from the side: moving along the visible line turns the object. */
const isEdgeOn = (axis: Vec3, camera: CameraState) =>
  Math.abs(dot(axis, cameraBasis(camera).back)) < 0.25;

function angleInPlane(axis: Vec3, center: Vec3, camera: CameraState, size: ScreenSize) {
  const [u, v] = acrossFrom(axis);
  return (at: ScreenPoint) => {
    const point = meetPlane(rayThrough(camera, at, size), center, axis);
    if (!point) return null;
    const arm = subtract(point, center);
    return Math.atan2(dot(arm, v), dot(arm, u));
  };
}

function angleAlongRing(axis: Vec3, camera: CameraState, pointer: ScreenPoint) {
  const { right, up, back } = cameraBasis(camera);
  // In front of the middle the ring runs in this direction.
  const along = cross(axis, back);
  const [x, y] = [dot(along, right), -dot(along, up)];
  const length = Math.hypot(x, y) || 1;
  return (at: ScreenPoint) =>
    ((at.x - pointer.x) * x + (at.y - pointer.y) * y) / length / RING_RADIUS;
}

function startResize(start: DragStart): PlainDrag {
  const { handle, target, camera, size, pointer, typedLength = 1 } = start;
  const { axis } = handle;
  const direction = axis === null ? undefined : handleAxes('resize', target)?.[axis];
  const reachOf = (at: ScreenPoint) => {
    if (!direction) return null;
    const point = nearestOnLine(rayThrough(camera, at, size), target.center, direction);
    return point && dot(subtract(point, target.center), direction);
  };
  const reach = reachOf(pointer);
  const step = stepAt(camera, size, target.center);
  // The size is measured along the object's own axes. Along others there is only a factor.
  const own = axis === null ? undefined : target.ownAxes?.[axis];
  const isMeasured = !direction || (own !== undefined && dot(own, direction) > 1 - 1e-6);
  const before = isMeasured ? target.size : null;
  /** The side that a number means; 0 when there is none, then a factor is meant. */
  const length = before?.[axis ?? longest(before)] ?? 0;

  const factorOf = (at: ScreenPoint): number | null => {
    if (!direction) {
      // To the right or up is larger.
      return Math.exp((at.x - pointer.x - (at.y - pointer.y)) / UNIFORM_PIXELS);
    }
    const now = reachOf(at);
    return now === null || !reach ? null : now / reach;
  };
  /** Rounds the real size, not the factor: people think "30 cm", not "1.3 times". */
  const rounded = (factor: number) =>
    length === 0
      ? Math.max(roundTo(factor, 0.1), 0.1)
      : Math.max(roundTo(length * factor, step), step) / length;
  const by = (wanted: number): TransformStep => {
    const factor = Math.max(wanted, SMALLEST_FACTOR);
    const factors = AXES.map((side) => (axis === null || side === axis ? factor : 1)) as Vec3;
    const { objects, base: pivot, frame } = target;
    return {
      command: objects
        ? { name: 'object.resize', params: { objects, factor: factors, pivot, ...frame?.params } }
        : { name: 'mesh.resize', params: { factor: factors, pivot } },
      info: {
        ...{ kind: 'resize', axis, factor },
        size: before && (before.map((side, index) => side * (factors[index] ?? 1)) as Vec3),
      },
    };
  };

  return {
    follow(at, snap) {
      const factor = factorOf(at);
      return factor === null ? null : by(snap ? rounded(factor) : factor);
    },
    // A zero is usually the start of "0,5".
    type: (value, metres = typedLength) =>
      value > 0 ? by(length === 0 ? value : (value * metres) / length) : null,
  };
}

/** Follows the pointer along the direction in which the parts are pulled. */
function startExtrude(start: DragStart): PlainDrag {
  const { target, camera, size, pointer, grabbed, typedLength = 1 } = start;
  const from = grabbed ?? target.center;
  const direction = pullArrow('extrude', target, camera);
  const step = stepAt(camera, size, from);
  const perPixel = scaleAt(camera, size, from);
  const reachOf = (at: ScreenPoint): number | null => {
    // Without a direction on the screen, to the right or up is outwards.
    if (!direction) return (at.x - pointer.x - (at.y - pointer.y)) * perPixel;
    const point = nearestOnLine(rayThrough(camera, at, size), from, direction);
    if (!point) return null;
    const reach = dot(subtract(point, from), direction);
    return Math.abs(reach) > FARTHEST * camera.distance ? null : reach;
  };
  const before = reachOf(pointer) ?? 0;
  let last = 0;
  const by = (distance: number): TransformStep => ({
    command: { name: 'mesh.extrude', params: { distance } },
    info: { kind: 'extrude', distance },
  });
  return {
    follow(at, snap) {
      const reach = reachOf(at);
      if (reach === null) return null;
      last = snap ? roundTo(reach - before, step) : reach - before;
      return by(last);
    },
    // As high as the place, wherever it is.
    dock({ from: own, to }) {
      last = target.pull ? dot(subtract(to, own), target.pull) : last;
      return by(last);
    },
    type: (value, metres = typedLength) => by((last < 0 ? -value : value) * metres),
  };
}

/** The frame grows as the pointer goes from where it took the face towards its middle. */
function startInset({ target, camera, size, pointer, typedLength = 1 }: DragStart): PlainDrag {
  const step = stepAt(camera, size, target.center);
  const perPixel = scaleAt(camera, size, target.center);
  const middle = project(camera, size, target.center) ?? pointer;
  const [x, y] = [middle.x - pointer.x, middle.y - pointer.y];
  const away = Math.hypot(x, y);
  const pixelsOf = (at: ScreenPoint) =>
    away < MIDDLE_ROOM
      ? Math.hypot(at.x - pointer.x, at.y - pointer.y)
      : ((at.x - pointer.x) * x + (at.y - pointer.y) * y) / away;
  const by = (wanted: number): TransformStep => {
    const thickness = Math.max(wanted, 0);
    return {
      command: { name: 'mesh.inset', params: { thickness } },
      info: { kind: 'inset', thickness },
    };
  };
  return {
    follow(at, snap) {
      const thickness = pixelsOf(at) * perPixel;
      return by(snap ? roundTo(thickness, step) : thickness);
    },
    type: (value, metres = typedLength) => by(value * metres),
  };
}

/** The farther the pointer goes from where it began, in any direction, the wider the rounding. */
function startBevel(start: DragStart): PlainDrag {
  const { target, camera, size, pointer, grabbed, typedLength = 1, room } = start;
  const from = grabbed ?? target.center;
  const step = stepAt(camera, size, from);
  const perPixel = scaleAt(camera, size, from);
  const by = (wanted: number): TransformStep => {
    // The core stops there as well, but the label and the panel should show the real width.
    const width = Math.min(Math.max(wanted, 0), room ?? Infinity);
    return {
      command: { name: 'mesh.bevel', params: { width, segments: BEVEL_SEGMENTS } },
      info: { kind: 'bevel', width },
    };
  };
  return {
    follow(at, snap) {
      const width = Math.hypot(at.x - pointer.x, at.y - pointer.y) * perPixel;
      return by(snap ? roundTo(width, step) : width);
    },
    type: (value, metres = typedLength) => by(value * metres),
  };
}

/** Lines run along the edges beside them, as far as the pointer goes along the same edges. */
function startSlide(start: DragStart): PlainDrag {
  if (start.pointRails) return startSlidePoint(start.pointRails, start);
  const shareOf = alongRail(start);
  let last = 0;
  const by = (wanted: number): TransformStep => {
    const amount = clamp(wanted, 1);
    return {
      command: { name: 'mesh.slide', params: { amount } },
      info: { kind: 'slide', amount },
    };
  };
  return {
    follow(at, snap) {
      last = snap ? roundTo(shareOf(at), 0.1) : shareOf(at);
      return by(last);
    },
    type: (percent) => by((last < 0 ? -percent : percent) / 100),
  };
}

/** A point takes the edge that the pointer goes along, and stays between its two ends. */
function startSlidePoint(
  { from, ends }: PointRails,
  { camera, size, pointer }: DragStart,
): PlainDrag {
  const middle = project(camera, size, from);
  const ways = ends.flatMap((end) => {
    const there = project(camera, size, end);
    if (!there || !middle) return [];
    const [x, y] = [there.x - middle.x, there.y - middle.y];
    const length = Math.hypot(x, y);
    // Seen from its end an edge is only a dot, and nobody can go along it.
    if (length < 1) return [];
    const depth = there.depth / middle.depth;
    return { direction: subtract(end, from), x: x / length, y: y / length, length, depth };
  });
  let last: (typeof ways)[number] | undefined;
  const by = ({ direction }: (typeof ways)[number], wanted: number): TransformStep => {
    const amount = Math.min(Math.max(wanted, 0), 1);
    return {
      command: { name: 'mesh.slidePoints', params: { direction, amount } },
      info: { kind: 'slide', amount },
    };
  };
  return {
    follow(at, snap) {
      const pixelsAlong = (way: ScreenPoint) =>
        (at.x - pointer.x) * way.x + (at.y - pointer.y) * way.y;
      const [first, ...others] = ways;
      if (!first) return null;
      last = others.reduce(
        (best, way) => (pixelsAlong(way) > pixelsAlong(best) ? way : best),
        first,
      );
      const wanted = pixelsAlong(last) / Math.max(last.length, SHORTEST_RAIL);
      const seen = Math.min(Math.max(wanted, 0), 1);
      // Halfway on the screen is not halfway along an edge that leads away from the viewer.
      const share = seen / (last.depth * (1 - seen) + seen);
      return by(last, snap ? roundTo(share, 0.1) : share);
    },
    type: (percent) => (last ? by(last, percent / 100) : null),
  };
}

/** The new line is there from the beginning; dragging slides it, and a number makes several. */
function startCut(start: DragStart): PlainDrag {
  const { edge } = start;
  const shareOf = alongRail(start);
  let [cuts, share] = [1, 0];
  const by = (): TransformStep => {
    // Several lines keep the distance to each other, so there is less room for them.
    const slide = clamp((share * (cuts + 1)) / 2, FARTHEST_CUT);
    return {
      command: { name: 'mesh.cutLoop', params: { edge, cuts, slide } },
      info: { kind: 'cutLoop', cuts, slide },
    };
  };
  return {
    follow(at, snap) {
      share = snap ? roundTo(shareOf(at), 0.1) : shareOf(at);
      return by();
    },
    type(value) {
      cuts = Math.min(Math.max(Math.round(value), 1), MOST_CUTS);
      return by();
    },
  };
}

/** How far the pointer has gone towards the two ends of a rail: from -1 to 1. */
function alongRail({ rail, camera, size, pointer }: DragStart) {
  const middle = rail && project(camera, size, rail.from);
  const towards = (end: Vec3 | undefined) => {
    const there = end && project(camera, size, end);
    if (!there || !middle) return null;
    const [x, y] = [there.x - middle.x, there.y - middle.y];
    const length = Math.hypot(x, y);
    const whole = length * Math.max(length, SHORTEST_RAIL);
    return length < 1 ? null : { x: x / whole, y: y / whole };
  };
  const [ahead, behind] = [towards(rail?.forward), towards(rail?.back)];
  return (at: ScreenPoint) => {
    const share = (way: ScreenPoint | null) =>
      way ? (at.x - pointer.x) * way.x + (at.y - pointer.y) * way.y : 0;
    const [forward, back] = [share(ahead), share(behind)];
    return back > Math.max(forward, 0) ? clamp(-back, 1) : clamp(Math.max(forward, 0), 1);
  };
}

const clamp = (value: number, most: number) => Math.min(Math.max(value, -most), most);

const longest = (sides: Vec3): Axis =>
  AXES.reduce((best, side) => (Math.abs(sides[side]) > Math.abs(sides[best]) ? side : best));

/** The ground seen from above; from the side it would be a line, so a wall facing the viewer. */
function freePlane(camera: CameraState): Vec3 {
  const { back } = cameraBasis(camera);
  return Math.abs(back[2]) > 0.25 ? [0, 0, 1] : [back[0], back[1], 0];
}

type LineOfSight = ReturnType<typeof rayThrough>;

function meetPlane({ origin, direction }: LineOfSight, point: Vec3, normal: Vec3): Vec3 | null {
  const slope = dot(direction, normal);
  if (Math.abs(slope) < 1e-6) return null;
  const distance = dot(subtract(point, origin), normal) / slope;
  return distance > 0 ? moved(origin, direction, distance) : null;
}

/** The point of the line through `point` that the line of sight passes most closely. */
function nearestOnLine({ origin, direction }: LineOfSight, point: Vec3, axis: Vec3): Vec3 | null {
  const between = subtract(point, origin);
  const [a, b, c] = [dot(direction, direction), dot(direction, axis), dot(axis, axis)];
  const determinant = a * c - b * b;
  if (determinant < 1e-6 * a * c) return null;
  const along = (b * dot(direction, between) - a * dot(axis, between)) / determinant;
  return moved(point, axis, along);
}

const scaleAt = (camera: CameraState, size: ScreenSize, point: Vec3): number =>
  metresPerPixel(project(camera, size, point)?.depth ?? camera.distance, size);

const stepAt = (camera: CameraState, size: ScreenSize, point: Vec3): number =>
  snapStep(scaleAt(camera, size, point));

/** Without the dust of a calculation, which would be shown as a height. */
const tidy = (value: number) => (Math.abs(value) < 1e-9 ? 0 : value);

const roundTo = (value: number, step: number) => Math.round(value / step) * step;
