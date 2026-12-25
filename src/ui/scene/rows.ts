/**
 * Which rows of the scene list are elements of the page. A scene can have thousands of objects, but
 * the list shows a dozen; the others are only room, exactly as high as they would be. They become
 * rows before anybody gets there: with the wheel, the Tab key, the search or a selection.
 */
import type { GroupNode, SceneNode } from './tree';

export interface Row {
  node: SceneNode;
  /** Its place in the whole list from top to bottom, and that of the first one after all in it. */
  index: number;
  end: number;
  /** In a closed group nothing is counted. */
  children: Row[];
}

/** What stands in the list at one level: a row, or the room of several that nobody sees. */
export type Slot = { row: Row; place: number } | { room: number; before: number };

/** So few cost nothing. */
export const ALWAYS_ALL = 60;
/** More than are seen, on both sides: Tab and the wheel are faster than the next picture. */
export const SPARE = 12;

export function numberRows(
  nodes: readonly SceneNode[],
  isOpen: (group: GroupNode) => boolean,
  start = 0,
): Row[] {
  let next = start;
  return nodes.map((node) => {
    const index = next;
    const isShown = node.kind === 'group' && isOpen(node);
    const children = isShown ? numberRows(node.children, isOpen, index + 1) : [];
    next = children.at(-1)?.end ?? index + 1;
    return { node, index, end: next, children };
  });
}

export function countRows(rows: readonly Row[]): number {
  return rows.at(-1)?.end ?? 0;
}

export function findRow(rows: readonly Row[], fits: (node: SceneNode) => boolean): Row | null {
  for (const row of rows) {
    if (fits(row.node)) return row;
    const inside = findRow(row.children, fits);
    if (inside) return inside;
  }
  return null;
}

/**
 * `first` and `last` are seen. `others` are needed all the same: with the focus, for example, or
 * the ends of the list, which Tab reaches from outside.
 */
export function rowsNeeded(
  total: number,
  seen: { first: number; last: number },
  others: readonly number[],
): (from: number, end: number) => boolean {
  if (total <= ALWAYS_ALL) return () => true;
  const [first, last] = [seen.first - SPARE, seen.last + SPARE];
  const kept = [0, total - 1, ...others];
  return (from, end) =>
    (from <= last && end > first) || kept.some((index) => index >= from && index < end);
}

/** Rows that are not needed and stand one after the other share one room. */
export function slotsOf(
  rows: readonly Row[],
  isNeeded: (from: number, end: number) => boolean,
): Slot[] {
  const slots: Slot[] = [];
  rows.forEach((row, place) => {
    if (isNeeded(row.index, row.end)) {
      slots.push({ row, place });
      return;
    }
    const size = row.end - row.index;
    const last = slots.at(-1);
    if (last && 'room' in last) last.room += size;
    else slots.push({ room: size, before: row.index });
  });
  return slots;
}
