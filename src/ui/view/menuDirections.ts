/**
 * The menu around the pointer without its looks: what it offers where, which way the hand went,
 * and where it fits.
 */
import type { CoreSession, ElementKind } from '../../session';
import type { ScreenPoint } from '../../viewport';

/** In the order in which they are read out: the top, the right half, the bottom, the left half. */
export const directions = [
  ...(['up', 'upRight', 'right', 'downRight'] as const),
  ...(['down', 'upLeft', 'left', 'downLeft'] as const),
] as const;
export type Direction = (typeof directions)[number];

/**
 * What the menu is about: a spot beside everything, whole objects, an object that is being edited
 * without anything selected, or its selected parts.
 */
export type Situation = 'space' | 'object' | 'editing' | ElementKind;

export interface RoundMenuState {
  /** On the 3D view; null for its middle. */
  at: ScreenPoint | null;
  situation: Situation;
  /** Where the pointer leads while the button is held down. */
  aimed: Direction | null;
}

/**
 * Ids of tools from the registry. The hand learns directions, not places in a list:
 *   - a tool has the same direction wherever it appears (a test watches over it);
 *   - up looks closer, left starts and ends editing, down deletes and is empty where nothing can
 *     be deleted; right is what is needed most, and the upper left has to do with selecting.
 * A tool that the level hides or that does not exist leaves its direction empty.
 */
export const roundMenus: Record<Situation, Partial<Record<Direction, string>>> = {
  space: {
    up: 'showAll',
    upRight: 'addSphere',
    right: 'addCube',
    downRight: 'addCylinder',
    upLeft: 'selectAll',
    left: 'editMode',
    downLeft: 'paste',
  },
  object: {
    up: 'focus',
    upRight: 'dropToGround',
    right: 'duplicate',
    downRight: 'hide',
    down: 'delete',
    upLeft: 'rename',
    left: 'editMode',
    downLeft: 'group',
  },
  editing: {
    up: 'focus',
    upRight: 'editPoints',
    right: 'editEdges',
    downRight: 'editFaces',
    upLeft: 'selectAll',
    left: 'editMode',
  },
  points: {
    up: 'focus',
    upRight: 'fill',
    right: 'merge',
    downRight: 'subdivide',
    down: 'delete',
    upLeft: 'selectLinked',
    left: 'editMode',
    downLeft: 'dissolve',
  },
  edges: {
    up: 'focus',
    upRight: 'slide',
    right: 'cutLoop',
    downRight: 'subdivide',
    down: 'delete',
    upLeft: 'selectLoop',
    left: 'editMode',
    downLeft: 'dissolve',
  },
  faces: {
    up: 'focus',
    upRight: 'inset',
    right: 'extrude',
    downRight: 'subdivide',
    down: 'delete',
    upLeft: 'selectLinked',
    left: 'editMode',
    downLeft: 'dissolve',
  },
};

/** What stands in the menu, in the order of `directions`, taken from the tools that are `offered`. */
export function entriesOf<Tool extends { id: string }>(
  situation: Situation,
  offered: readonly Tool[],
): { direction: Direction; tool: Tool }[] {
  return directions.flatMap((direction) => {
    const id = roundMenus[situation][direction];
    const tool = offered.find((it) => it.id === id);
    return tool ? [{ direction, tool }] : [];
  });
}

/** `isOnObject` matters only while nothing is being edited. */
export function situationOf(session: CoreSession, isOnObject: boolean): Situation {
  const edited = session.editInfo();
  if (edited) return edited.selected > 0 ? edited.kind : 'editing';
  return isOnObject ? 'object' : 'space';
}

/** Less movement than this is a click; the ring in the middle of the menu is as large. */
export const STROKE_LENGTH = 24;

/** Clockwise from the right, as angles grow on a screen, where Y points down. */
const around: readonly Direction[] = [
  ...(['right', 'downRight', 'down', 'downLeft'] as const),
  ...(['left', 'upLeft', 'up', 'upRight'] as const),
];
const EIGHTH = Math.PI / 4;

/** Null for a movement that is too short to be meant. */
export function directionOf({ x, y }: ScreenPoint): Direction | null {
  if (Math.hypot(x, y) < STROKE_LENGTH) return null;
  const eighths = Math.round(Math.atan2(y, x) / EIGHTH);
  return around[(eighths + around.length) % around.length] ?? null;
}

/** In degrees, clockwise from the right. */
export const angleOf = (direction: Direction): number => around.indexOf(direction) * 45;

const byArrow = {
  ArrowUp: {
    start: 'up',
    ...{ down: 'downLeft', downLeft: 'left', left: 'upLeft', upLeft: 'up' },
    ...{ up: 'downRight', downRight: 'right', right: 'upRight', upRight: 'up' },
  },
  ArrowDown: {
    start: 'down',
    ...{ up: 'upRight', upRight: 'right', right: 'downRight', downRight: 'down' },
    ...{ down: 'upLeft', upLeft: 'left', left: 'downLeft', downLeft: 'down' },
  },
  ArrowRight: {
    start: 'right',
    ...{ up: 'upRight', upRight: 'upRight', right: 'right', downRight: 'downRight' },
    ...{ down: 'downRight', upLeft: 'upRight', left: 'right', downLeft: 'downRight' },
  },
  ArrowLeft: {
    start: 'left',
    ...{ up: 'upLeft', upRight: 'upLeft', right: 'left', downRight: 'downLeft' },
    ...{ down: 'downLeft', upLeft: 'upLeft', left: 'left', downLeft: 'downLeft' },
  },
} as const satisfies Record<string, Record<Direction | 'start', Direction>>;

/**
 * Where an arrow key leads from an entry, or from none. Down runs through the right half and then
 * through the left one: from the first entry on, this key alone comes to all of them, as in other
 * menus. Null for other keys and when there is nothing that way.
 */
export function neighbour(
  from: Direction | null,
  key: string,
  isThere: (direction: Direction) => boolean,
): Direction | null {
  if (!(key in byArrow)) return null;
  const next = byArrow[key as keyof typeof byArrow];
  let found: Direction = next[from ?? 'start'];
  for (let tries = 1; tries < directions.length && !isThere(found); tries += 1) found = next[found];
  return isThere(found) ? found : null;
}

/** Edges in CSS pixels; Y points down. */
export interface Edges {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/**
 * The nearest place to `middle` where nothing of the menu lies outside of `room`. `reach` tells
 * how far it extends from its middle: to the left and to the top these are negative numbers.
 * In a room that is too small, the left and the upper part are the ones that can be seen.
 */
export function fitInside(middle: ScreenPoint, reach: Edges, room: Edges): ScreenPoint {
  return {
    x: Math.max(room.left - reach.left, Math.min(middle.x, room.right - reach.right)),
    y: Math.max(room.top - reach.top, Math.min(middle.y, room.bottom - reach.bottom)),
  };
}
