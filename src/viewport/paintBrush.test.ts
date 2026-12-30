import { beforeEach, describe, expect, it, vi } from 'vitest';
import { CoreError, type Change, type Command, type CoreSession } from '../session';
import { DEFAULT_CAMERA } from './camera';
import { createBrushPainter } from './paintBrush';
import type { SelectionArea } from './types';

const none = { shiftKey: false, ctrlKey: false };
const ctrl = { shiftKey: false, ctrlKey: true };
const at = (x: number, y = 0) => ({ x, y });
const change = {} as Change;
const RED = '#ff0000';

let done: (Command | 'commit' | 'cancel')[];
/** What lies below the pointer. */
let below: number | null;
let isCoarse: boolean;
let refusal: CoreError | null;
let coarse: number[];
let problems: string[];
let shown: (SelectionArea | null)[];
let sizes: number[];

function painter() {
  const session: Partial<CoreSession> = {
    paintQuery: () => (below === null ? null : { object: below, material: null, painted: null }),
    fineness: () => ({ isCoarse, nextSpacing: 0.02 }),
    preview(command) {
      if (refusal) throw refusal;
      // A brush never paints with a kept material.
      done.push(command as Command);
      return change;
    },
    commit() {
      done.push('commit');
      return change;
    },
    cancel() {
      done.push('cancel');
      return change;
    },
  };
  const brush = createBrushPainter({
    session: session as CoreSession,
    camera: () => DEFAULT_CAMERA,
    size: { width: 800, height: 600 },
    isThrough: () => false,
    requestDraw: () => undefined,
    onArea: (area) => shown.push(area),
    onBrushSize: (size) => sizes.push(size),
    onProblem: ({ code }) => problems.push(code),
    onFewPoints: (object) => coarse.push(object),
  });
  brush.setPaint({ color: RED, strength: 0.5 });
  brush.setBrushSize(40);
  brush.setOn(true);
  return brush;
}
/** As far as the next picture, also where a step takes long. */
function draw(brush: ReturnType<typeof painter>) {
  brush.advance();
  if (brush.isWaiting()) brush.advance();
}
const paramsOf = (what: (typeof done)[number] | undefined) =>
  typeof what === 'object' && what.name === 'object.paint' ? what.params : null;

beforeEach(() => {
  done = [];
  below = 7;
  isCoarse = false;
  refusal = null;
  coarse = [];
  problems = [];
  shown = [];
  sizes = [];
  vi.restoreAllMocks();
});

describe('a stroke', () => {
  it('is painted once per picture, always the whole way, and is one step', () => {
    const brush = painter();
    const drag = brush.start(at(10), none);
    draw(brush);
    drag.move(at(30), none, [at(20), at(21), at(30)]);
    expect(done).toHaveLength(1);
    draw(brush);
    drag.finish(none);
    expect(done).toHaveLength(3);
    expect(paramsOf(done[0])).toMatchObject({ object: 7, path: [[10, 0]], radius: 20 });
    expect(paramsOf(done[1])).toMatchObject({
      ...{ strength: 0.5, color: RED },
      path: [
        [10, 0],
        [20, 0],
        [30, 0],
      ],
    });
    expect(done[2]).toBe('commit');
  });

  it('is a dab when nothing moves, even before the next picture', () => {
    const brush = painter();
    brush.start(at(10), none).finish(none);
    expect([paramsOf(done[0])?.path, done[1]]).toEqual([[[10, 0]], 'commit']);
  });

  it('stays on the object where it began', () => {
    const brush = painter();
    const drag = brush.start(at(10), none);
    draw(brush);
    below = 8;
    drag.move(at(30), none);
    draw(brush);
    expect(paramsOf(done[1])?.object).toBe(7);
  });

  it('begins beside the model as soon as it comes to one', () => {
    below = null;
    const brush = painter();
    const drag = brush.start(at(0), none);
    draw(brush);
    drag.move(at(50), none);
    draw(brush);
    expect(done).toEqual([]);
    below = 7;
    drag.move(at(60), none);
    draw(brush);
    expect(paramsOf(done[0])?.path).toEqual([
      [50, 0],
      [60, 0],
    ]);
    below = null;
    const missed = painter();
    missed.start(at(0), none).finish(none);
    expect(done).toHaveLength(1);
  });

  it('takes paint off with Ctrl, and with the eraser', () => {
    const brush = painter();
    brush.start(at(0), ctrl).finish(none);
    brush.setPaint({ color: null, strength: 1 });
    brush.start(at(0), none).finish(none);
    expect(paramsOf(done[0])).not.toHaveProperty('color');
    expect(paramsOf(done[2])).not.toHaveProperty('color');
  });

  it('leaves no trace when it is cancelled', () => {
    const brush = painter();
    const drag = brush.start(at(0), none);
    drag.cancel();
    expect(done).toEqual([]);
    const other = brush.start(at(0), none);
    draw(brush);
    other.cancel();
    expect(done.at(-1)).toBe('cancel');
  });

  it('goes on in a second step when it is too long for one', () => {
    const brush = painter();
    const drag = brush.start(at(0), none);
    const way = Array.from({ length: 5000 }, (_, step) => at((step + 1) * 3));
    drag.move(at(15000), none, way);
    drag.finish(none);
    const [first, second] = [paramsOf(done[0]), paramsOf(done[2])];
    expect(done.map((what) => (typeof what === 'string' ? what : 'paint'))).toEqual([
      ...['paint', 'commit', 'paint', 'commit'],
    ]);
    expect(first?.path).toHaveLength(4096);
    expect(second?.path[0]).toEqual(first?.path.at(-1));
    expect(second?.path.at(-1)).toEqual([15000, 0]);
  });
});

