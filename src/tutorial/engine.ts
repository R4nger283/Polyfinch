/**
 * Runs lessons in the user's own scene. It only watches: no tool behaves differently because of
 * a lesson. The scene changes only when the user asks for it with "do it for me", "restart step",
 * "skip" or by going on with a lesson.
 */
import type { Command, CoreSession, ObjectId } from '../session';
import { FIRST_SIZE } from '../ui/printing/newPrint';
import type { Verdict } from '../ui/printing/rows';
import type { CameraState, Viewport } from '../viewport';
import { act } from './actions';
import {
  advance,
  begin,
  holdsAlready,
  isChallenge,
  missingRefs,
  observe,
  partsOf,
  restarted,
  skip as skipStep,
  stepOf,
  tick,
  type Running,
  type State,
} from './machine';
import { createMark, goBackTo, type Mark } from './mark';
import { parseProgress, serializeProgress, stepToResume, type Progress } from './progress';
import { MissingObject, faceOf, findObject, ownerOf, pointOf } from './refs';
import type { Facts, Lesson, LessonStep, Place, ViewportHints } from './types';

type Vec3 = [number, number, number];

/** The part of the 3D view that lessons look at; `Viewport` fits as it is. */
export type LessonCamera = Pick<
  Viewport,
  'getCamera' | 'setCamera' | 'subscribeCamera' | 'viewFrom' | 'showAll' | 'whereAllIsSeen'
>;

/** "Ready to Print?", as far as lessons look at it. */
export interface LessonPrint {
  /** Null while it is closed or still looking. */
  getVerdict(): Verdict | null;
  subscribe(listener: () => void): () => void;
  open(): void;
}

export interface TutorialOptions {
  session: CoreSession;
  print: LessonPrint;
  lessons: readonly Lesson[];
  /** What `saveProgress` was given last, also in an earlier run of the program. */
  progress: string | null;
  saveProgress(contents: string): void;
  /** Metal and glass look like paint until the view shows what things are made of. */
  showMaterials(): void;
  /**
   * Opens the scene in which a lesson begins: that file of the lesson, the plate of the printer or
   * the document of a new user. False when the user would rather keep the open one.
   */
  openScene(lesson: Lesson): Promise<boolean>;
  /** In milliseconds. */
  now(): number;
}

/** `ViewportHints` with ids and numbers, for whoever draws them. */
export interface ResolvedHints {
  focus: ObjectId | readonly ObjectId[] | null;
  ghost: { object: ObjectId; size: Vec3; position: Vec3 } | null;
  arrow: { from: Vec3; direction: Vec3 } | null;
  pick: { object: ObjectId; face: number } | null;
  /** How much of its own width stays free on both sides of what is in focus. */
  room?: number;
}

/** The same object until something changes, so that React can read it directly. */
export type TutorialSnapshot = { progress: Progress } & (
  | { phase: 'idle' }
  | { phase: 'completed'; lesson: Lesson }
  | {
      phase: 'running';
      lesson: Lesson;
      index: number;
      step: LessonStep;
      /** Nothing new has happened for a while, or the user has asked. */
      hint: boolean;
      /** What the step needs is gone. "Restart step" brings it back. */
      isStuck: boolean;
      /** Like `step.highlight`, with the ids of the objects filled in. */
      targets: readonly string[];
      /** For a challenge: which of `lesson.steps` are there now. Otherwise empty. */
      parts: readonly boolean[];
    }
);

/** All of them are plain functions, so that they can be handed on to React as they are. */
export interface Tutorial {
  readonly lessons: readonly Lesson[];
  getSnapshot: () => TutorialSnapshot;
  subscribe: (listener: () => void) => () => void;
  /** The 3D view exists now, or no longer. */
  attachCamera: (camera: LessonCamera | null) => void;
  /**
   * Opens the scene of the lesson and begins, or goes on where it was left: what comes before
   * that step is then done for the user. False when the user kept the open scene.
   */
  start: (id: string, from?: 'beginning' | 'whereLeft') => Promise<boolean>;
  /** Leaves the lesson. The scene stays, and `whereLeft` finds the step again. */
  stop: () => void;
  /** For steps that are only read. */
  next: () => void;
  /**
   * Carries the step out, counted from how the scene was when it began. False when it could not;
   * a `CoreError` of the core passes through. In a challenge it does everything, beside what the
   * user has made; where that cannot be, it is false and nothing has changed.
   */
  doStep: () => boolean;
  /** Back to how the scene was when the step began. False when the history no longer has that. */
  restartStep: () => boolean;
  /** Goes on without the step. One that later steps build on is done for the user instead. */
  skip: () => void;
  showHint: () => void;
  /** Call it about once a second while a lesson runs; the hint depends on it. */
  tick: () => void;
  /** The hints of the current step for the 3D view, as the scene is now. */
  viewportHints: () => ResolvedHints | null;
  dispose: () => void;
}

