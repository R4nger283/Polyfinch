import type { EditInfo, ObjectInfo } from '../../session';
import { defineCheck, distance, type Check } from './check.ts';

/** Along one axis: where the middle of the selection is in the object, and how large it is. */
function along(axis: 0 | 1 | 2, target: ObjectInfo, edit: EditInfo) {
  const { middle, boundsMin, boundsMax } = edit;
  if (!middle || !boundsMin || !boundsMax) return { at: 0, share: 0 };
  const low = target.boundsMin[axis];
  const whole = Math.max(target.boundsMax[axis] - low, 1e-9);
  return { at: (middle[axis] - low) / whole, share: (boundsMax[axis] - boundsMin[axis]) / whole };
}

/** From one corner of the selection to the opposite one, in metres. */
const extentOf = ({ boundsMin, boundsMax }: EditInfo) =>
  boundsMin && boundsMax ? distance(boundsMin, boundsMax) : 0;

export const editChecks = {
  /** Whether the points, edges and faces of `target` are being changed, and what clicks select. */
  'edit.mode': defineCheck('target', ['editing', 'kind'], ({ now, target }) => {
    const edit = target && now.edit?.object === target.id ? now.edit : null;
    return { editing: edit !== null, kind: edit?.kind ?? null };
  }),
  /** How many parts `target` has while it is being edited, without what its effects add. */
  'edit.parts': defineCheck(
    'target',
    ['points', 'edges', 'faces', 'openEdges'],
    ({ now: { edit }, target }) => {
      if (!target || edit?.object !== target.id) return null;
      const { points, edges, faces, openEdges } = edit;
      return { points, edges, faces, openEdges };
    },
  ),
  /**
   * What is selected of `target` while it is being edited. `right`, `back` and `up`: 1 when it
   * faces that way, -1 when it faces the other one. `fromLeft`, `fromFront` and `height`: where its
   * middle is in the object, from 0 to 1. `share`, `shareDepth`, `shareHeight`: how large it is
   * compared with the object, along X, Y and Z. `grown` and `moved` compare it with what was
   * selected when the step began: how many times as large it is, and how many metres away.
   */
  'edit.selection': defineCheck(
    'target',
    [
      ...(['kind', 'count', 'right', 'back', 'up', 'fromLeft', 'fromFront', 'height'] as const),
      ...(['share', 'shareDepth', 'shareHeight', 'grown', 'moved'] as const),
    ],
    ({ now: { edit }, before, target }) => {
      if (!target || edit?.object !== target.id) return null;
      const [right, back, up] = edit.direction ?? [0, 0, 0];
      const [x, y, z] = [along(0, target, edit), along(1, target, edit), along(2, target, edit)];
      const old = before.edit?.object === target.id ? before.edit : null;
      const oldExtent = old ? extentOf(old) : 0;
      return {
        ...{ kind: edit.kind, count: edit.selected, right, back, up },
        ...{ fromLeft: x.at, fromFront: y.at, height: z.at },
        ...{ share: x.share, shareDepth: y.share, shareHeight: z.share },
        grown: oldExtent > 0 ? extentOf(edit) / oldExtent : 1,
        moved: old?.middle && edit.middle ? distance(old.middle, edit.middle) : 0,
      };
    },
  ),
} satisfies Record<string, Check>;
