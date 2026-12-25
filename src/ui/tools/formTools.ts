/**
 * Tools of the Advanced mode for the selected parts: a new form, faces made of triangles, and
 * faces that come loose. Each one begins with a value that can be seen on this object; the rest is
 * set in "Adjust last action".
 */
import { CoreError, type Command, type CoreSession, type Soft } from '../../session';
import * as icons from '../icons';
import { softSelection } from '../state/settings';
import { useUi } from '../state/store';
import { defineTool } from './editTools';
import type { ToolDefinition } from './registry';
import type { Shortcut } from './shortcuts';

function formTool(
  id: string,
  shortcut: Shortcut,
  icon: ToolDefinition['icon'],
  command: Command['name'],
  build: (session: CoreSession) => Command,
  group: ToolDefinition['group'] = 'form',
): ToolDefinition {
  return defineTool(
    { id, command, icon, shortcut, group, level: 'advanced', mode: 'edit' },
    (session) => {
      session.execute(build(session));
    },
  );
}

/** A part of the longest side of the edited object, as a round number of metres. */
function fitting(session: CoreSession, share: number): number {
  const edited = session.editInfo()?.object;
  const object = session.objects().find(({ id }) => id === edited);
  // A single point has no size.
  const longest = Math.max(0, ...(object?.size ?? [])) || 1;
  return Number((longest * share).toPrecision(1));
}

/** What moving the parts would take along as well. */
function chosenSoft(): { soft?: Soft } {
  const soft = softSelection(useUi.getState().settings);
  return soft ? { soft } : {};
}

/** Small enough to be read and typed again. */
const SEEDS = 1000;

/** By chance, but never the same one twice in a row. */
export function anySeed(last = 0): number {
  return (last + 1 + Math.floor(Math.random() * (SEEDS - 1))) % SEEDS;
}

const toSphere = formTool(
  'toSphere',
  { code: 'KeyO', ctrl: true, shift: true },
  icons.ToSphereIcon,
  'mesh.toSphere',
  () => ({ name: 'mesh.toSphere', params: { share: 1, ...chosenSoft() } }),
);

export const formTools: readonly ToolDefinition[] = [
  formTool(
    'inflate',
    { code: 'KeyE', shift: true },
    icons.InflateIcon,
    'mesh.inflate',
    (session) => ({
      name: 'mesh.inflate',
      params: { distance: fitting(session, 1 / 20), ...chosenSoft() },
    }),
  ),
  formTool('relax', { code: 'KeyW', shift: true }, icons.RelaxIcon, 'mesh.relax', () => ({
    name: 'mesh.relax',
    params: { strength: 0.5, repeats: 1, ...chosenSoft() },
  })),
  {
    ...toSphere,
    run(context) {
      try {
        toSphere.run(context);
      } catch (error) {
        // The corners of a cube are as far from its middle as those of a ball. "Nothing changes"
        // would not tell anybody what is missing.
        if (error instanceof CoreError && error.code === 'edit.nothingChanges') {
          throw new CoreError('edit.alreadyRound', 'error.edit.alreadyRound');
        }
        throw error;
      }
    },
  },
  formTool(
    'scatter',
    { code: 'KeyH', ctrl: true, shift: true },
    icons.ScatterIcon,
    'mesh.scatter',
    // Another seed every time: with the same one, all points would go on in the same direction.
    (session) => ({
      name: 'mesh.scatter',
      params: { distance: fitting(session, 1 / 50), seed: anySeed(), ...chosenSoft() },
    }),
  ),
  formTool(
    'triangulate',
    { code: 'KeyT', shift: true },
    icons.TriangulateIcon,
    'mesh.triangulate',
    () => ({ name: 'mesh.triangulate', params: {} }),
  ),
  formTool(
    'joinTriangles',
    { code: 'KeyQ', shift: true },
    icons.JoinTrianglesIcon,
    'mesh.joinTriangles',
    () => ({ name: 'mesh.joinTriangles', params: {} }),
  ),
  // Beside "Separate", which makes an object of its own out of the same faces.
  formTool(
    'split',
    { code: 'KeyV', ctrl: true, shift: true },
    icons.SplitIcon,
    'mesh.split',
    () => ({ name: 'mesh.split', params: {} }),
    'surface',
  ),
];
