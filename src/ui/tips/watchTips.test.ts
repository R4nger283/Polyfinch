import { readFileSync } from 'node:fs';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { initSync } from '../../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type CoreSession, type Ray } from '../../session';
import type { CameraState, DragInfo, ScreenBox } from '../../viewport';
import { defaultSettings } from '../state/settings';
import { useUi } from '../state/store';
import { looksInwards } from './looks';
import { watchForTips, type TipOptions } from './watchTips';

const wasmFile = '../../../crates/core-wasm/pkg/polyfinch_core_bg.wasm';
const home: CameraState = { target: [0, 0, 0], distance: 6, yaw: 0.6, pitch: 0.5, flat: false };
const away: CameraState = { ...home, target: [50, 0, 0] };

let session: CoreSession;
let stop = () => {};
let phase: 'idle' | 'running' | 'completed';
let camera: CameraState;
const listeners = {
  camera: new Set<(camera: CameraState) => void>(),
  drag: new Set<(drag: DragInfo | null) => void>(),
  box: new Set<(box: ScreenBox | null) => void>(),
  guide: new Set<() => void>(),
};
function listenTo<T>(set: Set<T>) {
  return (listener: T) => {
    set.add(listener);
    return () => set.delete(listener);
  };
}

beforeAll(() => {
  initSync({ module: readFileSync(new URL(wasmFile, import.meta.url)) });
});
beforeEach(async () => {
  vi.useFakeTimers();
  session = await createSession();
  useUi.setState({
    ...{ settings: defaultSettings('tr'), tip: null, notice: null, dialog: null },
    ...{ activeTool: 'move', renaming: null, dragging: null },
  });
  [phase, camera] = ['idle', home];
  watch();
});
afterEach(() => {
  stop();
  vi.useRealTimers();
});

function watch() {
  const viewport: TipOptions['viewport'] = {
    getCamera: () => camera,
    subscribeCamera: listenTo(listeners.camera),
    subscribeDrag: listenTo(listeners.drag),
    subscribeSelectionBox: listenTo(listeners.box),
  };
  stop = watchForTips({
    ...{ session, viewport, viewSize: () => ({ width: 900, height: 600 }) },
    guide: {
      getSnapshot: () => ({ phase, progress: { completed: [], current: null } }),
      subscribe: listenTo(listeners.guide),
    },
  });
}

const tip = () => useUi.getState().tip?.text ?? null;
const { closeTip, changeSettings } = useUi.getState();
const only = () => session.objects()[0]!.id;
const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms);
function look(next: CameraState) {
  camera = next;
  listeners.camera.forEach((listener) => {
    listener(next);
  });
}
const choose = (objects: number[]) => {
  session.execute({ name: 'selection.set', params: { objects } });
};
/** As the 3D view does it: the box goes, and what is in it is selected right after. */
async function drawBox(objects: number[]) {
  const box = { left: 0, top: 0, width: 50, height: 50 };
  for (const shown of [box, null]) {
    listeners.box.forEach((listener) => {
      listener(shown);
    });
  }
  choose(objects);
  await wait(0);
}

describe('a tip', () => {
  it('waits until the view rests, and goes when the model is back', async () => {
    look(away);
    await wait(1000);
    look({ ...away, target: [60, 0, 0] });
    await wait(1000);
    expect(tip()).toBeNull();
    await wait(300);
    expect(tip()).toBe('outOfView');
    look(home);
    expect(tip()).toBeNull();
  });

  it('explains the inner side of a model, but not a view into a cup', async () => {
    look({ ...home, distance: 0.4 });
    await wait(1500);
    expect(tip()).toBe('insideModel');
    look(home);
    expect(tip()).toBeNull();

    // The eye is within the bounds of the cup, but looks at its floor from above.
    const object = only();
    session.execute({ name: 'edit.start', params: { object, kind: 'faces' } });
    const ray = { origin: [0, 0, 5], direction: [0, 0, -1] } satisfies Ray;
    const top = session.rayQuery(ray)!.face;
    session.execute({ name: 'edit.select', params: { elements: { faces: [top] } } });
    session.execute({ name: 'mesh.inset', params: { thickness: 0.1 } });
    session.execute({ name: 'mesh.extrude', params: { distance: -0.9 } });
    session.execute({ name: 'edit.stop', params: {} });
    closeTip();
    await wait(60_000);
    look({ ...home, target: [0, 0, 0.1], pitch: Math.PI / 2, distance: 0.5 });
    await wait(5000);
    expect(tip()).toBeNull();
  });

  it('never comes twice in a row, and others only after a pause', async () => {
    look(away);
    await wait(1500);
    closeTip();
    await wait(60_000);
    look({ ...away, target: [70, 0, 0] });
    await wait(5000);
    expect(tip()).toBeNull();

    look(home);
    for (let click = 0; click < 4; click += 1) choose([only()]);
    expect(tip()).toBe('parts');
    closeTip();
    // Now the other one had its turn. What is true at rest comes as soon as the pause is over.
    look(away);
    await wait(20_000);
    expect(tip()).toBeNull();
    await wait(11_000);
    expect(tip()).toBe('outOfView');
  });

  it('is silent during a lesson, behind a window and when it was switched off', async () => {
    phase = 'running';
    look(away);
    await wait(2000);
    expect(tip()).toBeNull();
    [phase] = ['idle'];
    useUi.setState({ dialog: 'settings' });
    look({ ...away, target: [60, 0, 0] });
    await wait(2000);
    expect(tip()).toBeNull();
    changeSettings({ quietTips: ['lost'] });
    useUi.setState({ dialog: null });
    await wait(2000);
    expect(tip()).toBeNull();
    changeSettings({ quietTips: [] });
    look(away);
    await wait(2000);
    expect(tip()).toBe('outOfView');

    phase = 'running';
    listeners.guide.forEach((listener) => {
      listener();
    });
    expect(tip()).toBeNull();
  });
});

