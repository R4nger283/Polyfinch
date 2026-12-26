/** Draws a line on a flat sheet in the scene, of which the core makes a body. */
import { CoreError, type CoreSession, type Outline } from '../session';
import { metresPerPixel, project, rayThrough, type ScreenSize } from './camera';
import { tidied } from './freehand';
import type { Drag, Modifiers } from './gestures';
import type { LineTool } from './lineKeys';
import {
  degreesOf,
  GROUND,
  isLevel,
  meet,
  placeOn,
  sheetAtAxis,
  sheetOnFace,
  uprightSheet,
  type Sheet,
  type Spot,
} from './sheet';
import { roundLength } from './roundLength';
import { isTooFar, snapStep } from './transform-drag';
import type { CameraState, ScreenPoint, SketchBody, SketchInfo } from './types';
import { amountIn, typeInto } from './typing';
import type { Vec3 } from './vectors';

/** How far beside the start of the line, a corner or the axis a click may be, in CSS pixels. */
const REACH = 10;
/** So near to it a line becomes exactly level, or ends as far as another corner does. */
const STRAIGHT_REACH = 6;
/** This near to the last place a click means it again, like the second one of a double click. */
const SAME_PLACE = 4;
/** A shorter stroke is a click of a hand that shakes. */
const SHORTEST_STROKE = 12;
/** Who draws around something in one stroke may miss the start by this part of the way. */
const GAP = 0.15;
/** For so long the second click of a double click may come, after the first one was the last. */
const DOUBLE_CLICK_MS = 500;
/** Whoever looks from a lower place than this draws on a wall and not on the ground, in radians. */
const LOW = 0.17;
/** How thick a body becomes at first, as a part of the longer side of what was drawn. */
const THICKNESS = 0.15;
/** Looks round, and its edges can still be counted. */
const SEGMENTS = 32;
/** Half of the square that shows how the sheet lies, in CSS pixels. */
const PATCH = 14;

export interface SketcherOptions {
  session: Pick<
    CoreSession,
    'rayQuery' | 'faceCorners' | 'objects' | 'execute' | 'placeForOutline'
  >;
  camera: () => CameraState;
  /** What is in the middle of the part of the view that nothing covers. */
  middle: () => Vec3;
  /** Always up to date; read again at every use. */
  size: ScreenSize;
  /** Null while nothing can be drawn. */
  onChange: (info: SketchInfo | null) => void;
  /** Why no body came of the line. */
  onProblem: (error: CoreError) => void;
  /** There was nothing to draw on, or a drawing that was begun is seen from its edge. */
  onMissed: (isOpen: boolean) => void;
  /** The line has become a body, which is selected now. */
  onMade: () => void;
}

export interface Sketcher extends LineTool {
  setOn(on: boolean): void;
  setBody(body: SketchBody): void;
  setSnapping(toGrid: boolean): void;
  /** Metres that a typed 1 stands for. */
  setTypedLength(metres: number): void;
  hover(point: ScreenPoint | null, modifiers: Modifiers): void;
  /** Adds a corner there; at the first one it closes the line and makes the body. */
  click(point: ScreenPoint, modifiers: Modifiers): void;
  /** Draws by hand for as long as the button is held. */
  start(point: ScreenPoint, modifiers: Modifiers): Drag;
  /** After its two clicks were handled as clicks. */
  doubleClick(): void;
  /** Whether a click there only belongs to the one that has just finished the line. */
  isAfterLast(point: ScreenPoint): boolean;
  /** Forgets the line. */
  clear(): void;
  /** The view shows something else now, or in another size. */
  refresh(): void;
}

/** Where the next click goes. */
interface Aim {
  sheet: Sheet;
  spot: Spot;
  /** The click finishes the line. */
  closes: boolean;
  /** It has found something: a corner, the axis, the grid. */
  snaps: boolean;
  /** Places that it is level with, or straight above or below. */
  guides: Spot[];
}

