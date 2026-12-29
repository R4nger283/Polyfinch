/**
 * The course of a lesson, without a core, a screen or a clock: every function takes a state and
 * what has happened, and gives the next state. The engine (`engine.ts`) feeds it.
 */
import type { Command, ObjectId } from '../session';
import { checks, passes } from './checks/index.ts';
import { startNames } from './names';
import { findObject, resolveValue } from './refs';
import type {
  Aliases,
  CommandCondition,
  Condition,
  Facts,
  Lesson,
  LessonStep,
  SceneCondition,
  Test,
  UiCondition,
  Value,
} from './types';

/** Without anything new for this long, a step shows its hint. */
export const HINT_AFTER_MS = 20_000;

/** Every object that a name was given to, the one that it means now at the end. */
type Names = Readonly<Record<string, readonly ObjectId[]>>;

export interface Running {
  phase: 'running';
  lesson: Lesson;
  index: number;
  names: Names;
  /** `names`, only with what they mean now. */
  aliases: Aliases;
  /** When the step began. */
  before: Facts;
  now: Facts;
  /**
   * The parts of the condition that have happened, by their path. An event is over at once, so
   * commands and movements of the view are remembered; the state of the scene is not, it must
   * hold when the step ends. The value is what the command was about, as in `names`.
   */
  met: Names;
  /** How many parts of the condition hold. */
  reached: number;
  /** When there was something new for the step, in milliseconds. */
  progressAt: number;
  hint: boolean;
  /** Steps that the user left out, by number. */
  skipped: readonly number[];
}
export type State =
  | { phase: 'idle' }
  | Running
  /** All steps are done. */
  | { phase: 'completed'; lesson: Lesson };

export interface Observation {
  now: Facts;
  /** What was just carried out, and what is new because of it. */
  command?: Command | null;
  time: number;
}

export const stepOf = ({ lesson, index }: Running): LessonStep => {
  const step = lesson.steps[index];
  if (!step) throw new Error(`Lesson ${lesson.id} has no step ${String(index)}`);
  return step;
};

export function begin(lesson: Lesson, now: Facts, time: number): State {
  const names = startNames.flatMap((name, index) => {
    const object = now.objects[index];
    return object ? [[name, [object.id]] as const] : [];
  });
  return enter(lesson, 0, Object.fromEntries(names), [], now, time);
}

/** Goes to a step, and past it if the scene already is as it should be. */
function enter(
  lesson: Lesson,
  index: number,
  names: Names,
  skipped: readonly number[],
  now: Facts,
  time: number,
): State {
  if (index >= lesson.steps.length) return { phase: 'completed', lesson };
  const state: Running = {
    ...{ phase: 'running', lesson, index, skipped, ...settled(names, now) },
    ...{ before: now, now, met: {}, reached: 0, progressAt: time, hint: false },
  };
  return observe(state, { now, time });
}

/** The current step is done, however that came about. */
export function advance(state: Running, time: number): State {
  return enter(state.lesson, state.index + 1, named(state), state.skipped, state.now, time);
}

/** With the names that the commands of this step have given. */
function named(state: Running): Names {
  const names: Record<string, readonly ObjectId[]> = { ...state.names };
  forEachPart(stepOf(state).complete, 'c', (part, path) => {
    const objects = state.met[path] ?? [];
    if (part.type === 'command' && part.bind !== undefined && objects.length > 0) {
      names[part.bind] = [...(names[part.bind] ?? []), ...objects];
    }
  });
  return names;
}

/**
 * An undo brings an object back that had the name before the one that is gone now, and the name is
 * its again. Whatever came later is forgotten: the core gives the numbers of undone objects to new
 * ones. While none of them is there, all are kept.
 */
function settled(names: Names, { objects }: Facts): Pick<Running, 'names' | 'aliases'> {
  const kept = Object.entries(names).map(([name, ids]) => {
    const last = ids.findLastIndex((id) => objects.some((object) => object.id === id));
    return [name, last < 0 ? ids : ids.slice(0, last + 1)] as const;
  });
  return {
    names: Object.fromEntries(kept),
    aliases: Object.fromEntries(
      kept.flatMap(([name, ids]) => ids.slice(-1).map((id) => [name, id])),
    ),
  };
}

/**
 * `hold` keeps the step open although it is done, for when several commands belong together:
 * "do it for me" must not run into the next step half way.
 */