describe('what is watched', () => {
  it('counts quick clicks on the same object only', async () => {
    for (let click = 0; click < 3; click += 1) {
      choose([only()]);
      await wait(2000);
    }
    expect(tip()).toBeNull();
    for (let click = 0; click < 3; click += 1) choose([only()]);
    expect(tip()).toBe('parts');
    // One more changes nothing; anything else does.
    choose([only()]);
    expect(tip()).toBe('parts');
    choose([]);
    expect(tip()).toBeNull();
  });

  it('hears of boxes, but does not count them as clicks', async () => {
    choose([only()]);
    useUi.setState({ activeTool: 'measure' });
    for (let box = 0; box < 4; box += 1) await drawBox([only()]);
    expect(tip()).toBeNull();
    useUi.setState({ activeTool: 'rotate' });
    await drawBox([only()]);
    expect(tip()).toBe('dragRing');
    closeTip();
  });

  it('counts boxes that catch nothing, until something else is done', async () => {
    choose([]);
    await drawBox([]);
    session.execute({ name: 'object.dropToGround', params: { objects: [only()] } });
    await drawBox([]);
    expect(tip()).toBeNull();
    await drawBox([]);
    expect(tip()).toBe('dragView');
  });

  it('tells a slip of the hand from a typed distance', () => {
    const pull = (typed: string | null) => {
      const drag = { kind: 'extrude', distance: 0.01, x: 0, y: 0, dock: null, reach: null, typed };
      for (const info of [drag as DragInfo, null]) {
        session.preview({ name: 'mesh.extrude', params: { distance: 0.01 } });
        listeners.drag.forEach((listener) => {
          listener(info);
        });
      }
      session.commit();
    };
    session.execute({ name: 'edit.start', params: { object: only(), kind: 'faces' } });
    session.execute({
      name: 'edit.select',
      params: { elements: { faces: [1] }, how: 'replace' },
    });
    pull('0.01');
    expect(tip()).toBeNull();
    pull(null);
    expect(tip()).toBe('shortPull');
    expect(useUi.getState().tip?.length).toBeCloseTo(0.01);
    // Repaired in the panel at the side, or taken back.
    session.adjustLast({ name: 'mesh.extrude', params: { distance: 0.5 } });
    expect(tip()).toBeNull();
  });

  it('knows whether snapping was on before the program started', () => {
    const drag = () => {
      const objects = [only()];
      session.preview({ name: 'object.move', params: { objects, offset: [0.1, 0, 0] } });
      session.commit();
    };
    changeSettings({ snapping: true });
    drag();
    expect(tip()).toBeNull();
    stop();
    watch();
    drag();
    expect(tip()).toBe('snapLeftOn');
    changeSettings({ snapping: false });
    expect(tip()).toBeNull();
  });

  it('sees that a body looks inwards', () => {
    const object = only();
    const start = () => {
      session.execute({ name: 'edit.start', params: { object, kind: 'faces' } });
    };
    start();
    expect(tip()).toBeNull();
    expect(looksInwards(session, session.objects()[0]!)).toBe(false);
    session.execute({ name: 'edit.selectBy', params: { by: 'all' } });
    session.execute({ name: 'mesh.flip', params: {} });
    session.execute({ name: 'edit.stop', params: {} });
    expect(tip()).toBeNull();
    start();
    expect(tip()).toBe('insideOut');
    session.execute({ name: 'mesh.fixFacing', params: {} });
    expect(tip()).toBeNull();
  });

  it('offers to undo right after a lot was deleted', () => {
    const position = [3, 0, 0] as [number, number, number];
    for (let index = 0; index < 3; index += 1) {
      session.execute({
        name: 'object.add',
        params: { shape: { kind: 'cube', size: 1 }, position },
      });
    }
    const objects = session.objects().map(({ id }) => id);
    session.execute({ name: 'object.delete', params: { objects } });
    expect(tip()).toBe('deleted');
    session.undo();
    expect(tip()).toBeNull();
    expect(session.objects()).toHaveLength(4);
  });
});