export function createSketcher(options: SketcherOptions): Sketcher {
  const { session, camera, middle, size, onChange, onProblem, onMissed, onMade } = options;
  let on = false;
  let body: SketchBody = 'thick';
  let snapsToGrid = false;
  let typedLength = 1;
  /** The one that is drawn on; null before the first place. */
  let sheet: Sheet | null = null;
  /** What each click or stroke has added. */
  let steps: Spot[][] = [];
  let aim: Aim | null = null;
  /** The stroke while it is being drawn. */
  let stroke: readonly ScreenPoint[] = [];
  let typed = '';
  /** Where the pointer was last, for a length that is being typed. */
  let last: { point: ScreenPoint; modifiers: Modifiers } | null = null;
  let finished: { point: ScreenPoint; time: number } | null = null;
  /** Whether the last click has added something. */
  let isTaken = false;

  const seen = (on: Sheet, spot: Spot): ScreenPoint | null => {
    const at = project(camera(), size, placeOn(on, spot));
    return at && { x: at.x, y: at.y };
  };
  const spotUnder = (on: Sheet, point: ScreenPoint) => meet(on, rayThrough(camera(), point, size));
  const pixelsFrom = (point: ScreenPoint, on: Sheet, spot: Spot) => {
    const at = seen(on, spot);
    return at ? away(at, point) : Infinity;
  };

  /** What the pointer would draw on there if it began now. */
  function sheetUnder(point: ScreenPoint): Sheet | null {
    const view = camera();
    if (body === 'turned') return sheetAtAxis(view, middle());
    const ray = rayThrough(view, point, size);
    const hit = session.rayQuery(ray);
    if (hit) {
      const owner = session.objects().find(({ id }) => id === hit.object);
      const corners = session.faceCorners(hit.object, hit.face);
      const face = owner && sheetOnFace(corners, owner.transform, ray.direction);
      if (!face) return null;
      // A plan lies a little below the ground, so that the grid is still seen on it.
      const isPlan = owner.image && isLevel(face) && face.origin[2] < 0;
      return isPlan && -face.origin[2] < view.distance / 100 ? GROUND : face;
    }
    return Math.abs(view.pitch) < LOW ? uprightSheet(view) : GROUND;
  }

  function aimAt(point: ScreenPoint, { ctrlKey }: Modifiers): Aim | 'last' | null {
    const under = sheet ?? sheetUnder(point);
    const met = under && spotUnder(under, point);
    if (!under || !met || isTooFar(camera().target, placeOn(under, met), camera())) return null;
    const places = steps.flat();
    const [first, end] = [places[0], places.at(-1)];
    if (typed === '') {
      const pixels = (spot: Spot) => pixelsFrom(point, under, spot);
      if (first && places.length > 2 && pixels(first) <= REACH) {
        return { sheet: under, spot: first, closes: true, snaps: true, guides: [] };
      }
      if (end && pixels(end) <= SAME_PLACE) return 'last';
    }
    const next = heldOn({ sheet: under, spot: met, ...FREE }, point, ctrlKey);
    return end ? asLong(next, end) : next;
  }

  /** At a corner, the axis, the grid or in line with another place, if there is one so near. */
  function heldOn(free: Aim, point: ScreenPoint, ctrlKey: boolean): Aim {
    const corner = body === 'thick' ? cornerNear(free.sheet, point) : null;
    if (corner) return { ...free, spot: corner, snaps: true };
    const next =
      snapsToGrid !== ctrlKey
        ? { ...free, spot: onGrid(free.sheet, free.spot), snaps: true }
        : straightened(free, point);
    return body === 'turned' ? atAxis(next, point) : next;
  }

  /** The corner of the face under the pointer, if it lies on the sheet. */
  function cornerNear(under: Sheet, point: ScreenPoint): Spot | null {
    const ray = rayThrough(camera(), point, size);
    const hit = session.rayQuery(ray);
    if (!hit) return null;
    let [nearest, reach]: [Spot | null, number] = [null, REACH];
    for (const corner of session.faceCorners(hit.object, hit.face)) {
      const spot = flatten(under, corner);
      const distance = spot ? pixelsFrom(point, under, spot) : Infinity;
      if (distance < reach) [nearest, reach] = [spot, distance];
    }
    return nearest;
  }

  function onGrid(under: Sheet, spot: Spot): Spot {
    const depth = project(camera(), size, placeOn(under, spot))?.depth ?? camera().distance;
    const step = snapStep(metresPerPixel(depth, size));
    const round = (value: number) => Number((Math.round(value / step) * step).toPrecision(9));
    return [round(spot[0]), round(spot[1])];
  }

  /** Level with an earlier corner, or straight above or below one, if it nearly is. */
  function straightened(next: Aim, point: ScreenPoint): Aim {
    // Of what was drawn by hand only the ends: it has too many places.
    const corners = steps.flatMap((step) => [step[0], step.at(-1)]) as Spot[];
    const end = corners.at(-1);
    // What is turned stands on the ground.
    if (body === 'turned') corners.push([0, 0]);
    let [spot, guides]: [Spot, Spot[]] = [next.spot, []];
    for (const axis of [0, 1] as const) {
      let [nearest, reach]: [Spot | null, number] = [null, STRAIGHT_REACH];
      for (const corner of corners) {
        const moved: Spot = axis === 0 ? [corner[0], next.spot[1]] : [next.spot[0], corner[1]];
        const distance = pixelsFrom(point, next.sheet, moved);
        // The one drawn last goes before others: they are often level with each other.
        if (distance <= reach) [nearest, reach] = [corner, distance];
      }
      if (!nearest) continue;
      spot = axis === 0 ? [nearest[0], spot[1]] : [spot[0], nearest[1]];
      if (nearest !== end) guides = [...guides, nearest];
    }
    return { ...next, spot, guides };
  }

  /** One half is drawn, on either side of the axis. The line ends where it gets there. */
  function atAxis(next: Aim, point: ScreenPoint): Aim {
    const places = steps.flat();
    const side = sideOf(places);
    const [x, y] = next.spot;
    const onAxis: Spot = [0, y];
    const isThere = x * side < 0 || pixelsFrom(point, next.sheet, onAxis) <= REACH;
    if (!isThere) return next;
    // From a line that is level all the way nothing could be turned yet: it goes on from there.
    const isDone = side !== 0 && places.some(([, height]) => height !== y);
    return { ...next, spot: onAxis, snaps: true, closes: isDone };
  }

  /** In the same direction, but as far as was typed. */
  function asLong(next: Aim, end: Spot): Aim {
    const { typed: number, unit = typedLength } = amountIn(typed);
    const [x, y] = [next.spot[0] - end[0], next.spot[1] - end[1]];
    const length = Math.hypot(x, y);
    if (number === null || length === 0) return next;
    const factor = (number * unit) / length;
    return { ...next, spot: [end[0] + x * factor, end[1] + y * factor], closes: false };
  }

  function show() {
    if (!on) return;
    const current =
      sheet ?? aim?.sheet ?? (body === 'turned' ? sheetAtAxis(camera(), middle()) : null);
    if (!current) {
      onChange({ body, ...NOTHING });
      return;
    }
    const shown = (spots: readonly Spot[]) => spots.flatMap((spot) => given(seen(current, spot)));
    const pair = (from: Spot, to: Spot): readonly [ScreenPoint, ScreenPoint] | null => {
      const [a, b] = [seen(current, from), seen(current, to)];
      return a && b && [a, b];
    };
    const places = steps.flat();
    const end = places.at(-1);
    const to = aim && seen(current, aim.spot);
    const other = ([x, y]: Spot): Spot => [-x, y];
    const ahead = aim && end && !stroke.length ? [end, aim.spot] : [];
    const isTurned = body === 'turned';
    onChange({
      body,
      line: [...shown(places), ...stroke],
      byHand: stroke.length > 0,
      corners: shown(steps.flatMap((step) => (step.length === 1 ? step : []))),
      next: aim &&
        to && {
          ...{ at: to, closes: aim.closes, snaps: aim.snaps },
          length: end ? Math.hypot(aim.spot[0] - end[0], aim.spot[1] - end[1]) : null,
          guides: aim.guides.flatMap((from) => given(pair(from, aim?.spot ?? from))),
        },
      typed: typed || null,
      patch: aim && !end && !isTurned && !stroke.length ? patchAround(aim, shown) : [],
      axis: isTurned ? axisOf(pair) : null,
      floor: isTurned ? pair([-camera().distance, 0], [camera().distance, 0]) : null,
      mirrored: isTurned ? mirroredLine(current, shown([...places, ...ahead].map(other))) : [],
    });
  }

  /** The stroke is still in pixels; what mirrors it lies on the sheet. */
  function mirroredLine(on: Sheet, before: ScreenPoint[]): ScreenPoint[] {
    const spots = stroke.flatMap((point) => given(spotUnder(on, point)));
    return [...before, ...spots.flatMap(([x, y]) => given(seen(on, [-x, y])))];
  }

  /** As long as all of it can be seen. */
  function axisOf(pair: (from: Spot, to: Spot) => readonly [ScreenPoint, ScreenPoint] | null) {
    const { distance } = camera();
    for (const height of [2, 1, 0.5, 0.25]) {
      const line = pair([0, 0], [0, height * distance]);
      if (line) return line;
    }
    return null;
  }

  function patchAround({ sheet: on, spot }: Aim, shown: (spots: Spot[]) => ScreenPoint[]) {
    const depth = project(camera(), size, placeOn(on, spot))?.depth ?? camera().distance;
    const half = PATCH * metresPerPixel(depth, size);
    const corners = [
      [-half, -half],
      [half, -half],
      [half, half],
      [-half, half],
    ] as const;
    return shown(corners.map(([x, y]) => [spot[0] + x, spot[1] + y]));
  }

  function add(on: Sheet, spots: Spot[]) {
    sheet = on;
    steps = [...steps, spots];
    [aim, typed] = [null, ''];
  }

  /** `isClosed`: the line has come back to its start. */
  function make(isClosed: boolean): boolean {
    const places = steps.flat();
    if (!sheet) return false;
    const [outline, position] =
      body === 'thick'
        ? [thick(places), sheet.origin]
        : [turned(places, isClosed), [sheet.origin[0], sheet.origin[1], 0] as Vec3];
    const degrees: Vec3 = body === 'thick' ? degreesOf(sheet) : [0, 0, 0];
    try {
      const place =
        body === 'thick' ? position : session.placeForOutline(outline, position, degrees);
      const params = { outline, position: place, degrees };
      session.execute({ name: 'outline.add', params });
    } catch (error) {
      if (!(error instanceof CoreError) || error.code === 'core.crashed') throw error;
      onProblem(error);
      return false;
    }
    clear();
    onMade();
    return true;
  }

  function clear() {
    [sheet, steps, aim, stroke, typed] = [null, [], null, [], ''];
    show();
  }

  /** Takes the place there and finishes the line if that is where it ends. */
  function take(point: ScreenPoint, modifiers: Modifiers) {
    const found = aimAt(point, modifiers);
    isTaken = found !== null;
    if (found === null) onMissed(steps.length > 0);
    if (found === null || found === 'last') return;
    const { closes, spot } = found;
    const isStart = closes && spot === steps.flat()[0];
    if (!isStart) add(found.sheet, [spot]);
    if (closes && make(isStart)) finished = { point, time: performance.now() };
    else show();
  }

  /** What was drawn by hand, from the press to the release. */
  function takeStroke(points: readonly ScreenPoint[], begin: Aim, modifiers: Modifiers) {
    const [from, to] = [points[0], points.at(-1)] as [ScreenPoint, ScreenPoint];
    const before = steps.flat();
    const isAlone = before.length === 0;
    const { sheet: on } = begin;
    const gap = pixelsFrom(to, on, before[0] ?? begin.spot);
    const length = lengthOf(points);
    const isClosed = isAlone
      ? length > 4 * REACH && gap <= Math.max(GAP * length, REACH)
      : gap <= REACH;
    const drawn = tidied(points, isClosed && isAlone).flatMap((point) =>
      given(spotUnder(on, point)),
    );
    const end = drawn.at(-1);
    if (!end) return;
    // Its two ends hold on to whatever a click would have found there.
    const continues = !isAlone && pixelsFrom(from, on, before.at(-1) as Spot) <= REACH;
    let isDone = isClosed || (isAlone && body === 'turned');
    if (isClosed && !isAlone) drawn.pop();
    if (!isClosed) {
      steps = [...steps, drawn.slice(0, -1)];
      const held = heldOn({ sheet: on, spot: end, ...FREE }, to, modifiers.ctrlKey);
      steps = steps.slice(0, -1);
      drawn[drawn.length - 1] = held.spot;
      isDone ||= held.closes;
    }
    if (continues) drawn.shift();
    else drawn[0] = begin.spot;
    add(on, drawn);
    if (isDone) make(isClosed);
    show();
  }

  function refreshAim() {
    const found = last && aimAt(last.point, last.modifiers);
    aim = found === 'last' ? null : found;
    show();
  }

  const sketcher: Sketcher = {
    setOn(value) {
      if (on === value) return;
      clear();
      on = value;
      last = null;
      if (on) show();
      else onChange(null);
    },
    setBody(value) {
      if (body === value) return;
      body = value;
      clear();
    },
    setSnapping(toGrid) {
      snapsToGrid = toGrid;
    },
    setTypedLength(metres) {
      typedLength = metres;
    },
    isOn: () => on,
    isOpen: () => steps.length > 0,
    hover(point, modifiers) {
      // A length that is being typed still needs its direction.
      if (!point && (typed !== '' || !aim)) return;
      last = point && { point, modifiers };
      refreshAim();
    },
    click: take,
    start(from, modifiers) {
      const points = [from];
      let begin: Aim | null = null;
      return {
        mayBeClick: true,
        move(point, _, passed = []) {
          points.push(...passed);
          if (!begin) {
            if (away(from, point) < SHORTEST_STROKE) return;
            const found = aimAt(from, modifiers);
            const end = steps.flat().at(-1);
            if (found === 'last' && sheet && end) {
              begin = { sheet, spot: end, ...FREE };
            } else if (found && found !== 'last') begin = found;
            else return;
            // The view may turn while the hand draws: from here on it is always this sheet.
            sheet = begin.sheet;
          }
          [stroke, aim, typed] = [points, null, ''];
          show();
        },
        finish(modifiers) {
          stroke = [];
          if (begin) takeStroke(points, begin, modifiers);
          else take(from, modifiers);
        },
        cancel() {
          stroke = [];
          if (steps.length === 0) sheet = null;
          show();
        },
      };
    },
    finish() {
      if (typed === '') {
        if (steps.length > 0) make(false);
        return;
      }
      refreshAim();
      if (aim) add(aim.sheet, [aim.spot]);
      refreshAim();
    },
    doubleClick() {
      if (isTaken && steps.length > 1) make(false);
    },
    isAfterLast: (point) =>
      finished !== null &&
      performance.now() - finished.time < DOUBLE_CLICK_MS &&
      away(finished.point, point) <= SAME_PLACE,
    type(key) {
      if (steps.length === 0) return false;
      // A length has no sign.
      const next = key === '-' ? typed : typeInto(typed, key, true);
      // Behind a number no letter calls another tool, which would take the pencil away.
      if (next === typed) return typed !== '' && key.length === 1;
      if (!last) return true; // Nobody can tell in which direction.
      typed = next;
      refreshAim();
      return true;
    },
    stepBack() {
      if (steps.length === 0) return false;
      if (typed === '') steps = steps.slice(0, -1);
      if (steps.length === 0) sheet = null;
      typed = '';
      refreshAim();
      return true;
    },
    clear,
    refresh() {
      if (on) refreshAim();
    },
  };
  return sketcher;
}

