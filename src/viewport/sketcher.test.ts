import { beforeEach, describe, expect, it, vi } from 'vitest';
import { CoreError, type Command, type ObjectInfo, type Ray, type RayHit } from '../session';
import { DEFAULT_CAMERA, project, viewFrom } from './camera';
import { createSketcher } from './sketcher';
import type { CameraState, ScreenPoint, SketchInfo, ViewSide } from './types';
import type { Vec3 } from './vectors';

const size = { width: 800, height: 600 };
const plain = { shiftKey: false, ctrlKey: false };
const ctrl = { ...plain, ctrlKey: true };
const refusal = (code: string) => new CoreError(code, `error.${code}`);
/** The top of a box that stands on the ground, 1 m high. */
const TOP: Vec3[] = [
  [-1, -1, 1],
  [1, -1, 1],
  [1, 1, 1],
  [-1, 1, 1],
];

function setUp(side: ViewSide = 'top') {
  let camera: CameraState = viewFrom({ ...DEFAULT_CAMERA, target: [0, 0, 0] }, side);
  const world = { refused: false, hasBox: false, middle: null as Vec3 | null };
  const execute = vi.fn((command: Command) => {
    if (world.refused) throw refusal('outline.empty');
    return command;
  });
  const reported = { onProblem: vi.fn(), onMissed: vi.fn(), onMade: vi.fn() };
  let info: SketchInfo | null = null;
  const sketcher = createSketcher({
    session: {
      rayQuery({ origin, direction }: Ray): RayHit | null {
        const way = (1 - origin[2]) / direction[2];
        const place = [0, 1].map((axis) => (origin[axis] ?? 0) + way * (direction[axis] ?? 0));
        const isOn = world.hasBox && way > 0 && place.every((it) => Math.abs(it) <= 1);
        return isOn ? ({ object: 7, face: 0 } as RayHit) : null;
      },
      faceCorners: () => TOP,
      objects: () => [
        { id: 7, transform: { position: [0, 0, 0], rotation: [0, 0, 0, 1] } } as ObjectInfo,
      ],
      execute: execute as never,
      // Somewhere beside, if only by its name.
      placeForOutline: (_, [x, y, z]) => [x + 100, y, z],
    },
    camera: () => camera,
    middle: () => world.middle ?? camera.target,
    size,
    onChange: (next) => (info = next),
    ...reported,
  });
  sketcher.setOn(true);
  const at = (...place: Vec3): ScreenPoint => {
    const seen = project(camera, size, place);
    if (!seen) throw new Error('not visible');
    return { x: seen.x, y: seen.y };
  };
  const made = () => {
    const [command] = execute.mock.calls.at(-1) ?? [];
    if (command?.name !== 'outline.add') throw new Error('nothing was made');
    return command.params;
  };
  return {
    ...{ sketcher, world, execute, made, at },
    ...reported,
    shown: () => info,
    look: (next: Partial<CameraState>) => {
      camera = { ...camera, ...next };
      sketcher.refresh();
    },
    click: (...places: Vec3[]) => {
      for (const place of places) sketcher.click(at(...place), plain);
    },
    type: (text: string) => [...text].map((key) => sketcher.type?.(key)),
  };
}

let test: ReturnType<typeof setUp>;
beforeEach(() => {
  test = setUp();
});
const near = (found: readonly number[] | undefined, wanted: readonly number[], digits = 4) => {
  expect(found).toHaveLength(wanted.length);
  wanted.forEach((value, index) => {
    expect(found?.[index]).toBeCloseTo(value, digits);
  });
};
const beside = ({ x, y }: ScreenPoint, dx: number, dy = 0) => ({ x: x + dx, y: y + dy });

