import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Change, CoreSession, Elements, ScreenArea } from '../session';
import { createAreaSelector } from './area-select';
import { DEFAULT_CAMERA } from './camera';
import { editInfo, objectInfo } from './testing';
import type { SelectionArea } from './types';

const none = { shiftKey: false, ctrlKey: false };
const shift = { shiftKey: true, ctrlKey: false };
const ctrl = { shiftKey: false, ctrlKey: true };
const at = (x: number, y = 0) => ({ x, y });
const change = {} as Change;

type Asked = Parameters<CoreSession['execute']>[0];
/** What the core was asked to do, and what it answers to the next questions. */
let done: (Asked | 'commit' | 'cancel')[];
let areas: ScreenArea[];
let hits: number[];
let shown: (SelectionArea | null)[];
let sizes: number[];
let draws: number;

function selector(edited: Partial<Parameters<typeof editInfo>[0]> | null = null) {
  const push = (what: (typeof done)[number]) => {
    done.push(what);
    return change;
  };
  const session: Partial<CoreSession> = {
    objects: () => [objectInfo(1, { selected: true }), objectInfo(2), objectInfo(3)],
    editInfo: () => edited && editInfo(edited),
    // 2 and 3 are a group.
    withGroups: (ids) => (ids.some((id) => id > 1) ? [...new Set([...ids, 2, 3])] : [...ids]),
    objectsInArea: (_, area) => {
      areas.push(area);
      return hits;
    },
    elementsInArea(_, area, kind): Elements {
      areas.push(area);
      return kind === 'edges' ? { edges: hits.map((hit) => [hit, hit + 1]) } : { faces: hits };
    },
    execute: push,
    preview: push,
    commit: () => push('commit'),
    cancel: () => push('cancel'),
  };
  return createAreaSelector({
    session: session as CoreSession,
    camera: () => DEFAULT_CAMERA,
    size: { width: 800, height: 600 },
    isThrough: () => false,
    requestDraw: () => (draws += 1),
    onArea: (area) => shown.push(area),
    onBrushSize: (size) => sizes.push(size),
  });
}
const objectsOf = (command: Asked | undefined | string) =>
  typeof command === 'object' && 'params' in command && command.name === 'selection.set'
    ? command.params.objects
    : null;

beforeEach(() => {
  done = [];
  areas = [];
  hits = [];
  shown = [];
  sizes = [];
  draws = 0;
  vi.restoreAllMocks();
});

describe('the drawn outline', () => {
  it('selects at the end what it went around, groups as a whole', () => {
    const drag = selector().outline(at(0));
    drag.move(at(30), none);
    drag.move(at(31), none); // Too close to add anything.
    drag.move(at(30, 40), none);
    expect(shown.at(-1)).toEqual({ kind: 'outline', points: [at(0), at(30), at(30, 40)] });
    expect(done).toEqual([]);
    hits = [2];
    drag.finish(shift);
    expect(areas).toEqual([
      {
        kind: 'outline',
        points: [
          [0, 0],
          [30, 0],
          [30, 40],
        ],
      },
    ]);
    expect(done).toHaveLength(1);
    expect(objectsOf(done[0])).toEqual([1, 2, 3]);
    expect(shown.at(-1)).toBeNull();
  });

  it('is a click when it is too short to go around anything', () => {
    const isClick = (...points: ReturnType<typeof at>[]) => {
      const drag = selector().outline(at(0));
      for (const point of points) drag.move(point, none);
      return drag.isClick?.();
    };
    expect(isClick(at(7))).toBe(true);
    expect(isClick(at(5, 1), at(8, 3))).toBe(true);
    expect(isClick(at(40))).toBe(false);
    // Small, but around something.
    expect(isClick(at(8), at(8, 8), at(0, 8))).toBe(false);
  });

  it('takes what it crosses when it goes around nothing', () => {
    const area = (...points: ReturnType<typeof at>[]) => {
      const drag = selector({ kind: 'points', selected: 4 }).outline(at(0));
      for (const point of points) drag.move(point, none);
      areas = [];
      drag.finish(none);
      return areas[0];
    };
    const path = [
      [0, 0],
      [60, 0],
    ];
    expect(area(at(60))).toEqual({ kind: 'brush', path, radius: 3 });
    // Upright, slanting, there and back.
    expect(area(at(0, 30), at(0, 60))?.kind).toBe('brush');
    expect(area(at(30, 31), at(60, 60))?.kind).toBe('brush');
    expect(area(at(-50, 1), at(50, 1), at(0, 1))?.kind).toBe('brush');
    expect(area(at(60), at(60, 5))?.kind).toBe('outline');
  });

  it('leaves no trace when it is cancelled', () => {
    const drag = selector().outline(at(0));
    drag.move(at(30), none);
    drag.cancel();
    expect([done, areas]).toEqual([[], []]);
    expect(shown.at(-1)).toBeNull();
  });

  it('lets go of all parts beside the object, but not while adding', () => {
    const area = selector({ kind: 'faces', selected: 3 });
    area.outline(at(0)).finish(shift);
    area.outline(at(0)).finish(ctrl);
    expect(done).toEqual([]);
    area.outline(at(0)).finish(none);
    expect(done).toEqual([{ name: 'edit.selectBy', params: { by: 'nothing' } }]);
  });
});