/** Edges of the cube with which a lesson begins, in metres; everything new in it is like that. */
export const scaleOf = ({ forPrinting }: Lesson): number => (forPrinting ? FIRST_SIZE : 1);

/**
 * Every lesson begins with the same look from above and the side. Whatever was left behind may
 * hide what the first steps speak of: straight from the front, no top face can be clicked.
 */
function firstView(lesson: Lesson): CameraState {
  const scale = scaleOf(lesson);
  const look = { yaw: 0.6, pitch: 0.5, flat: false };
  return { target: [0, 0, 0.3 * scale], distance: 6 * scale, ...look };
}

/** With these the document changes for good; `preview` and `cancel` leave nothing behind. */
const carriedOut = new Set(['execute', 'commit', 'adjust', 'redo']);

export function createTutorial(options: TutorialOptions): Tutorial {
  const { session, lessons, print } = options;
  const showMaterials = () => {
    options.showMaterials();
  };
  const listeners = new Set<() => void>();
  let camera: LessonCamera | null = null;
  let leaveCamera = () => {};
  let state: State = { phase: 'idle' };
  let mark: Mark | null = null;
  let progress = parseProgress(options.progress);
  let snapshot = describe();
  /** While the engine itself changes the scene. */
  let isActing = false;
  let isIgnoring = false;

  function readFacts(): Facts {
    const { done, undone } = session.steps();
    return {
      ...{ objects: session.objects(), materials: session.materials() },
      edit: session.editInfo(),
      history: { done: done.length, undone: undone.length },
      print: print.getVerdict(),
      ...readView(),
    };
  }
  const readView = (): Pick<Facts, 'camera' | 'overview'> => ({
    camera: camera?.getCamera() ?? null,
    overview: camera?.whereAllIsSeen() ?? null,
  });

  function enterState(next: State) {
    if (next === state) return;
    const old = state;
    state = next;
    if (next.phase === 'running') {
      const { lesson } = next;
      const isNewLesson = old.phase !== 'running' || old.lesson !== lesson;
      if (isChallenge(lesson)) {
        // All of it is one step, and it does not go on another day: what is there is the user's.
        if (isNewLesson) mark = createMark(session);
      } else if (isNewLesson || old.index !== next.index) {
        mark = createMark(session);
        const step = stepOf(next).id;
        remember({ ...progress, current: { lesson: lesson.id, version: lesson.version, step } });
      }
    } else if (next.phase === 'completed') {
      const { id } = next.lesson;
      const completed = [...progress.completed.filter((other) => other !== id), id];
      // After a challenge the lesson that was left half way is still waiting.
      const current = progress.current?.lesson === id ? null : progress.current;
      remember({ completed, current });
    }
    tell();
  }
  function remember(next: Progress) {
    progress = next;
    options.saveProgress(serializeProgress(next));
  }
  function tell() {
    const next = describe();
    if (looksSame(next, snapshot)) return;
    snapshot = next;
    listeners.forEach((listener) => {
      listener();
    });
  }

  function describe(): TutorialSnapshot {
    if (state.phase === 'idle') return { phase: 'idle', progress };
    const { lesson } = state;
    if (state.phase === 'completed') return { phase: 'completed', lesson, progress };
    const { index, hint, aliases, now } = state;
    const step = stepOf(state);
    const targets = (step.highlight ?? []).flatMap((id) => {
      const at = id.search(/@|name:/);
      if (at < 0) return [id];
      const object = findObject(id.slice(at), aliases, now.objects);
      return object ? [`${id.slice(0, at)}${String(object.id)}`] : [];
    });
    const isStuck = missingRefs(state).length > 0;
    const parts = isChallenge(lesson) ? partsOf(state) : [];
    return { phase: 'running', progress, lesson, index, step, hint, isStuck, targets, parts };
  }

  const stopWatching = session.subscribe(({ kind, command }) => {
    if (state.phase !== 'running' || isIgnoring || kind === 'preview' || kind === 'cancel') return;
    // Another file is open now, or a new one: this is no longer the scene of the lesson.
    if (kind === 'reset') enterState({ phase: 'idle' });
    else see(carriedOut.has(kind) ? command : null);
  });

  const stopWatchingPrint = print.subscribe(() => {
    if (state.phase !== 'running' || isIgnoring) return;
    if (print.getVerdict() !== state.now.print) see(null);
  });

  function see(command: Command | null) {
    if (state.phase !== 'running') return;
    const seen = { now: readFacts(), command, time: options.now() };
    enterState(observe(state, seen, isActing));
  }
  function onCamera() {
    if (state.phase !== 'running' || isIgnoring) return;
    // Every frame of a movement: only the view is new.
    const now = { ...state.now, ...readView() };
    enterState(observe(state, { now, time: options.now() }, isActing));
  }

  /** Carries out what the step says. The state follows through the listeners, but stays in it. */
  function perform(running: Running, step: LessonStep) {
    isActing = true;
    try {
      let { aliases } = running;
      for (const action of step.auto ?? []) {
        act(action, { session, view: camera, print, showMaterials }, aliases);
        const chosen = session.objects().filter(({ selected }) => selected);
        const [last] = chosen;
        if (last && chosen.length === 1) aliases = { ...aliases, last: last.id };
      }
    } finally {
      isActing = false;
    }
  }
  /** Also counts what is already there. True when the step is over. */
  function settle(index: number): boolean {
    see(null);
    if (state.phase !== 'running') return true;
    return state.index !== index && !isChallenge(state.lesson);
  }

  /** Does what the user has left out so far, and counts the step from there. */
  function catchUp(running: Running) {
    isIgnoring = true;
    try {
      for (const left of running.skipped) {
        const step = running.lesson.steps[left];
        if (!step || holdsAlready({ ...running, now: readFacts() }, left)) continue;
        perform(running, lastingOnly(step));
      }
    } finally {
      isIgnoring = false;
    }
    const now = readFacts();
    mark = createMark(session);
    enterState({ ...restarted(running, now, options.now()), before: now, skipped: [] });
  }

  function restartStep(): boolean {
    if (state.phase !== 'running' || !mark) return false;
    isIgnoring = true;
    try {
      if (!goBackTo(mark, session)) return false;
    } finally {
      isIgnoring = false;
    }
    enterState(restarted(state, readFacts(), options.now()));
    return true;
  }

  /** Does everything up to a step, for going on with a lesson another day. */
  function fastForward(target: number) {
    while (state.phase === 'running' && state.index < target) {
      const { index } = state;
      // Where the camera stood does not matter for what comes later.
      perform(state, lastingOnly(stepOf(state)));
      if (!settle(index)) enterState(advance(state, options.now()));
    }
  }

  /** True when the step is over. */
  function tryStep(): boolean {
    // What the user has done of it so far could be in the way.
    restartStep();
    if (state.phase !== 'running') return false;
    const { index } = state;
    const step = stepOf(state);
    perform(state, step);
    // Movements of the view take a moment; the step then ends when they do.
    return settle(index) || (step.auto ?? []).some((action) => 'ui' in action);
  }

  function doStep(): boolean {
    try {
      return carryOutStep();
    } catch (error) {
      if (!(error instanceof MissingObject)) throw error;
      // It cannot be brought back any more. Half of the step would be worse than nothing of it.
      restartStep();
      return false;
    }
  }
  /** Beside what the user has made so far: that is minutes of work, and nobody asked to lose it. */
  function showExample(running: Running): boolean {
    const before = createMark(session);
    try {
      perform(running, wholeOf(running.lesson));
      if (settle(running.index)) return true;
    } catch {
      // What the example builds on is gone, or the user's own attempt is in the way.
    }
    isIgnoring = true;
    try {
      goBackTo(before, session);
    } finally {
      isIgnoring = false;
    }
    see(null);
    return false;
  }
  function carryOutStep(): boolean {
    if (state.phase !== 'running') return false;
    if (stepOf(state).complete.type === 'manual') {
      enterState(advance(state, options.now()));
      return true;
    }
    if (isChallenge(state.lesson)) return showExample(state);
    // Without skipped steps there is nothing that a second attempt could do better.
    if (state.skipped.length === 0) return tryStep();
    try {
      if (tryStep()) return true;
    } catch {
      // It builds on something that was left out.
    }
    restartStep();
    catchUp(state);
    return tryStep();
  }

  return {
    lessons,
    getSnapshot: () => snapshot,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    attachCamera(next) {
      leaveCamera();
      camera = next;
      leaveCamera = next?.subscribeCamera(onCamera) ?? (() => {});
    },
    async start(id, from = 'beginning') {
      const lesson = lessons.find((candidate) => candidate.id === id);
      if (!lesson) return false;
      const target = from === 'whereLeft' ? stepToResume(progress, lesson) : 0;
      if (!(await options.openScene(lesson))) return false;
      state = { phase: 'idle' };
      camera?.setCamera(firstView(lesson));
      enterState(begin(lesson, readFacts(), options.now()));
      fastForward(target);
      return true;
    },
    stop() {
      enterState({ phase: 'idle' });
    },
    next() {
      if (state.phase === 'running' && stepOf(state).complete.type === 'manual') {
        enterState(advance(state, options.now()));
      }
    },
    doStep,
    restartStep,
    skip() {
      if (state.phase !== 'running' || isChallenge(state.lesson)) return;
      if (givesName(stepOf(state))) {
        try {
          if (doStep()) return;
        } catch {
          // Then without it: better a gap than no way out.
        }
      }
      enterState(skipStep(state, options.now()));
    },
    showHint() {
      if (state.phase === 'running' && !state.hint) enterState({ ...state, hint: true });
    },
    tick() {
      enterState(tick(state, options.now()));
    },
    viewportHints() {
      if (state.phase !== 'running') return null;
      if (isChallenge(state.lesson)) return roomToWork(session);
      const hints = stepOf(state).viewport;
      return hints ? resolveHints(hints, state, session) : null;
    },
    dispose() {
      stopWatching();
      stopWatchingPrint();
      leaveCamera();
      listeners.clear();
    },
  };
}