describe('drawing with straight walls', () => {
  it('goes from corner to corner and back to the first one', () => {
    const { sketcher, click, shown, at, made } = test;
    expect(shown()).toMatchObject({ body: 'thick', line: [], next: null });
    sketcher.hover(at(-1, -1, 0), plain);
    // How the sheet lies there; that is of no interest once it is chosen.
    expect(shown()?.patch).toHaveLength(4);
    click([-1, -1, 0], [2, -1, 0]);
    sketcher.hover(at(2.03, 0.5, 0), plain);
    expect(shown()).toMatchObject({ patch: [], next: { closes: false, snaps: false } });
    // Straight above the last corner, without a line to it: there will be one anyway.
    near([shown()?.next?.length ?? 0], [1.5]);
    expect(shown()?.next?.guides).toEqual([]);
    click([2.03, 0.5, 0]);
    sketcher.hover(at(-1.03, 0.53, 0), plain);
    expect(shown()?.next?.guides).toHaveLength(1);
    click([-1.03, 0.53, 0]);
    sketcher.hover(beside(at(-1, -1, 0), 8), plain);
    expect(shown()?.next?.closes).toBe(true);
    expect(test.onMade).not.toHaveBeenCalled();
    sketcher.click(beside(at(-1, -1, 0), 8), plain);
    const { outline, position, degrees } = made();
    expect(outline.corners).toHaveLength(4);
    near(outline.corners.flat(), [-1, -1, 2, -1, 2, 0.5, -1, 0.5]);
    // A round number near 15 % of 3 m, exactly where it was drawn.
    expect(outline.body).toEqual({ kind: 'thick', height: 0.5 });
    expect({ position, degrees }).toEqual({ position: [0, 0, 0], degrees: [0, 0, 0] });
    expect(test.onMade).toHaveBeenCalledOnce();
    expect(shown()?.line).toEqual([]);
  });

  it('ends with a double click or Enter as well', () => {
    const { sketcher, click, made, at, execute } = test;
    click([0, 0, 0], [1, 0, 0], [1, 1, 0]);
    sketcher.click(at(1, 1, 0), plain); // The second one of a double click.
    sketcher.doubleClick();
    expect(made().outline.corners).toHaveLength(3);
    expect(sketcher.isAfterLast(at(1, 1, 0))).toBe(false);
    click([0, 0, 0], [1, 0, 0], [0, 1, 0]);
    sketcher.finish();
    expect(execute).toHaveBeenCalledTimes(2);
    sketcher.finish();
    expect(execute).toHaveBeenCalledTimes(2);
  });

  it('goes as far as is typed, in the direction of the pointer', () => {
    const { sketcher, click, shown, at, type, made } = test;
    expect(type('3')).toEqual([false]);
    click([0, 0, 0]);
    sketcher.hover(at(1, 0, 0), plain);
    // The space bar would search a command, and M is the measuring tool.
    expect(type('60 cm')).toEqual([true, true, true, true, true]);
    expect(type('m-')).toEqual([true, true]);
    expect(shown()?.typed).toBe('60 cm');
    near([shown()?.next?.length ?? 0], [0.6]);
    // Neither the wheel nor leaving the view with the pointer changes it.
    test.look({ distance: 4 });
    sketcher.hover(null, plain);
    near([shown()?.next?.length ?? 0], [0.6]);
    sketcher.finish();
    expect(shown()).toMatchObject({ typed: null, corners: [{}, {}] });
    sketcher.setTypedLength(0.01);
    sketcher.hover(at(0.6, 1, 0), plain);
    type('5');
    sketcher.type?.('Backspace');
    expect(shown()?.typed).toBeNull();
    type('30');
    click([0.6, 1, 0]);
    sketcher.finish();
    near(made().outline.corners.flat(), [0, 0, 0.6, 0, 0.6, 0.3]);
  });

  it('holds on to the grid, and Ctrl does the opposite', () => {
    const { sketcher, shown, at } = test;
    sketcher.setSnapping(true);
    sketcher.hover(at(0.512, 0.488, 0), plain);
    expect(shown()?.next).toMatchObject({ snaps: true, at: at(0.5, 0.5, 0) });
    sketcher.hover(at(0.512, 0.488, 0), ctrl);
    expect(shown()?.next).toMatchObject({ snaps: false });
    sketcher.setSnapping(false);
    sketcher.hover(at(0.512, 0.488, 0), ctrl);
    expect(shown()?.next?.snaps).toBe(true);
  });

  it('draws on the face under the first corner, also beyond its rim', () => {
    const { sketcher, world, click, made, at } = test;
    world.hasBox = true;
    sketcher.click(beside(at(1, 1, 1), -5, 5), plain);
    click([3, 0, 1], [0, 3, 1]);
    sketcher.finish();
    const { outline, position, degrees } = made();
    near(outline.corners.flat(), [1, 1, 3, 0, 0, 3]);
    expect({ position, degrees }).toEqual({ position: [0, 0, 1], degrees: [0, 0, 0] });
  });

  it('draws on a wall for whoever looks from the side', () => {
    test = setUp('right');
    const { click, sketcher, made } = test;
    click([0, -1, 0], [0, 1, 0], [0, 0, 2]);
    sketcher.finish();
    const { outline, degrees } = made();
    near(outline.corners.flat(), [-1, 0, 1, 0, 0, 2]);
    near(degrees, [90, 0, 90]);
  });

  it('says that there is nothing to draw on', () => {
    test.look({ pitch: 0.2 });
    test.sketcher.hover({ x: 400, y: 1 }, plain);
    expect(test.shown()?.next).toBeNull();
    test.sketcher.click({ x: 400, y: 1 }, plain);
    expect(test.onMissed).toHaveBeenCalledExactlyOnceWith(false);
    expect(test.sketcher.isOpen()).toBe(false);
    test.click([0, 0, 0]);
    test.look({ pitch: 0 });
    test.sketcher.click({ x: 300, y: 300 }, plain);
    expect(test.onMissed).toHaveBeenLastCalledWith(true);
    expect(test.shown()?.corners).toHaveLength(1);
  });
});

