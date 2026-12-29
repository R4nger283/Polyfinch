/** What a lesson file contains, and what the engine knows while it runs. */
import type { CommandName, EditInfo, MaterialInfo, ObjectId, ObjectInfo } from '../session';
import type { Verdict } from '../ui/printing/rows';
import type { CameraState } from '../viewport';

type Vec3 = [number, number, number];

/** Both languages, always. `**bold**` is a name on the screen, `[Shift]` a key. */
export interface LessonText {
  tr: string;
  en: string;
}

/**
 * An object of the scene, never by its number: `@alias` from the `bind` of an earlier step,
 * `@start` for the first object of the scene in which the lesson began, `@start-2` for the second
 * one, or `name:Lamp` for one that has this name in the start scene.
 */
export type Ref = `@${string}` | `name:${string}`;

/** A share of the box around an object, 0 to 1 on each axis. Two numbers: on the ground below. */
export interface PlaceIn {
  in: Ref;
  at: [number, number] | Vec3;
}
/** The first corner below an object in which nothing stands yet, on the ground. */
export interface FreeCorner {
  freeCornerOf: Ref;
}
export type Place = PlaceIn | FreeCorner;
export type FaceSide = 'top' | 'bottom' | 'front' | 'back' | 'left' | 'right';
/** The face that is met first when looking at an object from this side. */
export interface FaceOf {
  face: FaceSide;
  of: Ref;
  /** Where to look, as in `PlaceIn`; at the middle if it is left out. */
  at?: Vec3;
}

export type Value = string | number | boolean | null;
/** All of the operators that are given must hold. The ends count for `between`. */
export interface Test {
  eq?: Value;
  lt?: number;
  gt?: number;
  between?: [number, number];
  in?: Value[];
}
export type Where = Record<string, Test>;

export interface CommandCondition {
  type: 'command';
  name: CommandName;
  /** Paths into the parameters, such as `shape.kind`. In a list one fitting entry is enough. */
  where?: Where;
  /** The object that the command made, otherwise the one it was about, gets this name. */
  bind?: string;
}
export interface SceneCondition {
  type: 'scene';
  check: string;
  target?: Ref;
  other?: Ref;
  where: Where;
}
export interface UiCondition {
  type: 'ui';
  check: string;
  where: Where;
}
/**
 * There is a visible object for which all of `of` hold, whichever way it was made. In there it is
 * called `@` and what `as` says.
 */
export interface SomeCondition {
  type: 'some';
  as: string;
  of: SceneCondition[];
}
export type Condition =
  | CommandCondition
  | SceneCondition
  | SomeCondition
  | UiCondition
  /** Only to be read; a button goes on. */
  | { type: 'manual' }
  | { type: 'all'; of: Condition[] }
  | { type: 'any'; of: Condition[] };

/**
 * One thing that "do it for me" does. `params` are those of the command, in which a `Ref` stands
 * for the id of an object, a `Place` for a point and a `FaceOf` for the number of a face.
 * `@last` is the object that is selected after the command before it in the list.
 */
export type AutoAction =
  | { name: CommandName; params: Record<string, unknown> }
  | { ui: 'camera.turn'; params: { yaw: number; pitch: number } }
  | { ui: 'camera.zoom'; params: { times: number } }
  | { ui: 'camera.slide'; params: { share: number } }
  | { ui: 'camera.side'; params: { side: FaceSide } }
  | {
      ui: 'camera.showAll' | 'history.undo' | 'print.check' | 'view.materials';
      params: Record<string, never>;
    };

/** Hints in the 3D view. */
export interface ViewportHints {
  /** What must be seen; the view turns to it when the step begins. */
  focus?: Ref | Ref[];
  /** The object as it should become, half transparent. */
  ghost?: { of: Ref; size?: Vec3; position?: Vec3 | Place };
  /** With a place for `direction` it points there. */
  arrow?: { from: Vec3 | Place; direction: Vec3 | Place };
  pick?: FaceOf;
}

export interface LessonStep {
  id: string;
  text: LessonText;
  hint?: LessonText;
  /** Values of `data-tutorial-id`, in the order in which they are used. May end with a `Ref`. */
  highlight?: string[];
  viewport?: ViewportHints;
  complete: Condition;
  /** Missing only for steps that are read. */
  auto?: AutoAction[];
}

export interface Lesson {
  id: string;
  /** Goes up when the steps change; whoever stopped in the middle then begins again. */
  version: number;
  /**
   * In a `challenge` the user is on their own: `summary` says what to make, and `steps` are the
   * parts of the goal. They have no order and must all be there at once.
   */
  kind: 'guided' | 'challenge' | 'tip';
  title: LessonText;
  summary: LessonText;
  minutes: number;
  level: 'basic' | 'advanced';
  /** Lessons that should come first. Advice, not a lock. */
  requires: string[];
  /** A file beside `lesson.json`; without it the lesson begins with the document of a new user. */
  startScene?: string;
  /** Begins like "New for 3D Printing" instead: small, and with the plate of the printer. */
  forPrinting?: true;
  steps: LessonStep[];
}

export interface LessonIndex {
  categories: { id: string; title: LessonText; lessons: string[] }[];
}

/** Everything that conditions look at, at one moment. Plain data. */
export interface Facts {
  objects: readonly ObjectInfo[];
  materials: readonly MaterialInfo[];
  edit: EditInfo | null;
  /** How many steps can be undone and redone. */
  history: { done: number; undone: number };
  /** Null while there is no 3D view. */
  camera: CameraState | null;
  /** Where the view would be if it showed everything; null without a view or anything in it. */
  overview: CameraState | null;
  /** What "Ready to Print?" says; null while it is closed or still looking. */
  print: Verdict | null;
}
export type Aliases = Readonly<Record<string, ObjectId>>;