export function observe(state: Running, seen: Observation, hold = false): State {
  if (isChallenge(state.lesson)) return watchGoal({ ...state, now: seen.now }, hold);
  const { now, time } = seen;
  const known = new Set(state.now.objects.map(({ id }) => id));
  const names = seen.command ? renamed(state, seen.command, now, known) : state.names;
  const next: Running = { ...state, now, ...settled(names, now) };
  const met: Record<string, readonly ObjectId[]> = { ...settled(state.met, now).names };
  forEachPart(stepOf(state).complete, 'c', (part, path) => {
    if (part.type === 'ui' && measured(part, next)) met[path] = [];
    if (part.type !== 'command' || !seen.command || !fits(part, seen.command, next)) return;
    const object = subjectOf(seen.command, now, known);
    // Without its object a name would be missing later, so it does not count.
    if (object !== null) met[path] = [...(met[path] ?? []), object];
    else if (part.bind === undefined) met[path] ??= [];
  });
  next.met = met;

  const { done, reached } = judge(stepOf(state).complete, 'c', next);
  if (reached > state.reached) next.progressAt = time;
  next.reached = reached;
  if (done && !hold) return advance(next, time);
  return next;
}

export const isChallenge = ({ kind }: Lesson): boolean => kind === 'challenge';

/** Which parts of the goal are there, as the scene is now. */
export const partsOf = (state: Running): boolean[] =>
  state.lesson.steps.map((_, index) => holdsAlready(state, index));

/** The step of a challenge is the first part that is missing: the hint is about that one. */
function watchGoal(state: Running, hold: boolean): State {
  const missing = partsOf(state).indexOf(false);
  if (missing < 0) return hold ? state : { phase: 'completed', lesson: state.lesson };
  return { ...state, index: missing, hint: state.hint && missing === state.index };
}

/**
 * When an object was deleted and the user makes it again as in the step that gave it its name, the
 * new one has the name from then on.
 */
function renamed(
  state: Running,
  command: Command,
  now: Facts,
  known: ReadonlySet<ObjectId>,
): Names {
  const names: Record<string, readonly ObjectId[]> = { ...state.names };
  for (const step of state.lesson.steps.slice(0, state.index)) {
    forEachPart(step.complete, 'c', (part) => {
      if (part.type !== 'command' || part.bind === undefined) return;
      if (findObject(`@${part.bind}`, state.aliases, now.objects)) return;
      const object = fits(part, command, state) ? subjectOf(command, now, known) : null;
      if (object !== null) names[part.bind] = [...(names[part.bind] ?? []), object];
    });
  }
  return names;
}

/** The new object, else the one that the command names, else the only one that is selected. */
function subjectOf(command: Command, now: Facts, known: ReadonlySet<ObjectId>): ObjectId | null {
  const added = now.objects.find(({ id }) => !known.has(id));
  if (added) return added.id;
  const params = command.params as { object?: ObjectId; objects?: unknown };
  const listed: unknown = Array.isArray(params.objects) ? params.objects[0] : undefined;
  const mentioned = params.object ?? (typeof listed === 'number' ? listed : undefined);
  const selected = now.objects.filter((object) => object.selected);
  const id = mentioned ?? (selected.length === 1 ? selected[0]?.id : undefined);
  return now.objects.some((object) => object.id === id) ? (id ?? null) : null;
}

export function tick(state: State, time: number): State {
  if (state.phase !== 'running' || state.hint || stepOf(state).complete.type === 'manual') {
    return state;
  }
  // Whoever tries it alone also gets the time to think.
  if (isChallenge(state.lesson)) return state;
  return time - state.progressAt >= HINT_AFTER_MS ? { ...state, hint: true } : state;
}

/** Goes on without the step. */
export function skip(state: Running, time: number): State {
  const { lesson, index } = state;
  return enter(lesson, index + 1, named(state), [...state.skipped, index], state.now, time);
}

/** The scene is as it was when the step began. */
export function restarted(state: Running, now: Facts, time: number): Running {
  const names = settled(state.names, now);
  return { ...state, now, ...names, met: {}, reached: 0, progressAt: time };
}

/** Whether the condition of a step holds by itself, without anything happening. */
export const holdsAlready = (state: Running, index: number): boolean => {
  const step = state.lesson.steps[index];
  return step !== undefined && judge(step.complete, 'c', { ...state, met: {} }).done;
};

