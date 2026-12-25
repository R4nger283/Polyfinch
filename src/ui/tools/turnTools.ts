/**
 * Tools of the Advanced mode that turn and tilt the selected parts. They begin with what is wanted
 * most often; the rest is set in "Adjust last action".
 */
import { CoreError, type Command, type CoreSession, type EditInfo } from '../../session';
import * as icons from '../icons';
import { softSelection } from '../state/settings';
import { useUi } from '../state/store';
import { defineTool } from './editTools';
import type { ToolDefinition } from './registry';

type Vector = [number, number, number];
type Spin = Extract<Command, { name: 'mesh.spin' }>;

const editedObject = (session: CoreSession, edited: EditInfo) =>
  session.objects().find(({ id }) => id === edited.object);

/** All the way around the upright axis through the origin of the object. */
function fullTurn(session: CoreSession, edited: EditInfo): Spin {
  const pivot = editedObject(session, edited)?.transform.position ?? [0, 0, 0];
  const params = { angle: 2 * Math.PI, steps: 32, axis: [0, 0, 1] as Vector, pivot, rise: 0 };
  return { name: 'mesh.spin', params };
}

/**
 * For what lies across that axis, such as the top of a cube, and would only turn within itself: a
 * quarter turn around its own side, outwards, like the bend of a pipe.
 */
function bend({ boundsMax, middle, direction }: EditInfo): Spin | null {
  if (!boundsMax || !middle) return null;
  const normal: Vector = direction ?? [0, 0, 1];
  const [x, y, z] = normal.map(Math.abs) as Vector;
  const front = z >= Math.max(x, y) ? 2 : x > y ? 0 : 1;
  // Beside it on the right, or behind it if it looks to a side.
  const side = front === 0 ? 1 : 0;
  // The hinge lies in the plane of the face, however it is tilted, and none of it reaches beyond.
  const pivot: Vector = [...middle];
  const way = boundsMax[side] - middle[side];
  pivot[side] += way;
  pivot[front] -= (way * normal[side]) / normal[front];
  const [nx, ny, nz] = normal;
  const hinge: Vector = side === 0 ? [0, nz, -ny] : [-nz, 0, nx];
  // Upright, to the right or to the back, so that "Adjust last action" can name it.
  const sign = Math.sign(hinge[3 - front - side] ?? 1);
  const axis = hinge.map((it) => (Math.abs(it) < 1e-6 ? 0 : it * sign)) as Vector;
  return {
    name: 'mesh.spin',
    params: { angle: (sign * Math.PI) / 2, steps: 8, axis, pivot, rise: 0 },
  };
}

/**
 * Whether the upright axis runs through a body to which the selected faces belong. A ring would then
 * pass through it. A sheet that is selected as a whole is the cut through a ring instead.
 */
function isAroundAxis(session: CoreSession, edited: EditInfo): boolean {
  const object = editedObject(session, edited);
  if (!object || edited.selectedFaces === 0 || edited.selectedFaces === edited.faces) return false;
  const { boundsMin: low, boundsMax: high, transform } = object;
  const [x, y] = transform.position;
  return low[0] < x && x < high[0] && low[1] < y && y < high[1];
}

/** Tries one after the other, as long as the selection would only turn within itself. */
function spin(session: CoreSession, edited: EditInfo) {
  const [full, bent] = [fullTurn(session, edited), bend(edited)];
  const [first, second] = bent && isAroundAxis(session, edited) ? [bent, full] : [full, bent];
  try {
    session.execute(first);
  } catch (error) {
    if (!(error instanceof CoreError && second)) throw error;
    // The mouth of a pipe lies on both sides as well; a line alone is the outline of a vase.
    const isMouth = error.code === 'edit.acrossAxis' && edited.faces > 0;
    if (error.code !== 'edit.cannotSpin' && !isMouth) throw error;
    session.execute(second);
  }
}

export const turnTools: readonly ToolDefinition[] = [
  defineTool(
    {
      ...{ id: 'spin', command: 'mesh.spin', icon: icons.SpinIcon, group: 'form' },
      ...{ shortcut: { code: 'KeyG', shift: true }, level: 'advanced', mode: 'edit' },
    },
    (session) => {
      const edited = session.editInfo();
      if (!edited) throw new CoreError('edit.notEditing', 'error.edit.notEditing');
      spin(session, edited);
    },
  ),
  defineTool(
    {
      ...{ id: 'shear', command: 'mesh.shear', icon: icons.ShearIcon, group: 'form' },
      ...{ shortcut: { code: 'Digit0', ctrl: true, shift: true } },
      ...{ level: 'advanced', mode: 'edit' },
    },
    (session) => {
      const edited = session.editInfo();
      if (!edited) throw new CoreError('edit.notEditing', 'error.edit.notEditing');
      const { boundsMin, boundsMax } = edited;
      const base = editedObject(session, edited)?.boundsMin ?? [0, 0, 0];
      // The lowest part stays where it is. Something flat has none; then it is that of the object.
      const pivot = base.map((lowest, axis) => {
        const [min, max] = [boundsMin?.[axis], boundsMax?.[axis]];
        return min !== undefined && max !== undefined && max - min > 1e-5 ? min : lowest;
      }) as Vector;
      // A sheet on the ground cannot lean upwards: there it is what lies farther back that moves.
      const isOnGround = !!boundsMax && boundsMax[2] - pivot[2] <= 1e-5;
      const soft = softSelection(useUi.getState().settings);
      session.execute({
        name: 'mesh.shear',
        params: {
          ...{ along: 'x', up: isOnGround ? 'y' : 'z', angle: Math.PI / 12, pivot },
          ...(soft ? { soft } : {}),
        },
      });
    },
  ),
];
