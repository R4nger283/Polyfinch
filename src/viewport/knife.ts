/** The knife: a path over the surface, place by place, that is cut in one go. */
import { CoreError, type Change, type CoreSession, type KnifeHit } from '../session';
import { project, rayThrough, type ScreenSize } from './camera';
import type { Drag } from './gestures';
import { reachOf, sightOf } from './sight';
import type { CameraState, KnifeInfo, ScreenPoint } from './types';
import type { Vec3 } from './vectors';

/** How far beside a point, an edge or the start of the path a click may be, in CSS pixels. */
const REACH = 10;
/** This near to the last place a click means it again, like the second one of a double click. */
const SAME_PLACE = 4;
/** A shorter stroke is a click of a hand that shakes. */
const SHORTEST_STROKE = 12;
/** For so long the second click of a double click may come, after the first one has cut. */
const DOUBLE_CLICK_MS = 500;

export interface KnifeOptions {
  session: Pick<CoreSession, 'knifeQuery' | 'knifeLine' | 'execute'>;
  camera: () => CameraState;
  /** Always up to date; read again at every use. */
  size: ScreenSize;
  /** Whether the surfaces can be seen through. */
  isThrough: () => boolean;
  /** Null while the knife is not in use. */
  onChange: (info: KnifeInfo | null) => void;
  /** Why a click or the cut was refused. */
  onProblem: (error: CoreError) => void;
  /** A click has met no surface. */
  onMissed: () => void;
}

export interface Knife {
  setOn(on: boolean): void;
  isOn(): boolean;
  /**
   * From the first place to the cut. The line follows from the places and from where the user
   * looks, so the view has to stand still for as long.
   */
  isOpen(): boolean;
  hover(point: ScreenPoint | null): void;
  /** Adds the place there; the first one again closes the path and cuts. */
  click(point: ScreenPoint): void;
  /** For everybody who draws a line by dragging: it adds both ends. */
  start(point: ScreenPoint): Drag;
  /** Cuts along the path. If the core refuses, the path stays as it is. */
  finish(): void;
  /** After its two clicks were handled as clicks. Cuts only if the second one was taken. */
  doubleClick(): void;
  /** Takes back the last place; false if there is none. */
  stepBack(): boolean;
  /** Forgets the path, for example because the document has changed. */
  clear(): void;
  /** The places are still the same ones, but the line between them may be another one now. */
  recheck(): void;
  /** The view shows something else now, or in another size. */
  refresh(): void;
}

/** What a click would do. */
interface Aim {
  hit: KnifeHit;
  /** From the last place to there: two places in the world for each piece. */
  line: Vec3[];
  closes: boolean;
  /** Why the core does not know a way there. */
  problem: CoreError | null;
}