const NOTHING = {
  ...{ line: [], byHand: false, corners: [], next: null, typed: null, patch: [] },
  ...{ axis: null, floor: null, mirrored: [] },
};

/** What the pointer has not found anything for. */
const FREE = { closes: false, snaps: false, guides: [] };

const away = (a: ScreenPoint, b: ScreenPoint) => Math.hypot(a.x - b.x, a.y - b.y);
const given = <T>(it: T | null): T[] => (it ? [it] : []);

const lengthOf = (points: readonly ScreenPoint[]) =>
  points.reduce((sum, point, at) => sum + away(point, points[Math.max(at - 1, 0)] ?? point), 0);

/** 1 or -1: on which side of the axis most of the line lies; 0 while all of it is on the axis. */
function sideOf(places: readonly Spot[]): number {
  const farthest = places.reduce((far, [x]) => (Math.abs(x) > Math.abs(far) ? x : far), 0);
  return Math.sign(farthest);
}

/** Where a place in the world lies on a sheet; null beside it. */
function flatten({ origin, right, up, front }: Sheet, place: Vec3): Spot | null {
  const offset = [place[0] - origin[0], place[1] - origin[1], place[2] - origin[2]] as const;
  const along = (axis: Vec3) => offset[0] * axis[0] + offset[1] * axis[1] + offset[2] * axis[2];
  const spot: Spot = [along(right), along(up)];
  const isOn = Math.abs(along(front)) <= 1e-4 * Math.max(...spot.map(Math.abs), 1e-3);
  return isOn ? spot : null;
}

function thick(places: readonly Spot[]): Outline {
  const side = (axis: 0 | 1) => {
    const all = places.map((spot) => spot[axis]);
    return Math.max(...all) - Math.min(...all);
  };
  const longer = Math.max(side(0), side(1));
  // Without any size there is no area either: the core says so.
  const height = longer > 0 ? roundLength(THICKNESS * longer) : THICKNESS;
  return { corners: places.map(([x, y]) => [x, y]), body: { kind: 'thick', height } };
}

/** Stands on the ground, and an open line goes to the axis at both ends. */
function turned(places: readonly Spot[], isClosed: boolean): Outline {
  const side = sideOf(places) || 1;
  const lowest = Math.min(...places.map(([, y]) => y));
  const half = places.map(([x, y]): [number, number] => [Math.max(x * side, 0), y - lowest]);
  const [first, last] = [half[0], half.at(-1)];
  const atAxis = (corner: [number, number] | undefined): [number, number][] =>
    isClosed || !corner || corner[0] === 0 ? [] : [[0, corner[1]]];
  const corners = [...atAxis(first), ...half, ...atAxis(last)];
  return { corners, body: { kind: 'turned', segments: SEGMENTS } };
}
