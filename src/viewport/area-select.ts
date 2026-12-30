/** Selecting with a drawn outline or a round brush, both of whole objects and of their parts. */
import type { Command, CoreSession, EditInfo, Elements, ScreenArea } from '../session';
import { createBrushRing, createPace } from './brush';
import type { ScreenSize } from './camera';
import type { Drag, Modifiers } from './gestures';
import { boxMode, combineSelection, type SelectionMode } from './selection';
import { screenViewOf } from './sight';
import type { AreaTool, CameraState, ScreenPoint, SelectionArea } from './types';

export interface AreaSelectorOptions {
  session: CoreSession;
  camera: () => CameraState;
  size: ScreenSize;
  /** Whether the surfaces can be seen through, so that parts behind them can be chosen too. */
  isThrough: () => boolean;
  requestDraw: () => void;
  /** What to show of it: the line as far as it is drawn, or the brush. */
  onArea: (area: SelectionArea | null) => void;
  /** The wheel has changed how wide the brush is, in CSS pixels. */
  onBrushSize: (size: number) => void;
}

export interface AreaSelector {
  tool(): AreaTool | null;
  setTool(tool: AreaTool | null): void;
  setBrushSize(size: number): void;
  hover(point: ScreenPoint | null): void;
  /** Selects what the line goes around as soon as it ends. */
  outline(start: ScreenPoint): Drag;
  /** Selects what it touches while it moves, beginning with the press. */
  brush(start: ScreenPoint, modifiers: Modifiers): Drag;
  turnWheel(pixels: number): void;
  /**
   * For every frame, before it is drawn: selects what the brush has touched since the last one.
   * True if that took so long that the drawing should wait for the next frame.
   */
  advance(): boolean;
  /** Whether there is something to do in the next frame. */
  isWaiting(): boolean;
}

/** Points of the line that are closer to each other add nothing, in CSS pixels. */
const CLOSEST_POINTS = 2;
/**
 * An outline narrower than this goes around nothing, for example an exactly level line. It then
 * takes what lies as close to it as this, in CSS pixels.
 */
const LINE_REACH = 3;
/** And if it does not get farther than this either, it was a click whose pointer has slipped. */
const LONGEST_SLIP = 12;

