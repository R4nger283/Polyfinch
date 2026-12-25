import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it } from 'vitest';
import { initSync } from '../../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type ElementKind } from '../../session';
import { tools } from '../tools/registry';
import {
  angleOf,
  directionOf,
  directions,
  entriesOf,
  fitInside,
  neighbour,
  roundMenus,
  situationOf,
  STROKE_LENGTH,
  type Direction,
  type Situation,
} from './menuDirections';

const situations = Object.keys(roundMenus) as Situation[];
const tableOf = (situation: Situation) =>
  Object.entries(roundMenus[situation]) as [Direction, string][];

describe('the entries', () => {
  it('are tools that work in their situation', () => {
    for (const situation of situations) {
      const mode = situation === 'space' || situation === 'object' ? 'object' : 'edit';
      for (const [direction, id] of tableOf(situation)) {
        const tool = tools.find((it) => it.id === id);
        expect(tool, `${situation} ${direction}: ${id}`).toBeDefined();
        expect(tool?.mode ?? mode, `${situation} ${direction}: ${id}`).toBe(mode);
      }
    }
  });

  it('leave their direction empty when there is no such tool', () => {
    const all = entriesOf('object', tools);
    expect(all.map(({ direction }) => direction)).toEqual(directions);
    const fewer = tools.filter(({ id }) => id !== 'duplicate');
    expect(entriesOf('object', fewer)).toEqual(all.filter(({ tool }) => tool.id !== 'duplicate'));
    for (const situation of situations) expect(entriesOf(situation, [])).toEqual([]);
  });

  it('stand once in a menu, and in the same direction in all of them', () => {
    const places = new Map<string, Direction>();
    for (const situation of situations) {
      const ids = tableOf(situation).map(([, id]) => id);
      expect(new Set(ids).size, situation).toBe(ids.length);
      for (const [direction, id] of tableOf(situation)) {
        expect(direction, `${id} in ${situation}`).toBe(places.get(id) ?? direction);
        places.set(id, direction);
      }
    }
  });

  it('never delete by surprise: down is empty where nothing can be deleted', () => {
    for (const situation of situations) {
      const expected = situation === 'space' || situation === 'editing' ? undefined : 'delete';
      expect(roundMenus[situation].down, situation).toBe(expected);
    }
  });
});

describe('what the menu is about', () => {
  beforeAll(() => {
    const file = '../../../crates/core-wasm/pkg/polyfinch_core_bg.wasm';
    initSync({ module: readFileSync(new URL(file, import.meta.url)) });
  });

  it('depends on the mode, and on what is selected while editing', async () => {
    const session = await createSession();
    expect(situationOf(session, false)).toBe('space');
    expect(situationOf(session, true)).toBe('object');
    const [object] = session.objects();
    for (const kind of ['points', 'edges', 'faces'] satisfies ElementKind[]) {
      session.execute({ name: 'edit.start', params: { object: object?.id ?? 0, kind } });
      session.execute({ name: 'edit.selectBy', params: { by: 'nothing' } });
      expect(situationOf(session, true)).toBe('editing');
      session.execute({ name: 'edit.selectBy', params: { by: 'all' } });
      expect(situationOf(session, false)).toBe(kind);
      session.execute({ name: 'edit.stop', params: {} });
    }
  });
});

describe('the way the hand went', () => {
  const towards = (degrees: number, length = 100) => {
    const angle = (degrees * Math.PI) / 180;
    return directionOf({ x: Math.cos(angle) * length, y: Math.sin(angle) * length });
  };

  it('is one of eight directions, each an eighth of the circle wide', () => {
    expect(towards(0)).toBe('right');
    expect(towards(45)).toBe('downRight');
    expect(towards(90)).toBe('down');
    expect(towards(180)).toBe('left');
    expect(towards(-180)).toBe('left');
    expect(towards(-90)).toBe('up');
    expect(towards(-45)).toBe('upRight');
    for (const direction of directions) {
      const middle = angleOf(direction);
      for (const off of [-22, 0, 22]) expect(towards(middle + off), direction).toBe(direction);
      expect(towards(middle + 23), direction).not.toBe(direction);
    }
  });

  it('counts only when it is long enough to be meant', () => {
    expect(directionOf({ x: 0, y: 0 })).toBeNull();
    expect(towards(10, STROKE_LENGTH - 0.1)).toBeNull();
    expect(towards(10, STROKE_LENGTH + 0.1)).toBe('right');
  });
});

describe('the arrow keys', () => {
  const all = () => true;

  it('go where they point', () => {
    expect(neighbour(null, 'ArrowUp', all)).toBe('up');
    expect(neighbour(null, 'ArrowLeft', all)).toBe('left');
    expect(neighbour('up', 'ArrowRight', all)).toBe('upRight');
    expect(neighbour('left', 'ArrowRight', all)).toBe('right');
    expect(neighbour('right', 'ArrowRight', all)).toBe('right');
    expect(neighbour('downLeft', 'ArrowDown', all)).toBe('down');
    expect(neighbour('right', 'Enter', all)).toBeNull();
    expect(neighbour('right', 'start', all)).toBeNull();
  });

  it('skip empty directions', () => {
    const without = (missing: Direction) => (direction: Direction) => direction !== missing;
    expect(neighbour('downRight', 'ArrowDown', without('down'))).toBe('upLeft');
    expect(neighbour('left', 'ArrowRight', without('right'))).toBeNull();
  });

  it('reach every entry with "down" alone', () => {
    // Every menu that is possible: each of the eight directions taken or empty.
    for (let taken = 1; taken < 256; taken += 1) {
      const there = directions.filter((_, index) => taken & (1 << index));
      let current = there[0] ?? null;
      const visited = new Set([current]);
      for (let presses = 1; presses < 8 && current; presses += 1) {
        current = neighbour(current, 'ArrowDown', (direction) => there.includes(direction));
        if (current) visited.add(current);
      }
      expect(visited, there.join()).toEqual(new Set(there));
    }
  });
});

describe('the place of the menu', () => {
  const reach = { left: -200, top: -120, right: 250, bottom: 120 };
  const room = { left: -100, top: -50, right: 900, bottom: 600 };
  const at = (x: number, y: number) => fitInside({ x, y }, reach, room);

  it('is around the pointer, and only as far beside it as needed', () => {
    expect(at(400, 300)).toEqual({ x: 400, y: 300 });
    expect(at(0, 300)).toEqual({ x: 100, y: 300 });
    expect(at(899, 599)).toEqual({ x: 650, y: 480 });
    expect(at(400, 0)).toEqual({ x: 400, y: 70 });
  });

  it('shows the upper left part when the window is too small', () => {
    const small = { left: 0, top: 0, right: 300, bottom: 200 };
    expect(fitInside({ x: 150, y: 100 }, reach, small)).toEqual({ x: 200, y: 120 });
  });
});