function looksSame(a: TutorialSnapshot, b: TutorialSnapshot): boolean {
  if (a.phase !== b.phase || a.progress !== b.progress) return false;
  if (a.phase === 'idle' || b.phase === 'idle') return true;
  if (a.lesson !== b.lesson) return false;
  if (a.phase === 'completed' || b.phase === 'completed') return true;
  const isSameStep = a.index === b.index && a.hint === b.hint && a.isStuck === b.isStuck;
  const isSameGoal = a.parts.join() === b.parts.join();
  return isSameStep && isSameGoal && a.targets.join() === b.targets.join();
}

/** Without what turns the view or opens something. How things look still counts in later steps. */
const lastingOnly = (step: LessonStep): LessonStep => ({
  ...step,
  auto: (step.auto ?? []).filter((action) => 'name' in action || action.ui === 'view.materials'),
});
/** Everything that a challenge asks for, as a single step. */
const wholeOf = ({ steps: [first, ...others] }: Lesson): LessonStep => {
  if (!first) throw new Error('A lesson without steps');
  return { ...first, auto: [first, ...others].flatMap(({ auto }) => auto ?? []) };
};
const givesName = (step: LessonStep) => JSON.stringify(step.complete).includes('"bind"');

/** A challenge points at nothing, but what the user adds should not appear below a panel. */
const roomToWork = (session: CoreSession): ResolvedHints => ({
  focus: session.objects().map(({ id }) => id),
  ...{ ghost: null, arrow: null, pick: null, room: 1 },
});