export function createAreaSelector(options: AreaSelectorOptions): AreaSelector {
  const { session, camera, size, isThrough, requestDraw, onArea, onBrushSize } = options;
  let tool: AreaTool | null = null;
  const ring = createBrushRing({ onArea, onSize: onBrushSize });
  const pace = createPace(requestDraw);
  const collect = () => {
    const view = () => screenViewOf(camera(), size, isThrough());
    const edited = session.editInfo();
    return edited ? collectParts(session, view, edited) : collectObjects(session, view);
  };

  return {
    tool: () => tool,
    setTool(next) {
      tool = next;
      ring.setOn(next === 'brushSelect');
    },
    setBrushSize(next) {
      ring.setSize(next);
    },
    hover(point) {
      ring.moveTo(point);
    },
    outline(start) {
      const points = [start];
      let isShown = false;
      const hide = () => {
        if (isShown) onArea(null);
        isShown = false;
      };
      return {
        move(point) {
          const last = points.at(-1) ?? start;
          if (Math.hypot(point.x - last.x, point.y - last.y) < CLOSEST_POINTS) return;
          points.push(point);
          onArea({ kind: 'outline', points: [...points] });
          isShown = true;
        },
        finish(modifiers) {
          hide();
          const found = collect();
          const path = points.map(numbersOf);
          found.add(
            extentOf(points).width < LINE_REACH
              ? { kind: 'brush', path, radius: LINE_REACH }
              : { kind: 'outline', points: path },
          );
          const command = found.command(boxMode(modifiers));
          if (command) session.execute(command);
        },
        cancel: hide,
        isClick() {
          const { length, width } = extentOf(points);
          return width < LINE_REACH && length < LONGEST_SLIP;
        },
      };
    },
    brush(start, modifiers) {
      const found = collect();
      let mode = boxMode(modifiers);
      let shownMode: SelectionMode | null = null;
      let isPreviewed = false;
      /** Since the last step. It begins where that one ended, so that nothing is jumped over. */
      let path = [start];
      const step = () => {
        const hasMore = found.add({
          ...{ kind: 'brush', path: path.map(numbersOf), radius: ring.size() / 2 },
        });
        path = path.slice(-1);
        if (!hasMore && mode === shownMode) return;
        shownMode = mode;
        const command = found.command(mode);
        if (command) session.preview(command);
        else if (isPreviewed) session.cancel();
        isPreviewed = command !== null;
      };
      const end = () => {
        pace.end();
        ring.press(false);
      };
      ring.moveTo(start);
      ring.press(true);
      pace.begin(step);
      return {
        move(point, now) {
          mode = boxMode(now);
          path.push(point);
          ring.moveTo(point);
          pace.ask();
        },
        finish(now) {
          mode = boxMode(now);
          pace.catchUp();
          if (mode !== shownMode) step();
          end();
          if (isPreviewed) session.commit();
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

const numbersOf = ({ x, y }: ScreenPoint): [number, number] => [x, y];

/** How far a line gets from where it begins, and how wide it is across this direction. */
function extentOf(points: readonly ScreenPoint[]) {
  const nowhere = { x: 0, y: 0 };
  const [start = nowhere] = points;
  const ways = points.map(({ x, y }) => ({ x: x - start.x, y: y - start.y }));
  const lengthOf = ({ x, y }: ScreenPoint) => Math.hypot(x, y);
  const far = ways.reduce((a, b) => (lengthOf(b) > lengthOf(a) ? b : a), nowhere);
  const length = lengthOf(far);
  let [least, most] = [0, 0];
  for (const { x, y } of ways) {
    const aside = (x * far.y - y * far.x) / (length || 1);
    [least, most] = [Math.min(least, aside), Math.max(most, aside)];
  }
  return { length, width: most - least };
}

/** What an outline or the way of a brush has come upon so far. */
export interface Collection {
  /** Whether there was anything new in the area. */
  add(area: ScreenArea): boolean;
  /**
   * Selects it, always counted from what was selected in the beginning. Null when nothing would
   * be different.
   */
  command(how: SelectionMode): Command | null;
}

type ViewNow = () => ReturnType<typeof screenViewOf>;

/** Groups count as a whole, as with a click. */
export function collectObjects(session: CoreSession, view: ViewNow): Collection {
  const before = session.objects().flatMap(({ id, selected }) => (selected ? [id] : []));
  const found = new Set<number>();
  return {
    add(area) {
      const known = found.size;
      session.withGroups(session.objectsInArea(view(), area)).forEach((id) => found.add(id));
      return found.size > known;
    },
    command: (how) => ({
      name: 'selection.set',
      params: { objects: combineSelection(before, [...found], how) },
    }),
  };
}

export function collectParts(
  session: CoreSession,
  view: ViewNow,
  { kind, selected }: Pick<EditInfo, 'kind' | 'selected'>,
): Collection {
  /** Points and faces by their number, edges by a number made of both ends. */
  const found = new Map<number, [number, number]>();
  const elements = (): Elements => {
    if (kind === 'edges') return { edges: [...found.values()] };
    return kind === 'points' ? { points: [...found.keys()] } : { faces: [...found.keys()] };
  };
  return {
    add(area) {
      const known = found.size;
      const here = session.elementsInArea(view(), area, kind);
      if ('edges' in here) here.edges.forEach((ends) => found.set(edgeNumber(ends), ends));
      else {
        const list = 'points' in here ? here.points : here.faces;
        list.forEach((number) => found.set(number, [number, number]));
      }
      return found.size > known;
    },
    command(how) {
      if (found.size > 0) return { name: 'edit.select', params: { elements: elements(), how } };
      // Nothing was there. Missing something while adding must not lose the others.
      if (how !== 'replace' || selected === 0) return null;
      return { name: 'edit.selectBy', params: { by: 'nothing' } };
    },
  };
}

/** Different for all edges of a mesh with fewer points than would fit into the memory. */
const edgeNumber = ([a, b]: readonly [number, number]) => a * 2 ** 26 + b;
