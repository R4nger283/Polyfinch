import { defineCheck, type Check } from './check.ts';

export const editChecks = {
  /** Whether the points, edges and faces of `target` are being changed, and what clicks select. */
  'edit.mode': defineCheck('target', ['editing', 'kind'], ({ now, target }) => {
    const edit = target && now.edit?.object === target.id ? now.edit : null;
    return { editing: edit !== null, kind: edit?.kind ?? null };
  }),
  /**
   * What is selected of `target` while it is being edited. `up`: 1 when it faces the sky, -1 when
   * it faces the ground. `height`: where its middle is between the bottom (0) and the top (1) of
   * the object. `share`: how wide it is compared with the object.
   */
  'edit.selection': defineCheck(
    'target',
    ['kind', 'count', 'up', 'height', 'share'],
    ({ now: { edit }, target }) => {
      if (!target || edit?.object !== target.id) return null;
      const { middle, boundsMin, boundsMax, direction, kind, selected } = edit;
      const base = { kind, count: selected };
      if (!middle || !boundsMin || !boundsMax) return { ...base, up: 0, height: 0, share: 0 };
      const [, , bottom] = target.boundsMin;
      const tall = Math.max(target.boundsMax[2] - bottom, 1e-9);
      const wide = Math.max(target.boundsMax[0] - target.boundsMin[0], 1e-9);
      return {
        ...base,
        up: direction?.[2] ?? 0,
        height: (middle[2] - bottom) / tall,
        share: (boundsMax[0] - boundsMin[0]) / wide,
      };
    },
  ),
} satisfies Record<string, Check>;