describe('what the core refuses', () => {
  const nothing = new CoreError('edit.nothingChanges', 'error.edit.nothingChanges');

  it('is no problem when there is nothing below the brush', () => {
    const brush = painter();
    refusal = nothing;
    brush.start(at(0), none).finish(none);
    expect([done, problems]).toEqual([[], []]);
  });

  it('takes away what a wider brush had painted', () => {
    const brush = painter();
    const drag = brush.start(at(0), none);
    draw(brush);
    refusal = nothing;
    brush.turnWheel(-100);
    draw(brush);
    expect(done.at(-1)).toBe('cancel');
    drag.finish(none);
    expect(done.at(-1)).toBe('cancel');
  });

  it('is told once, and what is painted already stays', () => {
    const brush = painter();
    const drag = brush.start(at(0), none);
    draw(brush);
    refusal = new CoreError('core.busy', 'error.core.busy');
    for (const x of [10, 20, 30]) {
      drag.move(at(x), none);
      draw(brush);
    }
    drag.finish(none);
    expect(problems).toEqual(['core.busy']);
    expect(done.at(-1)).toBe('commit');
  });
});

describe('the brush', () => {
  it('is shown around the pointer, and the wheel changes it for the whole stroke', () => {
    const brush = painter();
    brush.hover(at(5, 6));
    expect(shown.at(-1)).toEqual({ kind: 'brush', center: at(5, 6), size: 40, pressed: false });
    const drag = brush.start(at(10), none);
    draw(brush);
    brush.turnWheel(200);
    draw(brush);
    expect(sizes).toEqual([109]);
    expect(paramsOf(done.at(-1))?.radius).toBeCloseTo((40 * Math.E) / 2);
    drag.finish(none);
    brush.setOn(false);
    expect(shown.at(-1)).toBeNull();
  });

  it('says once for each object that its points are too far apart', () => {
    isCoarse = true;
    const brush = painter();
    brush.start(at(0), none).finish(none);
    brush.start(at(0), none).finish(none);
    expect(coarse).toEqual([7]);
    below = 8;
    brush.start(at(0), none).finish(none);
    expect(coarse).toEqual([7, 8]);
    // Again whenever nothing has come of a stroke, but not for one that takes paint off.
    refusal = new CoreError('edit.nothingChanges', 'error.edit.nothingChanges');
    brush.start(at(0), none).finish(none);
    brush.start(at(0), ctrl).finish(none);
    expect(coarse).toEqual([7, 8, 8]);
  });
});