export function createKnife(options: KnifeOptions): Knife {
  const { session, camera, size, isThrough, onChange, onProblem, onMissed } = options;
  let on = false;
  /** `line`: along the whole path up to there, on both sides with mirror editing. */
  let path: { hit: KnifeHit; line: Vec3[] }[] = [];
  let next: Aim | null = null;
  /** The click that has closed a path. */
  let closed: { point: ScreenPoint; time: number } | null = null;
  /** Whether the last click has said where to: neither refused nor beside the object. */
  let isTaken = false;

  const sight = () => sightOf(camera(), isThrough());
  const lineAlong = (hits: readonly KnifeHit[]) =>
    session.knifeLine(
      hits.map(({ place }) => place),
      sight(),
    );
  const seen = (place: Vec3): ScreenPoint | null => {
    const at = project(camera(), size, place);
    return at && { x: at.x, y: at.y };
  };
  const isNear = (point: ScreenPoint | null, hit: KnifeHit | undefined, pixels: number) => {
    const at = hit && seen(hit.at);
    return Boolean(at && point) && away(at as ScreenPoint, point as ScreenPoint) <= pixels;
  };

  function show() {
    const pieces = (ends: readonly Vec3[]) => {
      const found: [ScreenPoint, ScreenPoint][] = [];
      for (let at = 0; at + 1 < ends.length; at += 2) {
        const [from, to] = [seen(ends[at] as Vec3), seen(ends[at + 1] as Vec3)];
        if (from && to) found.push([from, to]);
      }
      return found;
    };
    const target = next && seen(next.hit.at);
    onChange({
      places: path.flatMap(({ hit }) => seen(hit.at) ?? []),
      line: pieces(path.at(-1)?.line ?? []),
      next: next &&
        target && {
          ...{ at: target, line: pieces(next.line), problem: next.problem },
          ...{ closes: next.closes, snaps: next.hit.place.on !== 'face' },
        },
    });
  }

  /** `last`: where the path ends already. Null: no surface there. */
  function aimAt(point: ScreenPoint): Aim | 'last' | null {
    const [first, last] = [path[0]?.hit, path.at(-1)?.hit];
    if (isNear(point, last, SAME_PLACE)) return 'last';
    const closes = path.length > 2 && isNear(point, first, REACH);
    const ray = rayThrough(camera(), point, size);
    const hit =
      closes && first ? first : session.knifeQuery(ray, reachOf(camera(), size, REACH), sight());
    if (!hit) return null;
    if (!last) return { hit, line: [], closes, problem: null };
    if (isNear(seen(hit.at), last, SAME_PLACE)) return 'last';
    try {
      return { hit, line: lineAlong([last, hit]), closes, problem: null };
    } catch (error) {
      return { hit, line: [last.at, hit.at], closes, problem: refusal(error) };
    }
  }

  /** False if there is no way there. */
  function add(point: ScreenPoint): boolean {
    isTaken = takesPlace(point);
    return isTaken;
  }

  function takesPlace(point: ScreenPoint): boolean {
    const aim = aimAt(point);
    next = null;
    if (aim === null) onMissed();
    if (aim === null || aim === 'last') {
      show();
      return aim === 'last';
    }
    const refuse = (problem: CoreError) => {
      next = { ...aim, problem };
      show();
      onProblem(problem);
      return false;
    };
    if (aim.problem) return refuse(aim.problem);
    const { hit } = aim;
    try {
      // Of the whole path: with mirror editing the other side is only cut if all of it is there.
      const line = path.length > 0 ? lineAlong([...path.map((step) => step.hit), hit]) : [];
      path = [...path, { hit, line }];
    } catch (error) {
      return refuse(refusal(error));
    }
    let isDone = true;
    if (aim.closes) {
      isDone = cut();
      if (isDone) closed = { point, time: performance.now() };
      else path = path.slice(0, -1);
    }
    show();
    return isDone;
  }

  function cut(): boolean {
    const { eye, direction } = sight();
    const places = path.map(({ hit }) => hit.place);
    const params = { path: places, ...(eye && { eye }), direction };
    try {
      session.execute({ name: 'mesh.knife', params });
    } catch (error) {
      onProblem(refusal(error));
      return false;
    }
    clear();
    return true;
  }

  function clear() {
    if (path.length === 0 && !next) return;
    [path, next] = [[], null];
    if (on) show();
  }

  function takeBackTo(count: number) {
    path = path.slice(0, count);
    next = null;
    show();
  }

  const isSecondClick = (point: ScreenPoint) =>
    closed !== null &&
    performance.now() - closed.time < DOUBLE_CLICK_MS &&
    away(closed.point, point) <= SAME_PLACE;

  const knife: Knife = {
    setOn(value) {
      if (on === value) return;
      clear();
      on = value;
      if (on) show();
      else onChange(null);
    },
    isOn: () => on,
    isOpen: () => path.length > 0,
    hover(point) {
      const aim = point && aimAt(point);
      if (!aim && !next) return;
      next = aim === 'last' ? null : aim;
      show();
    },
    click(point) {
      if (isSecondClick(point)) closed = null;
      else add(point);
    },
    start(from) {
      /** How long the path was before; null while it may still be a click. */
      let before: number | null = null;
      let to = from;
      let begun = false;
      return {
        mayBeClick: true,
        move(point) {
          to = point;
          if (before === null) {
            // Closing the path needs no second end, so there the hand has only slipped.
            const closes = path.length > 2 && isNear(from, path[0]?.hit, REACH);
            if (closes || away(from, to) < SHORTEST_STROKE) return;
            before = path.length;
            begun = add(from);
          }
          if (begun) knife.hover(point);
        },
        finish() {
          if (before === null) knife.click(from);
          else if (begun) add(to);
        },
        cancel() {
          if (before !== null) takeBackTo(before);
        },
      };
    },
    finish() {
      if (path.length > 0) cut();
    },
    doubleClick() {
      if (isTaken && path.length > 1) knife.finish();
    },
    stepBack() {
      if (path.length === 0) return false;
      takeBackTo(path.length - 1);
      return true;
    },
    clear,
    recheck() {
      const hits = path.map(({ hit }) => hit);
      next = null;
      try {
        path = hits.map((hit, index) => {
          const line = index > 0 ? lineAlong(hits.slice(0, index + 1)) : [];
          return { hit, line };
        });
        if (on) show();
      } catch (error) {
        const problem = refusal(error);
        clear();
        onProblem(problem);
      }
    },
    refresh() {
      if (!on || (path.length === 0 && !next)) return;
      next = null; // The pointer is over another place now; its next movement tells which.
      show();
    },
  };
  return knife;
}

const away = (a: ScreenPoint, b: ScreenPoint) => Math.hypot(a.x - b.x, a.y - b.y);

/** A crash is no refusal, and nothing can go on after it. */
function refusal(error: unknown): CoreError {
  if (error instanceof CoreError && error.code !== 'core.crashed') return error;
  throw error;
}

/** The places of a path go by numbers. Selecting something else leaves all of them as they are. */
export const keepsPlaces = ({ kind, command }: Pick<Change, 'kind' | 'command'>) =>
  kind === 'execute' && command !== null && /^edit\.(select|setMirror)/.test(command.name);

/**
 * Fields, windows and menus keep their keys. A button that has the focus does not: nobody who draws
 * looks there, and Enter would press it, while Delete would remove the selected parts.
 */
const keepsKeys = (target: EventTarget | null) =>
  target instanceof Element &&
  target.closest('input, textarea, select, [contenteditable], [role="dialog"], [role="menu"]') !==
    null;

/**
 * The keys and the right button, for as long as the knife is on. Both take back one place at a
 * time: a slip of the hand must not cost the whole path. `leave`: there was none left.
 */
export function attachKnife(
  canvas: HTMLCanvasElement,
  { knife, leave }: { knife: Knife; leave: () => void },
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
      if (!knife.isOn() || keepsKeys(event.target)) return;
      if (event.code === 'Escape') {
        take(event);
        // Held down it takes back everything, but the knife stays in the hand.
        if (!knife.stepBack() && !event.repeat) leave();
      } else if (!knife.isOpen()) return;
      else if (event.key === 'Enter') {
        take(event);
        if (!event.repeat) knife.finish();
      } else if (event.code === 'Backspace' || event.code === 'Delete') {
        take(event);
        knife.stepBack();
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
      if (isOwnPress && knife.isOpen()) event.preventDefault();
    },
    early,
  );
  canvas.addEventListener(
    'contextmenu',
    (event) => {
      if (!knife.isOn() || (isOwnPress && !knife.isOpen())) return;
      take(event);
      if (isOwnPress) knife.stepBack();
    },
    early,
  );
  return () => {
    listening.abort();
  };
}
