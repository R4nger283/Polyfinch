import { beforeEach, describe, expect, it, vi } from 'vitest';
import { CoreError, type Command, type KnifeHit, type KnifePlace } from '../session';
import { DEFAULT_CAMERA, project, viewFrom } from './camera';
import { createKnife, keepsPlaces } from './knife';
import type { KnifeInfo } from './types';
import type { Vec3 } from './vectors';

const size = { width: 800, height: 600 };
const camera = viewFrom(DEFAULT_CAMERA, 'top');
const at = (x: number, y: number) => {
  const place = project(camera, size, [x, y, 0]);
  if (!place) throw new Error('not visible');
  return { x: place.x, y: place.y };
};
const refusal = (code: string) => new CoreError(code, `error.${code}`);
const beside = (point: { x: number; y: number }, x: number) => ({ x: point.x + x, y: point.y });
const placeOf = (place: KnifePlace): Vec3 => (place.on === 'face' ? place.place : [0, 0, 0]);

/** A square lying on the ground, from -1 to 1, with a corner at (0, 0) and nothing else. */
function setUp() {
  const refused = { line: false, cut: false };
  const execute = vi.fn((command: Command) => {
    if (refused.cut) throw refusal('edit.knifeCrosses');
    return command;
  });
  const reported = { onProblem: vi.fn(), onMissed: vi.fn() };
  let info: KnifeInfo | null = null;
  const knife = createKnife({
    session: {
      knifeQuery({ origin, direction }): KnifeHit | null {
        const far = -origin[2] / direction[2];
        const place: Vec3 = [origin[0] + far * direction[0], origin[1] + far * direction[1], 0];
        if (Math.max(Math.abs(place[0]), Math.abs(place[1])) > 1) return null;
        const isCorner = Math.hypot(place[0], place[1]) < 0.02;
        return isCorner
          ? { place: { on: 'point', point: 7 }, at: [0, 0, 0] }
          : { place: { on: 'face', face: 0, place }, at: place };
      },
      knifeLine(path) {
        if (refused.line) throw refusal('edit.knifeUnclear');
        const ends = path.map(placeOf);
        return ends.slice(1).flatMap((end, index) => [ends[index] as Vec3, end]);
      },
      execute: execute as never,
    },
    camera: () => camera,
    size,
    isThrough: () => false,
    onChange: (next) => (info = next),
    ...reported,
  });
  knife.setOn(true);
  const shown = () => info;
  const cuts = () =>
    execute.mock.calls.map(([command]) => command.name === 'mesh.knife' && command.params);
  return { knife, refused, shown, cuts, ...reported };
}

let test: ReturnType<typeof setUp>;
beforeEach(() => {
  test = setUp();
});
const count = () => test.shown()?.places.length;
const click = (...points: { x: number; y: number }[]) => {
  for (const point of points) test.knife.click(point);
};