/** Objects that the step needs and that are gone, for example because they were deleted. */
export function missingRefs(state: Running): string[] {
  const { complete, auto } = stepOf(state);
  // What the step works with stands in `auto`: the leg that belongs under the table, for example,
  // while the condition only looks at the table.
  const refs = new Set(refsIn(auto));
  forEachPart(complete, 'c', (part) => {
    for (const ref of refsOf(part)) refs.add(ref);
  });
  return [...refs].filter((ref) => !findObject(ref, state.aliases, state.now.objects));
}

function refsOf(part: Part): string[] {
  if (part.type === 'some') return part.of.flatMap(refsOf).filter((ref) => ref !== `@${part.as}`);
  if (part.type !== 'scene' || part.check === 'object.exists') return [];
  return [part.target ?? [], part.other ?? []].flat();
}

/** `@last` only means something while `auto` runs. */
function refsIn(value: unknown): string[] {
  if (typeof value === 'string') return /^(@(?!last$)|name:)/.test(value) ? [value] : [];
  return typeof value === 'object' && value !== null ? Object.values(value).flatMap(refsIn) : [];
}

type Part = Exclude<Condition, { type: 'all' | 'any' }>;

function forEachPart(
  condition: Condition,
  path: string,
  visit: (part: Part, path: string) => void,
): void {
  if (condition.type === 'all' || condition.type === 'any') {
    condition.of.forEach((part, index) => {
      forEachPart(part, `${path}.${String(index)}`, visit);
    });
  } else visit(condition, path);
}

function judge(
  condition: Condition,
  path: string,
  state: Running,
): { done: boolean; reached: number } {
  switch (condition.type) {
    case 'all':
    case 'any': {
      const parts = condition.of.map((part, index) =>
        judge(part, `${path}.${String(index)}`, state),
      );
      const done =
        condition.type === 'all'
          ? parts.every((part) => part.done)
          : parts.some((part) => part.done);
      return { done, reached: parts.reduce((sum, part) => sum + part.reached, 0) };
    }
    case 'manual':
      return { done: false, reached: 0 };
    case 'command':
    case 'ui': {
      const done = path in state.met;
      return { done, reached: Number(done) };
    }
    case 'scene': {
      const done = measured(condition, state);
      return { done, reached: Number(done) };
    }
    case 'some': {
      const done = state.now.objects.some(({ id, visible }) => {
        const aliases = { ...state.aliases, [condition.as]: id };
        return visible && condition.of.every((part) => measured(part, { ...state, aliases }));
      });
      return { done, reached: Number(done) };
    }
  }
}

function measured(condition: SceneCondition | UiCondition, state: Running): boolean {
  const { now, before, aliases } = state;
  const refs: Pick<SceneCondition, 'target' | 'other'> =
    condition.type === 'scene' ? condition : {};
  const values = checks[condition.type][condition.check]?.measure({
    ...{ now, before },
    target: findObject(refs.target, aliases, now.objects),
    other: findObject(refs.other, aliases, now.objects),
  });
  if (!values) return false;
  return Object.entries(condition.where).every(([field, test]) => {
    const value = values[field];
    return value !== undefined && passes(value, test);
  });
}

function fits(condition: CommandCondition, command: Command, state: Running): boolean {
  if (command.name !== condition.name) return false;
  return Object.entries(condition.where ?? {}).every(([path, test]) => {
    const wanted = withIds(test, state);
    return valuesAt(command.params, path.split('.')).some((value) => passes(value, wanted));
  });
}

/** What stands at a path; for a list everything that is in it. */
function valuesAt(from: unknown, [key, ...rest]: string[]): Value[] {
  if (Array.isArray(from)) {
    return from.flatMap((part) => valuesAt(part, key === undefined ? [] : [key, ...rest]));
  }
  if (key !== undefined) {
    return typeof from === 'object' && from !== null
      ? valuesAt((from as Record<string, unknown>)[key], rest)
      : [];
  }
  return from === null || ['string', 'number', 'boolean'].includes(typeof from)
    ? [from as Value]
    : [];
}

function withIds(test: Test, { aliases, now }: Running): Test {
  const id = (value: Value) => resolveValue(value, aliases, now.objects);
  return {
    ...test,
    ...(test.eq === undefined ? {} : { eq: id(test.eq) }),
    ...(test.in === undefined ? {} : { in: test.in.map(id) }),
  };
}