describe('drawing by hand', () => {
  /** Along these places, as a hand would. */
  const stroke = (points: ScreenPoint[]) => {
    const [start, ...others] = points as [ScreenPoint, ...ScreenPoint[]];
    const drag = test.sketcher.start(start, plain);
    for (const point of others) drag.move(point, plain, [point]);
    return drag;
  };
  const arc = (part: number, radius = 1) =>
    Array.from({ length: 61 }, (_, step) => {
      const angle = (step / 60) * part * 2 * Math.PI;
      return test.at(radius * Math.cos(angle), radius * Math.sin(angle), 0);
    });

  it('makes a shape of one stroke that comes back', () => {
    const drag = stroke(arc(0.95));
    expect(test.shown()).toMatchObject({ byHand: true, corners: [] });
    drag.finish(plain);
    const { corners } = test.made().outline;
    expect(corners.length).toBeGreaterThan(12);
    for (const corner of corners) near([Math.hypot(...corner)], [1], 1);
  });

  it('goes on after a stroke that does not come back', () => {
    stroke(arc(0.5)).finish(plain);
    expect(test.execute).not.toHaveBeenCalled();
    expect(test.sketcher.isOpen()).toBe(true);
    test.click([-1, -1, 0], [1, -1, 0]);
    // Undone like any other step, all of it at once.
    expect(test.shown()?.corners).toHaveLength(2);
    test.sketcher.finish();
    const { corners } = test.made().outline;
    near(corners.at(-1), [1, -1]);
    near(corners.at(0), [1, 0], 2);
  });

  it('leaves no trace of a stroke that was given up', () => {
    const { shown, sketcher, click } = test;
    stroke(arc(0.5)).cancel();
    expect(shown()?.line).toEqual([]);
    expect(sketcher.isOpen()).toBe(false);
    click([0, 0, 0]);
    stroke(arc(0.5)).cancel();
    expect(shown()?.line).toHaveLength(1);
  });

  it('takes a hand that shakes for a click', () => {
    const start = test.at(0, 0, 0);
    stroke([start, beside(start, 6), beside(start, 9, 4)]).finish(plain);
    expect(test.shown()?.corners).toHaveLength(1);
  });
});