describe('the brush', () => {
  it('is shown where the pointer is before it is pressed', () => {
    const area = selector();
    area.hover(at(5, 6));
    expect(shown).toEqual([]);
    area.setBrushSize(40);
    area.setTool('brushSelect');
    expect(shown).toEqual([{ kind: 'brush', center: at(5, 6), size: 40, pressed: false }]);
    area.hover(null);
    area.hover(at(7));
    area.setTool('lassoSelect');
    expect(shown.slice(1)).toEqual([null, expect.objectContaining({ center: at(7) }), null]);
  });

  it('selects once per frame, along the whole way since the last one', () => {
    const area = selector({ kind: 'faces', selected: 0 });
    area.setBrushSize(20);
    const drag = area.brush(at(0), none);
    hits = [4];
    area.advance();
    drag.move(at(10), none);
    drag.move(at(20), none);
    expect(areas).toHaveLength(1);
    expect(area.isWaiting()).toBe(true);
    hits = [4, 7];
    // Some computers need longer for one step; then the drawing comes first.
    area.advance();
    if (area.isWaiting()) area.advance();
    expect(areas).toEqual([
      { kind: 'brush', path: [[0, 0]], radius: 10 },
      {
        kind: 'brush',
        path: [
          [0, 0],
          [10, 0],
          [20, 0],
        ],
        radius: 10,
      },
    ]);
    // Everything of this stroke each time, because a preview starts from the beginning.
    expect(done).toEqual([
      { name: 'edit.select', params: { elements: { faces: [4] }, how: 'replace' } },
      { name: 'edit.select', params: { elements: { faces: [4, 7] }, how: 'replace' } },
    ]);
    drag.finish(none);
    expect(done.slice(2)).toEqual(['commit']);
    expect(areas).toHaveLength(2);
  });

  it('asks for no new preview where nothing new is, but does when a key changes', () => {
    const area = selector({ kind: 'edges', selected: 2 });
    hits = [1, 5];
    const drag = area.brush(at(0), shift);
    drag.finish(shift); // Before the first frame: a quick dab counts as well.
    expect(done).toEqual([
      {
        name: 'edit.select',
        params: {
          elements: {
            edges: [
              [1, 2],
              [5, 6],
            ],
          },
          how: 'add',
        },
      },
      'commit',
    ]);
    done = [];
    vi.spyOn(performance, 'now').mockReturnValue(0);
    const second = area.brush(at(0), shift);
    area.advance();
    second.move(at(3), shift);
    area.advance();
    expect(done).toHaveLength(1);
    second.move(at(3), ctrl);
    area.advance();
    expect(done[1]).toMatchObject({ params: { how: 'remove' } });
    second.cancel();
    expect(done.slice(2)).toEqual(['cancel']);
  });

  it('counts whole objects from what was selected in the beginning', () => {
    vi.spyOn(performance, 'now').mockReturnValue(0);
    const area = selector();
    const drag = area.brush(at(0), none);
    area.advance();
    hits = [3];
    drag.move(at(9), none);
    area.advance();
    drag.move(at(9), shift);
    area.advance();
    expect(done.map((it) => objectsOf(it))).toEqual([[], [3, 2], [1, 3, 2]]);
  });

  it('cancels nothing when nothing was changed', () => {
    const area = selector({ kind: 'faces', selected: 1 });
    const drag = area.brush(at(0), shift);
    area.advance();
    drag.cancel();
    area.brush(at(0), ctrl).finish(ctrl);
    expect(done).toEqual([]);
    expect(area.isWaiting()).toBe(false);
  });

  it('lets the drawing go first after a step that took long', () => {
    let time = 0;
    vi.spyOn(performance, 'now').mockImplementation(() => (time += 50));
    const area = selector({ kind: 'faces' });
    const drag = area.brush(at(0), none);
    expect(area.advance()).toBe(true);
    drag.move(at(5), none);
    expect(area.advance()).toBe(false);
    expect([areas.length, area.isWaiting()]).toEqual([1, true]);
    expect(area.advance()).toBe(true);
    expect(areas).toHaveLength(2);
  });

  it('changes its size with the wheel, also while it is pressed', () => {
    const area = selector();
    area.setTool('brushSelect');
    area.setBrushSize(100);
    area.turnWheel(30);
    expect(sizes).toEqual([116]);
    // The rounded size comes back from the settings and must not swallow small steps.
    for (let step = 0; step < 10; step += 1) {
      area.turnWheel(0.5);
      area.setBrushSize(sizes.at(-1) ?? 0);
    }
    expect(sizes.at(-1)).toBe(119);
    area.turnWheel(-5000);
    expect(sizes.at(-1)).toBe(4);
    area.turnWheel(5000);
    expect(sizes.at(-1)).toBe(500);

    area.brush(at(0), none);
    area.advance();
    const before = draws;
    area.turnWheel(-30);
    expect([area.isWaiting(), draws > before]).toEqual([true, true]);
  });
});