function resolveHints(
  { focus, ghost, arrow, pick }: ViewportHints,
  { aliases }: Running,
  session: CoreSession,
): ResolvedHints {
  const objects = session.objects();
  const find = (ref: string | undefined) => findObject(ref, aliases, objects);
  const point = (place: Vec3 | Place): Vec3 | null => {
    if (Array.isArray(place)) return place;
    const owner = find(ownerOf(place));
    return owner && pointOf(place, owner, objects);
  };
  const shadowed = find(ghost?.of);
  const picked = find(pick?.of);
  const from = arrow && point(arrow.from);
  const direction = arrow && from && directionOf(arrow.direction, from);
  const face = pick && picked ? faceOf(session, pick, picked) : null;
  /** Null where the arrow would have no length. */
  function directionOf(where: Vec3 | Place, start: Vec3): Vec3 | null {
    if (Array.isArray(where)) return where;
    const end = point(where);
    if (!end) return null;
    const way: Vec3 = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
    return Math.hypot(...way) > 1e-3 ? way : null;
  }
  return {
    focus: Array.isArray(focus)
      ? focus.flatMap((ref) => find(ref)?.id ?? [])
      : (find(focus)?.id ?? null),
    ghost: shadowed && {
      object: shadowed.id,
      size: ghost?.size ?? shadowed.size,
      position: (ghost?.position && point(ghost.position)) ?? shadowed.transform.position,
    },
    arrow: from && direction ? { from, direction } : null,
    pick: picked && face !== null ? { object: picked.id, face } : null,
  };
}
