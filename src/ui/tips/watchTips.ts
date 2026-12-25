/**
 * Watches what the user does and shows a tip when a rule recognises a trap. It never gets in the
 * way: one tip at a time, never the same one twice in a row, with a pause in between, and none
 * while a lesson runs or a window is open.
 */
import type { CoreSession, SessionEvent } from '../../session';
import { isAreaTool, type ScreenSize, type Viewport } from '../../viewport';
import type { Guide } from '../guide';
import { useUi } from '../state/store';
import { usableTool } from '../tools/useEditing';
import { tipIds, type TipId } from './ids';
import { isInsideModel, looksInwards } from './looks';
import { rules, type Happening, type Scene, type World } from './rules';

/** After a tip there is silence for so long. */
const PAUSE_MS = 30_000;
/** Whoever is still turning the view knows where the model is. */
const REST_MS = 1200;
/** Longer than this between two clicks and they have nothing to do with each other. */
const CLICKS_MS = 1500;
const MISSES_MS = 10_000;

export interface TipOptions {
  session: CoreSession;
  viewport: Pick<
    Viewport,
    'getCamera' | 'subscribeCamera' | 'subscribeDrag' | 'subscribeSelectionBox'
  >;
  viewSize: () => ScreenSize;
  guide: Pick<Guide, 'getSnapshot' | 'subscribe'>;
}

/** Returns a function that stops it. */
export function watchForTips({ session, viewport, viewSize, guide }: TipOptions): () => void {
  const { getState } = useUi;
  const readScene = (): Scene => ({ objects: session.objects(), edit: session.editInfo() });
  let scene = readScene();
  let lastTip: TipId | null = null;
  let quietUntil = 0;
  /** Settings that nobody has touched since the program started, or since editing began. */
  const leftOn = { ...pickAids(getState().settings) };
  let isTyped = false;
  let restTimer: ReturnType<typeof setTimeout> | undefined;
  const clicks = countInARow(CLICKS_MS);
  const misses = countInARow(MISSES_MS);

  const readWorld = (): World => {
    const { activeTool, settings } = getState();
    const tool = usableTool(activeTool, scene.edit !== null);
    const edited = scene.objects.find(({ id }) => id === scene.edit?.object);
    const [camera, size] = [viewport.getCamera(), viewSize()];
    return {
      ...scene,
      // An outline and the brush are ways to select.
      ...{ tool: isAreaTool(tool) ? null : tool, settings, leftOn },
      ...{ camera, size },
      isInsideOut: () => edited !== undefined && looksInwards(session, edited),
      isInsideModel: () => isInsideModel(session, camera, size),
    };
  };
  function isBusy(): boolean {
    const { dialog, unsavedQuestion, fatal, renaming, jobs } = getState();
    const isInTheWay =
      Boolean(dialog ?? unsavedQuestion ?? fatal) || renaming !== null || jobs.length > 0;
    return isInTheWay || guide.getSnapshot().phase !== 'idle';
  }

  function consider(happening: Happening) {
    const { settings, tip } = getState();
    if (tip || isBusy()) return;
    const world = readWorld();
    for (const id of tipIds) {
      if (id === lastTip || settings.quietTips.includes(id)) continue;
      const found = rules[id](happening, world);
      if (!found) continue;
      const wait = quietUntil - Date.now();
      if (wait <= 0) useUi.setState({ tip: { id, ...found } });
      // What is true at rest will still be true later on.
      else if (happening.kind === 'rest') rest(wait);
      return;
    }
  }
  function rest(wait = REST_MS) {
    clearTimeout(restTimer);
    restTimer = setTimeout(() => {
      if (!getState().dragging) consider({ kind: 'rest' });
    }, wait);
  }
  /** Takes the tip away as soon as it is no longer true. */
  function review(isNextStep = false) {
    const { tip, closeTip } = getState();
    if (!tip) return;
    if (tip.holds ? !tip.holds(readWorld()) : isNextStep) closeTip();
  }

  function onSession({ kind, command, changedObjects }: SessionEvent) {
    if (kind === 'preview' || kind === 'cancel') return;
    const before = scene;
    scene = readScene();
    const isSelecting = command?.name === 'selection.set';
    const isNothingNew = isSelecting && changedObjects.length === 0;
    review(!isNothingNew);
    rest();
    if (!command || (kind !== 'execute' && kind !== 'commit' && kind !== 'adjust')) return;
    if (command.name === 'edit.start') leftOn.soft = getState().settings.soft;
    if (!isSelecting) misses.forget();
    if (isNothingNew && command.params.objects.length > 0) {
      // Going over it again with the brush is no click.
      if (isAreaTool(getState().activeTool)) return;
      consider({ kind: 'clickedAgain', times: clicks.next() });
      return;
    }
    clicks.forget();
    consider({ kind: 'step', how: kind, command, before, isTyped: kind === 'commit' && isTyped });
  }

  let beforeBox: Scene | null = null;
  function onBox(isDrawn: boolean) {
    if (isDrawn) {
      beforeBox ??= scene;
      return;
    }
    const before = beforeBox;
    beforeBox = null;
    if (!before) return;
    // The box disappears first and selects then, all in one go.
    queueMicrotask(() => {
      clicks.forget();
      const { objects, edit } = scene;
      const isMiss = edit ? edit.selected === 0 : objects.every(({ selected }) => !selected);
      if (!isMiss) misses.forget();
      consider({ kind: 'box', before, misses: isMiss ? misses.next() : 0 });
    });
  }

  const stops = [
    session.subscribe(onSession),
    viewport.subscribeSelectionBox((box) => {
      onBox(box !== null);
    }),
    viewport.subscribeDrag((drag) => {
      // It ends before the step is done, which is when the answer is needed.
      if (drag) isTyped = drag.typed !== null;
      else rest();
    }),
    viewport.subscribeCamera(() => {
      review();
      rest();
    }),
    guide.subscribe(() => {
      if (isBusy()) getState().closeTip();
      else rest();
    }),
    useUi.subscribe((state, previous) => {
      if (previous.tip && !state.tip) {
        lastTip = previous.tip.id;
        quietUntil = Date.now() + PAUSE_MS;
      }
      const { settings } = state;
      if (settings !== previous.settings) {
        leftOn.snapping &&= settings.snapping;
        leftOn.soft &&= settings.soft;
        review();
      }
      // The window that was open may have hidden that the model is gone.
      if (previous.dialog && !state.dialog) rest();
    }),
  ];
  return () => {
    clearTimeout(restTimer);
    stops.forEach((stop) => {
      stop();
    });
    getState().closeTip();
  };
}

const pickAids = ({ snapping, soft }: { snapping: boolean; soft: boolean }) => ({ snapping, soft });

/** Counts what happens again and again without a longer break. */
function countInARow(breakMs: number) {
  let [times, last] = [0, 0];
  return {
    next() {
      const now = Date.now();
      times = now - last > breakMs ? 1 : times + 1;
      last = now;
      return times;
    },
    forget() {
      times = 0;
    },
  };
}
