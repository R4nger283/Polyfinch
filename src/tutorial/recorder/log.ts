/**
 * Writes down what the author of a lesson does. It only listens to the session, like the engine
 * does; `draft.ts` makes a lesson out of it.
 */
import type { Command, CoreSession, SessionEvent } from '../../session';
import { faceOf } from '../refs';
import type { Facts, FaceSide } from '../types';

/** Something that was carried out and not taken back. */
export interface Entry {
  command: Command;
  before: Facts;
  after: Facts;
  /** The tool that was on when it was dragged in the 3D view; null for buttons, keys and fields. */
  tool: string | null;
  /** When faces were clicked: which of them is the top, the front… of the object. */
  sides: ReadonlyMap<number, FaceSide>;
  /** Which step of the history it is, counted from the start. Clicks in a row are one step. */
  step: number;
}

export interface Recording {
  /** How the scene was when it began. */
  start: Facts;
  entries: readonly Entry[];
}

/** The same object until something changes, so that React can read it directly. */
export interface RecorderSnapshot {
  isOn: boolean;
  /** Kept when the recorder is switched off, until it begins again. */
  recording: Recording | null;
}

export interface Recorder {
  getSnapshot: () => RecorderSnapshot;
  subscribe: (listener: () => void) => () => void;
  /** Begins a new recording with the scene as it is. Does nothing while one is running. */
  start: () => void;
  stop: () => void;
  /** Forgets everything. */
  clear: () => void;
  dispose: () => void;
}

const faceSides: readonly FaceSide[] = ['top', 'bottom', 'front', 'back', 'left', 'right'];

export function readFacts(session: CoreSession): Facts {
  const { done, undone } = session.steps();
  return {
    ...{ objects: session.objects(), materials: session.materials(), edit: session.editInfo() },
    ...{ history: { done: done.length, undone: undone.length } },
    ...{ camera: null, overview: null, print: null },
  };
}

/** Choosing something, which the history treats in its own way. */
const isSelection = ({ name }: Command) =>
  /^(selection|edit)\./.test(name) && name !== 'edit.setMirror';

/** `activeTool`: the id of the tool that decides what a drag in the 3D view does. */
export function createRecorder(session: CoreSession, activeTool: () => string): Recorder {
  const listeners = new Set<() => void>();
  let snapshot: RecorderSnapshot = { isOn: false, recording: null };
  let start = readFacts(session);
  let now = start;
  let entries: readonly Entry[] = [];
  let undone: readonly Entry[] = [];
  /** How many steps have been made and not taken back, and how many there are with those. */
  let step = 0;
  let reach = 0;

  function tell(next: RecorderSnapshot) {
    snapshot = next;
    listeners.forEach((listener) => {
      listener();
    });
  }
  function begin() {
    start = now = readFacts(session);
    entries = undone = [];
    step = reach = 0;
  }

  function add(event: SessionEvent, command: Command, next: Facts) {
    const { changedObjects, changedMeshes, changedImages = [] } = event;
    const isNewStep = next.history.done !== now.history.done;
    const isSame =
      [changedObjects, changedMeshes, changedImages].every((list) => list.length === 0) &&
      JSON.stringify(next.edit) === JSON.stringify(now.edit);
    // The history does not keep what makes no difference, and a lesson has no use for it.
    if (isSame && !isNewStep) return;
    if (!isSelection(command)) {
      undone = [];
      reach = step += 1;
    } else if (isNewStep) {
      // What was undone can still be redone, on top of this one.
      undone = undone.map((entry) => ({ ...entry, step: entry.step + 1 }));
      step += 1;
      reach += 1;
    }
    const tool = event.kind === 'commit' ? activeTool() : null;
    const sides = command.name === 'edit.select' ? sidesOf(session) : new Map();
    entries = [...entries, { command, before: now, after: next, tool, sides, step }];
  }

  function adjust(command: Command, next: Facts) {
    const last = entries.at(-1);
    if (last?.step !== step || last.command.name !== command.name) return false;
    entries = [...entries.slice(0, -1), { ...last, command, after: next }];
    undone = [];
    reach = step;
    return true;
  }

  /** Undone and redone, one step or many. */
  function walk(next: Facts) {
    step += now.history.undone - next.history.undone;
    const all = [...entries, ...undone];
    entries = all.filter((entry) => entry.step <= step);
    undone = all.filter((entry) => entry.step > step);
    return step >= 0 && step <= reach;
  }

  const stopWatching = session.subscribe((event) => {
    const { kind, command } = event;
    if (!snapshot.isOn || kind === 'preview' || kind === 'cancel') return;
    const next = readFacts(session);
    let isKnown = true;
    if (kind === 'undo' || kind === 'redo') isKnown = walk(next);
    else if (kind === 'reset') isKnown = false;
    else if (kind === 'adjust') isKnown = command !== null && adjust(command, next);
    else if (command) add(event, command, next);
    now = next;
    // Another document, or a scene from before the recording: it begins again from here.
    if (!isKnown) begin();
    tell({ isOn: true, recording: { start, entries } });
  });

  return {
    getSnapshot: () => snapshot,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    start() {
      if (snapshot.isOn) return;
      begin();
      tell({ isOn: true, recording: { start, entries } });
    },
    stop() {
      if (snapshot.isOn) tell({ ...snapshot, isOn: false });
    },
    clear() {
      tell({ isOn: false, recording: null });
    },
    dispose() {
      stopWatching();
      listeners.clear();
    },
  };
}

function sidesOf(session: CoreSession): Map<number, FaceSide> {
  const edited = session.editInfo()?.object;
  const object = session.objects().find(({ id }) => id === edited);
  const found = new Map<number, FaceSide>();
  if (!object) return found;
  for (const side of faceSides) {
    const face = faceOf(session, { face: side }, object);
    if (face !== null) found.set(face, side);
  }
  return found;
}