describe('createKnife', () => {
  it('shows what a click would do, and cuts all of it at once', () => {
    const { knife, shown, cuts } = test;
    expect(shown()).toEqual({ places: [], line: [], next: null });
    knife.hover(at(0.5, 0.5));
    expect(shown()?.next).toMatchObject({ snaps: false, line: [], closes: false, problem: null });
    expect(knife.isOpen()).toBe(false);

    click(at(0.5, 0.5));
    expect(knife.isOpen()).toBe(true);
    knife.hover(at(0.01, 0));
    // Only what is not sure yet; the rest of the path has its own line.
    expect(shown()?.next).toMatchObject({ snaps: true, closes: false });
    expect(shown()?.next?.line).toHaveLength(1);
    expect(shown()?.line).toEqual([]);

    click(at(0, 0), at(-0.5, 0));
    expect(shown()?.line).toHaveLength(2);
    expect(cuts()).toEqual([]);
    knife.finish();
    expect(cuts()).toHaveLength(1);
    expect(cuts()[0]).toMatchObject({
      path: [{ on: 'face' }, { on: 'point', point: 7 }, { on: 'face' }],
      direction: [expect.closeTo(0, 5), expect.closeTo(0, 5), expect.closeTo(-1, 5)] as unknown,
    });
    expect(shown()).toEqual({ places: [], line: [], next: null });
  });

  it('closes on the first place, and the second click of a double click starts nothing', () => {
    const { knife, shown, cuts } = test;
    click(at(0.5, 0.5), at(-0.5, 0.5));
    knife.hover(beside(at(0.5, 0.5), 8));
    // With two places there is nothing to close yet.
    expect(shown()?.next?.closes).toBe(false);
    click(at(-0.5, -0.5));
    const end = beside(at(0.5, 0.5), 8);
    knife.hover(end);
    expect(shown()?.next?.closes).toBe(true);
    click(end, end);
    knife.doubleClick();
    expect(cuts()).toHaveLength(1);
    const { path } = cuts()[0] as { path: KnifePlace[] };
    expect(path).toHaveLength(4);
    expect(path[3]).toEqual(path[0]);
    expect(knife.isOpen()).toBe(false);
  });

  it('cuts on a double click, whose second click adds nothing', () => {
    const { knife, cuts } = test;
    const [start, end] = [at(0.5, 0.5), at(-0.5, 0.5)];
    click(start, start);
    knife.doubleClick();
    expect(count()).toBe(1); // One place alone is no cut.
    click(end, beside(end, 2));
    knife.doubleClick();
    expect(cuts()[0]).toMatchObject({ path: [{}, {}] });
  });

  it('refuses a place without a way to it, and shows a straight line there', () => {
    const { knife, refused, shown, onProblem } = test;
    click(at(0.5, 0.5));
    refused.line = true;
    knife.hover(at(-0.5, 0.5));
    expect(shown()?.next).toMatchObject({ problem: { code: 'edit.knifeUnclear' } });
    expect(shown()?.next?.line).toHaveLength(1);
    expect(onProblem).not.toHaveBeenCalled();
    click(at(-0.5, 0.5));
    expect(onProblem).toHaveBeenCalledOnce();
    expect(count()).toBe(1);
    refused.line = false;
    click(at(-0.5, 0.5));
    expect(count()).toBe(2);
  });

  it('keeps the path when a click misses the object or the cut is refused', () => {
    const { knife, refused, onMissed, onProblem } = test;
    click(at(0.5, 0.5), at(-0.5, 0.5), at(-0.5, -0.5), at(3, 3));
    expect(onMissed).toHaveBeenCalledOnce();
    refused.cut = true;
    knife.finish();
    expect(count()).toBe(3);
    // Closing it is refused as well, and does not leave the closing place behind.
    click(at(0.5, 0.5));
    expect(count()).toBe(3);
    expect(onProblem).toHaveBeenCalledTimes(2);
  });

  it('does not cut on a double click that was refused or has missed', () => {
    const { knife, refused, cuts, onMissed, onProblem } = test;
    const twice = (point: { x: number; y: number }) => {
      click(point, point);
      knife.doubleClick();
    };
    click(at(0.5, 0.5), at(-0.5, 0.5), at(-0.5, -0.5));
    twice(at(3, 3));
    expect(onMissed).toHaveBeenCalledTimes(2);
    refused.line = true;
    twice(at(0.5, -0.5));
    refused.line = false;
    refused.cut = true;
    twice(at(0.5, 0.5)); // Closing it.
    expect(onProblem).toHaveBeenCalledTimes(4);
    refused.cut = false;
    expect([count(), cuts().length]).toEqual([3, 2]); // Both only tried to close it.
    // Where the path ends already it means "that was all".
    twice(at(-0.5, -0.5));
    expect(cuts()[2]).toMatchObject({ path: [{}, {}, {}] });
  });

  it('goes back place by place', () => {
    const { knife } = test;
    click(at(0.5, 0.5), at(-0.5, 0.5));
    expect(knife.stepBack()).toBe(true);
    expect(count()).toBe(1);
    expect(knife.stepBack()).toBe(true);
    expect(knife.isOpen()).toBe(false);
    expect(knife.stepBack()).toBe(false);
  });

  it('takes both ends of a stroke, but not of a shaking hand', () => {
    const { knife, cuts } = test;
    const [start, end] = [at(0.5, 0.5), at(-0.5, 0.5)];
    let drag = knife.start(start);
    drag.move(beside(start, 6), {} as never);
    drag.finish({} as never);
    expect(count()).toBe(1);
    knife.stepBack();

    drag = knife.start(start);
    drag.move(end, {} as never);
    expect(count()).toBe(1);
    drag.finish({} as never);
    expect(count()).toBe(2);
    // The next one goes on from there, and cancelled it takes back only itself.
    drag = knife.start(end);
    drag.move(at(-0.5, -0.5), {} as never);
    drag.cancel();
    expect(count()).toBe(2);
    knife.finish();
    expect(cuts()[0]).toMatchObject({ path: [{}, {}] });
  });

  it('forgets the path when the document changes or the tool is put down', () => {
    const { knife, shown } = test;
    click(at(0.5, 0.5));
    knife.clear();
    expect(shown()).toEqual({ places: [], line: [], next: null });
    click(at(0.5, 0.5));
    knife.setOn(false);
    expect(shown()).toBeNull();
    expect(knife.isOpen()).toBe(false);
  });

  it('keeps the path while only the selection or the mirror changes', () => {
    const { knife, refused, shown, onProblem } = test;
    const change = (name: string, kind = 'execute') =>
      keepsPlaces({ kind, command: { name } } as Parameters<typeof keepsPlaces>[0]);
    expect(['edit.selectKind', 'edit.selectBy', 'edit.setMirror'].every((it) => change(it))).toBe(
      true,
    );
    expect(['mesh.fill', 'edit.start', 'edit.stop'].some((it) => change(it))).toBe(false);
    // Taking back a step may bring back another mesh.
    expect(change('edit.select', 'undo')).toBe(false);

    click(at(0.5, 0.5), at(-0.5, 0.5), at(-0.5, -0.5));
    knife.recheck();
    expect(shown()).toMatchObject({ places: [{}, {}, {}], line: [{}, {}] });
    // The other side of the mirror may have no way.
    refused.line = true;
    knife.recheck();
    expect([count(), onProblem.mock.calls.length]).toEqual([0, 1]);
  });

  it('forgets where the pointer was when the view changes', () => {
    const { knife, shown } = test;
    click(at(0.5, 0.5));
    knife.hover(at(0.2, 0.2));
    knife.refresh();
    expect(shown()).toMatchObject({ places: [{}], next: null });
    knife.hover(null);
    expect(count()).toBe(1);
  });

  it('does not take a crash for a refusal', () => {
    const crashed = createKnife({
      session: {
        knifeQuery: () => ({ place: { on: 'point', point: 0 }, at: [0, 0, 0] }),
        knifeLine: () => [],
        execute: () => {
          throw refusal('core.crashed');
        },
      },
      ...{ camera: () => camera, size, isThrough: () => true },
      ...{ onChange: vi.fn(), onProblem: vi.fn(), onMissed: vi.fn() },
    });
    crashed.setOn(true);
    crashed.click(at(0, 0));
    expect(() => {
      crashed.finish();
    }).toThrow('core.crashed');
  });
});
