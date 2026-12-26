/** Effects: steps on top of an object that can be changed and removed at any time. */
import { Layers } from 'lucide-react';
import type { Modifier, ObjectInfo } from '../../session';
import * as icons from '../icons';
import {
  firstCircle,
  firstNear,
  firstRounding,
  firstRow,
  firstThickness,
  longestEnd,
} from '../scene/effectFields';
import { useUi } from '../state/store';
import { defineTool } from './editTools';
import type { ToolDefinition } from './registry';
import { refusePictures, selectedIds } from './selected';
import { openMenuOf } from './toolMenu';

function effectTool(
  id: string,
  icon: ToolDefinition['icon'],
  /** With its first values, which may depend on the size of the object. */
  modifier: Modifier | ((object: ObjectInfo) => Modifier),
  /** `notice` says what to do now, for effects that may seem to have done nothing. */
  { notice, level = 'basic' }: { notice?: 'mirrorAdded'; level?: ToolDefinition['level'] } = {},
): ToolDefinition {
  return defineTool(
    {
      ...{ id, icon, command: 'modifier.add', shortcut: null },
      ...{ group: 'effect', level, mode: 'object' },
    },
    (session) => {
      const chosen = session.objects().filter(({ selected, image }) => selected && !image);
      const first = typeof modifier === 'function' ? chosen.map(modifier)[0] : modifier;
      if (!first) return;
      const objects = selectedIds(session);
      session.execute({ name: 'modifier.add', params: { objects, modifier: first } });
      if (notice) useUi.getState().notify({ kind: notice });
    },
  );
}

const volume = ({ size: [x, y, z] }: ObjectInfo) => x * y * z;

/**
 * Of two selected objects the larger one gets the effect and the other one becomes its partner:
 * most often something small is cut out of something large. Then only the first one is selected,
 * because it has the settings.
 */
const combineEffect: ToolDefinition = defineTool(
  {
    ...{ id: 'combineEffect', icon: icons.CombineIcon, command: 'modifier.add', shortcut: null },
    ...{ group: 'effect', level: 'advanced', mode: 'object' },
  },
  (session) => {
    const chosen = session.objects().filter(({ selected, image }) => selected && !image);
    const [first, second, ...others] = chosen;
    if (!first) return;
    if (!second || others.length > 0) {
      const objects = chosen.map(({ id }) => id);
      const modifier: Modifier = { kind: 'combine', how: 'cut' };
      session.execute({ name: 'modifier.add', params: { objects, modifier } });
      return;
    }
    const [large, small] = volume(second) > volume(first) ? [second, first] : [first, second];
    const objects = [large.id];
    const modifier: Modifier = { kind: 'combine', with: small.id, how: 'cut' };
    session.execute({ name: 'selection.set', params: { objects } });
    session.execute({ name: 'modifier.add', params: { objects, modifier } });
  },
);

export const effectTools: readonly ToolDefinition[] = [
  defineTool(
    {
      ...{ id: 'addEffect', icon: Layers, command: 'modifier.add', shortcut: { code: 'F6' } },
      ...{ group: 'effects', menu: 'effect', level: 'basic', mode: 'object' },
    },
    (session) => {
      refusePictures(session);
      openMenuOf('addEffect');
    },
  ),
  // In the middle of a shape that is the same on both sides nothing is seen of it.
  effectTool('mirrorEffect', icons.MirrorIcon, { kind: 'mirror' }, { notice: 'mirrorAdded' }),
  effectTool('repeatEffect', icons.RowIcon, firstRow),
  effectTool('repeatAroundEffect', icons.CircleOfCopiesIcon, firstCircle),
  effectTool('smoothSurfaceEffect', icons.SmoothSurfaceIcon, { kind: 'smoothSurface' }),
  effectTool('thickenEffect', icons.ThickenIcon, firstThickness),
  effectTool('roundEdgesEffect', icons.BevelIcon, firstRounding),
  effectTool('bendEffect', icons.BendIcon, (it) => ({ kind: 'bend', end: longestEnd(it) })),
  effectTool('twistEffect', icons.TwistIcon, (it) => ({ kind: 'twist', end: longestEnd(it) })),
  effectTool('taperEffect', icons.TaperIcon, (it) => ({ kind: 'taper', end: longestEnd(it) })),
  effectTool('simplifyEffect', icons.SimplifyIcon, { kind: 'simplify' }, { level: 'advanced' }),
  effectTool(
    'triangulateEffect',
    icons.TriangulateIcon,
    { kind: 'triangulate' },
    { level: 'advanced' },
  ),
  effectTool('mergeNearEffect', icons.MergeNearIcon, firstNear, { level: 'advanced' }),
  combineEffect,
];