describe('drawing one half of what is turned', () => {
  beforeEach(() => {
    test = setUp('front');
    test.sketcher.setBody('turned');
    test.look({ target: [2, 0, 1] });
  });

  it('shows the axis and the other half, and ends at the axis', () => {
    const { sketcher, click, shown, at, made } = test;
    expect(shown()?.axis).not.toBeNull();
    sketcher.click(beside(at(2, 0, 0), 5, 4), plain);
    click([2.5, 0, 0], [2.3, 0, 1]);
    // From here on the axis stays where it is, whatever the user looks at.
    test.look({ target: [1, 0, 1] });
    sketcher.hover(at(2.6, 0, 1.4), plain);
    const [end, other] = [shown()?.mirrored.at(-1), at(1.4, 0, 1.4)];
    near([end?.x ?? 0, end?.y ?? 0], [other.x, other.y]);
    expect(shown()?.next?.closes).toBe(false);
    click([2.6, 0, 1.4]);
    sketcher.hover(at(1.5, 0, 1.4), plain);
    expect(shown()?.next).toMatchObject({ closes: true, at: at(2, 0, 1.4) });
    sketcher.click(at(1.5, 0, 1.4), plain);
    const { outline, position, degrees } = made();
    near(outline.corners.flat(), [0, 0, 0.5, 0, 0.3, 1, 0.6, 1.4, 0, 1.4], 3);
    expect(outline.body).toEqual({ kind: 'turned', segments: 32 });
    near(position, [102, 0, 0]);
    expect(degrees).toEqual([0, 0, 0]);
    // The second one of a double click means nothing else.
    expect(sketcher.isAfterLast(at(1.5, 0, 1.4))).toBe(true);
  });

  it('puts the axis into the middle of what is not covered', () => {
    const { shown, look, world, at } = test;
    world.middle = [1.5, 0, 1];
    look({});
    near([shown()?.axis?.[0].x ?? 0], [at(1.5, 0, 0).x]);
  });

  it('joins open ends to the axis, and can be drawn on the left and in the air', () => {
    const { sketcher, click, made } = test;
    click([1.5, 0, 0.5], [1, 0, 1.5]);
    sketcher.finish();
    near(made().outline.corners.flat(), [0, 0, 0.5, 0, 1, 1, 0, 1], 3);
  });

  it('does not end where nothing could be turned yet', () => {
    const { sketcher, click, shown, at } = test;
    click([2.5, 0, 0]);
    sketcher.hover(at(2, 0, 0), plain);
    expect(shown()?.next).toMatchObject({ closes: false, snaps: true });
  });

  it('needs only one stroke', () => {
    const { sketcher, at, made } = test;
    const drag = sketcher.start(at(2.5, 0, 0), plain);
    for (let step = 1; step <= 40; step += 1) {
      const point = at(2.5 + 0.2 * Math.sin(step / 8), 0, step / 25);
      drag.move(point, plain, [point]);
    }
    drag.finish(plain);
    const { corners } = made().outline;
    expect(corners.length).toBeGreaterThan(5);
    near(corners[0], [0, 0], 2);
    near([corners.at(-1)?.[0] ?? 1], [0]);
  });

  it('begins anew when another kind of body is chosen', () => {
    test.click([2.5, 0, 0]);
    test.sketcher.setBody('thick');
    expect(test.shown()).toMatchObject({ body: 'thick', line: [], axis: null });
  });
});

it('takes back one step after the other, and keeps a line that was refused', () => {
  const { sketcher, click, shown, world, at, type } = test;
  expect(sketcher.stepBack()).toBe(false);
  click([0, 0, 0], [1, 0, 0], [2, 0, 0]);
  world.refused = true;
  sketcher.finish();
  expect(test.onProblem).toHaveBeenCalledOnce();
  expect(shown()?.corners).toHaveLength(3);
  sketcher.hover(at(1, 1, 0), plain);
  type('5');
  // First the number, then the corners.
  expect(sketcher.stepBack()).toBe(true);
  expect(shown()).toMatchObject({ typed: null, corners: [{}, {}, {}] });
  sketcher.stepBack();
  expect(shown()?.corners).toHaveLength(2);
  sketcher.setOn(false);
  expect(shown()).toBeNull();
  sketcher.setOn(true);
  expect(sketcher.isOpen()).toBe(false);
});
