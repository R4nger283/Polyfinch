/**
 * Tools that select by a rule instead of by hand: what has some trait, what is like the selected
 * parts, the way between two, every n-th. Their numbers are changed afterwards, in "adjust last
 * action".
 */
import { Pentagon, Triangle } from 'lucide-react';
import { CoreError, type Command, type CoreSession, type ElementTrait } from '../../session';
import * as icons from '../icons';
import { useUi, type Finder } from '../state/store';
import { defineTool, partsTool } from './editTools';
import type { ToolDefinition } from './registry';
import type { Shortcut } from './shortcuts';

type Icon = ToolDefinition['icon'];
type Missing = 'edit.nothingFound' | 'edit.nothingChanges';

const inDegrees = (angles: readonly number[]) => angles.map((angle) => (angle * Math.PI) / 180);

/** False when the core finds nothing, which it says with one of these codes. */
function finds(session: CoreSession, command: Command, missing: readonly Missing[]): boolean {
  try {
    session.execute(command);
    return true;
  } catch (error) {
    if (error instanceof CoreError && missing.some((code) => code === error.code)) return false;
    throw error;
  }
}

/** Carries out the first of these commands that finds something. */
export function lookWider(session: CoreSession, tool: Finder, wider: readonly Command[]): void {
  const missing = ['edit.nothingFound', 'edit.nothingChanges'] as const;
  if (wider.some((command) => finds(session, command, missing))) return;
  useUi.getState().notify({ kind: 'foundNothing', tool, wider: [] });
}

/**
 * Finding nothing is no mistake, so it says what that means for the model. `wider` are the same
 * search with more and more room: without a result there is no last action to adjust.
 */
function finderTool(
  id: Finder,
  shortcut: Shortcut | null,
  icon: Icon,
  group: ToolDefinition['group'],
  command: Command,
  missing: Missing,
  wider: readonly Command[] = [],
): ToolDefinition {
  return defineTool(
    { id, command: command.name, icon, shortcut, group, level: 'advanced', mode: 'edit' },
    (session) => {
      if (finds(session, command, [missing])) return;
      useUi.getState().notify({ kind: 'foundNothing', tool: id, wider });
    },
  );
}

function traitTool(id: Finder, which: ElementTrait, icon: Icon, angles: readonly number[] = []) {
  const wider = inDegrees(angles).map((angle): Command => ({
    name: 'edit.selectTrait',
    params: { which, angle },
  }));
  const command: Command = { name: 'edit.selectTrait', params: { which } };
  return finderTool(id, null, icon, 'trait', command, 'edit.nothingFound', wider);
}

function similarTool(id: Finder, icon: Icon, command: Command, wider: readonly Command[] = []) {
  return finderTool(id, null, icon, 'similar', command, 'edit.nothingChanges', wider);
}

/** What it does has to be chosen first, from the tools of another group. */
function menuTool(
  id: string,
  shortcut: Shortcut,
  icon: Icon,
  command: Command['name'],
  menu: ToolDefinition['group'],
): ToolDefinition {
  const group = 'selecting';
  return defineTool(
    { id, command, icon, shortcut, group, menu, level: 'advanced', mode: 'edit' },
    () => {
      useUi.getState().showPanel('properties');
      // A window that it was chosen in gives the focus back first, which would close the menu.
      requestAnimationFrame(() => {
        useUi.getState().openToolMenu(id);
      });
    },
  );
}

const ctrlShift = (code: string): Shortcut => ({ code, ctrl: true, shift: true });

export const finderTools: readonly ToolDefinition[] = [
  menuTool('selectTrait', ctrlShift('KeyL'), icons.SelectTraitIcon, 'edit.selectTrait', 'trait'),
  menuTool(
    'selectSimilar',
    ctrlShift('KeyF'),
    icons.SelectSimilarIcon,
    'edit.selectSimilar',
    'similar',
  ),
  partsTool(
    'selectPath',
    ctrlShift('KeyK'),
    icons.SelectPathIcon,
    { name: 'edit.selectPath', params: {} },
    'selecting',
    'advanced',
  ),
  finderTool(
    'selectEvery',
    ctrlShift('KeyE'),
    icons.SelectEveryIcon,
    'selecting',
    { name: 'edit.selectEvery', params: { step: 2 } },
    'edit.nothingChanges',
  ),

  traitTool('findOpenEdges', 'openEdges', icons.OpenEdgesIcon),
  traitTool('findCrowdedEdges', 'crowdedEdges', icons.CrowdedEdgesIcon),
  traitTool('findInterior', 'interiorFaces', icons.InteriorFacesIcon),
  traitTool('findLoose', 'loose', icons.LoosePartsIcon),
  traitTool('findManySided', 'manySided', Pentagon),
  traitTool('findTriangles', 'triangles', Triangle),
  traitTool('findSharp', 'sharpEdges', icons.SharpEdgesIcon, [15, 5, 1]),

  similarTool(
    'similarSize',
    icons.SameSizeIcon,
    { name: 'edit.selectSimilar', params: { by: 'size' } },
    [0.05, 0.1, 0.25, 0.5, 1].map((difference) => ({
      ...{ name: 'edit.selectSimilar', params: { by: 'size', difference } },
    })),
  ),
  similarTool(
    'similarDirection',
    icons.SameDirectionIcon,
    { name: 'edit.selectSimilar', params: { by: 'direction' } },
    inDegrees([5, 15, 30, 45, 90]).map((angle) => ({
      ...{ name: 'edit.selectSimilar', params: { by: 'direction', angle } },
    })),
  ),
  similarTool('similarCount', icons.SameCountIcon, {
    ...{ name: 'edit.selectSimilar', params: { by: 'count' } },
  }),
];
