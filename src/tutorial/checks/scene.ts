import type { ObjectInfo } from '../../session';
import { defineCheck, distance, type Check, type CheckContext } from './check.ts';

/** For checks that are about one object: nothing to measure without it. */
const ofTarget =
  <T>(measure: (target: ObjectInfo, context: CheckContext) => T) =>
  (context: CheckContext) =>
    context.target && measure(context.target, context);

/** A corner below an object: is it on the right, is it at the back? */
type Corner = readonly [right: boolean, back: boolean];

/** How far a leg may miss an object or the ground: a tenth of the way between them, or 3 cm. */
const reachOf = ({ boundsMin: [, , bottom] }: ObjectInfo) => Math.max(bottom * 0.1, 0.03);

/**
 * The corners of whatever carries an object: its middle is under the object, and its top as high
 * as the bottom of the object.
 */
export function carriersOf(target: ObjectInfo, objects: readonly ObjectInfo[]): Corner[] {
  const [left, front, bottom] = target.boundsMin;
  const [right, back] = target.boundsMax;
  const reach = reachOf(target);
  return objects.flatMap((object): Corner[] => {
    if (object.id === target.id || !object.visible) return [];
    const x = (object.boundsMin[0] + object.boundsMax[0]) / 2;
    const y = (object.boundsMin[1] + object.boundsMax[1]) / 2;
    const isBelow = x >= left && x <= right && y >= front && y <= back;
    if (!isBelow || Math.abs(object.boundsMax[2] - bottom) > reach) return [];
    return [[x > (left + right) / 2, y > (front + back) / 2]];
  });
}

export const sceneChecks = {
  /** How many whole objects are selected. */
  'scene.selection': defineCheck('nothing', ['count'], ({ now }) => ({
    count: now.objects.filter(({ selected }) => selected).length,
  })),
  /** How many steps can be undone and redone. */
  'history.steps': defineCheck('nothing', ['done', 'undone'], ({ now }) => now.history),
  'object.exists': defineCheck('target', ['exists'], ({ target }) => ({ exists: target !== null })),
  'object.selected': defineCheck(
    'target',
    ['selected'],
    ofTarget(({ selected }) => ({ selected })),
  ),
  /** Real size in metres. `flatness` is the height as a share of the longer side. */
  'object.size': defineCheck(
    'target',
    ['x', 'y', 'z', 'longest', 'flatness'],
    ofTarget(({ size: [x, y, z] }) => ({
      ...{ x, y, z, longest: Math.max(x, y, z), flatness: z / Math.max(x, y, 1e-9) },
    })),
  ),
  /** In metres. `moved`: how far it has gone since the step began. */
  'object.place': defineCheck(
    'target',
    ['x', 'y', 'bottom', 'top', 'moved'],
    ofTarget((target, { before }) => {
      const [x, y] = target.transform.position;
      const old = before.objects.find(({ id }) => id === target.id) ?? target;
      const moved = distance(target.transform.position, old.transform.position);
      return { x, y, bottom: target.boundsMin[2], top: target.boundsMax[2], moved };
    }),
  ),
  /** How far it has been turned since the step began, in radians, around whichever axis. */
  'object.turn': defineCheck(
    'target',
    ['angle'],
    ofTarget(({ id, transform }, { before }) => {
      const old = before.objects.find((object) => object.id === id)?.transform ?? transform;
      const same = transform.rotation.reduce(
        (sum, part, i) => sum + part * (old.rotation[i] ?? 0),
        0,
      );
      return { angle: 2 * Math.acos(Math.min(Math.abs(same), 1)) };
    }),
  ),
  /** Room between the top of `other` and the bottom of `target`; negative if they overlap. */
  'object.gap': defineCheck('targetAndOther', ['gap'], ({ target, other }) =>
    target && other ? { gap: target.boundsMin[2] - other.boundsMax[2] } : null,
  ),
  /**
   * What is below an object and touches it, in how many of its four corners, and in how many of
   * them it stands on the ground.
   */
  'object.support': defineCheck(
    'target',
    ['count', 'corners', 'grounded'],
    ofTarget((target, { now }) => {
      const standing = now.objects.filter(({ boundsMin }) => boundsMin[2] <= reachOf(target));
      const cornersOf = (carriers: Corner[]) => new Set(carriers.map(String)).size;
      const carriers = carriersOf(target, now.objects);
      return {
        ...{ count: carriers.length, corners: cornersOf(carriers) },
        grounded: cornersOf(carriersOf(target, standing)),
      };
    }),
  ),
} satisfies Record<string, Check>;
