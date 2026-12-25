import { describe, expect, it } from 'vitest';

import type { GroupInfo } from '../../session';
import { objectInfo } from '../../viewport/testing';
import { ALWAYS_ALL, SPARE, countRows, findRow, numberRows, rowsNeeded, slotsOf } from './rows';
import { sceneTree, type SceneNode } from './tree';

const name = { key: 'group.unnamed', custom: null, number: 1 } as GroupInfo['name'];
const group = (id: number, parent: number | null = null): GroupInfo => ({ id, name, parent });
const nameOf = (node: SceneNode) => (node.kind === 'object' ? node.object.id : node.group.id);

/** 1, then the group 90 with 2, the group 91 in it with 3 and 4, and 5; then 6. */
const tree = sceneTree(
  [
    objectInfo(1),
    objectInfo(2, { group: 90 }),
    ...[3, 4].map((id) => objectInfo(id, { group: 91 })),
    objectInfo(5, { group: 90 }),
    objectInfo(6),
  ],
  [group(90), group(91, 90)],
);
const plain = (count: number) =>
  numberRows(
    sceneTree(
      Array.from({ length: count }, (_, id) => objectInfo(id + 1)),
      [],
    ),
    () => true,
  );

/** Ids of the rows, and how many are only room. */
function shown(rows: ReturnType<typeof numberRows>, isNeeded: ReturnType<typeof rowsNeeded>) {
  const list: (number | string)[] = [];
  const visit = (level: typeof rows) => {
    for (const slot of slotsOf(level, isNeeded)) {
      if ('room' in slot) list.push(`+${String(slot.room)}`);
      else {
        list.push(nameOf(slot.row.node));
        visit(slot.row.children);
      }
    }
  };
  visit(rows);
  return list;
}

describe('numberRows', () => {
  it('counts from top to bottom, through all open groups', () => {
    const rows = numberRows(tree, () => true);
    expect(countRows(rows)).toBe(8);
    const places = [1, 90, 2, 91, 3, 4, 5, 6].map(
      (id) => findRow(rows, (node) => nameOf(node) === id)?.index,
    );
    expect(places).toEqual([0, 1, 2, 3, 4, 5, 6, 7]);
    expect(rows.map(({ index, end }) => [index, end])).toEqual([
      [0, 1],
      [1, 7],
      [7, 8],
    ]);
  });

  it('counts nothing in a closed group', () => {
    const rows = numberRows(tree, ({ group: { id } }) => id !== 91);
    expect(countRows(rows)).toBe(6);
    expect(findRow(rows, (node) => nameOf(node) === 3)).toBeNull();
    expect(countRows([])).toBe(0);
  });
});

describe('rowsNeeded and slotsOf', () => {
  it('show a short list as a whole', () => {
    const rows = plain(ALWAYS_ALL);
    const isNeeded = rowsNeeded(countRows(rows), { first: 0, last: 5 }, []);
    expect(shown(rows, isNeeded)).toHaveLength(ALWAYS_ALL);
  });

  it('show what is seen, some more, the ends and what is asked for; the rest is room', () => {
    const rows = plain(500);
    const isNeeded = rowsNeeded(500, { first: 200, last: 210 }, [30, 450]);
    const list = shown(rows, isNeeded);
    const around = Array.from({ length: 11 + 2 * SPARE }, (_, number) => 201 - SPARE + number);
    expect(list).toEqual([
      ...[1, '+29', 31, `+${String(200 - SPARE - 31)}`],
      ...around,
      ...[`+${String(450 - 211 - SPARE)}`, 451, '+48', 500],
    ]);
    const rooms = list.filter((it) => typeof it === 'string').map(Number);
    const others = list.length - rooms.length;
    expect(rooms.reduce((sum, room) => sum + room, others)).toBe(500);
  });

  it('keep the groups around a row, and make room for a whole group at once', () => {
    const rows = numberRows(tree, () => true);
    const only = (...wanted: number[]) => {
      return (from: number, end: number) => wanted.some((it) => it >= from && it < end);
    };
    expect(shown(rows, only(5))).toEqual(['+1', 90, '+1', 91, '+1', 4, '+1', '+1']);
    expect(shown(rows, only(0))).toEqual([1, '+7']);
    expect(shown(rows, only(7))).toEqual(['+7', 6]);
  });
});
