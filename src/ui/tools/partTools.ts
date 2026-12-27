import { Star } from 'lucide-react';
import type { CoreSession, ObjectId, Shape } from '../../session';
import type { Viewport } from '../../viewport';
import { GearIcon, NutIcon, ScrewIcon } from '../icons';
import { addNew, resized, scaleForNew } from './newShapes';
import type { ToolContext, ToolDefinition } from './registry';
import { selectedIds } from './selected';

type Screw = Extract<Shape, { kind: 'screw' }>;
interface AddedScrew {
  shape: Screw;
  object: ObjectId | undefined;
}

const usualScrew: Screw = { kind: 'screw', radius: 0.2, length: 0.75, pitch: 0.1 };
/** Between two parts from a 3D printer that shall move: less, and they stick together. */
const PRINTED_GAP = 0.0003;

/** The screws of this model in the order in which they were added, without those taken back. */
const screws: AddedScrew[] = [];

/** Their numbers may be changed after they were added, and a nut is asked for after that. */
export function watchScrews(session: CoreSession): void {
  session.subscribe(({ kind, command }) => {
    if (kind === 'reset') screws.length = 0;
    // On its way from its button it is not there yet.
    if (kind === 'preview' || command?.name !== 'object.add') return;
    const { shape } = command.params;
    if (shape.kind !== 'screw') return;
    if (kind === 'undo' || kind === 'adjust') screws.pop();
    if (kind !== 'undo') screws.push({ shape, object: selectedIds(session)[0] });
  });
}

/** One that goes onto this screw. */
export function nutFor({ radius, pitch }: Screw): Shape {
  const height = Math.max(1.5 * radius, 3 * pitch);
  const gap = Math.min(Math.max(PRINTED_GAP, 0.03 * radius), 0.12 * pitch);
  return resized({ kind: 'nut', screwRadius: radius, height, pitch, gap }, 1);
}

/** As large as it stands there now. Once it is stretched to one side no nut fits any more. */
function lastScrew(session: CoreSession): Screw | null {
  const last = screws.at(-1);
  if (!last) return null;
  const { shape, object } = last;
  const [x, y, z] = session.objects().find(({ id }) => id === object)?.transform.scale ?? [1, 1, 1];
  return x === y && y === z ? (resized(shape, x) as Screw) : shape;
}

const usual =
  (shape: Shape) =>
  ({ viewport }: { viewport: Pick<Viewport, 'getCamera'> }) =>
    resized(shape, scaleForNew(viewport));

function partTool(
  name: string,
  digit: number,
  icon: ToolDefinition['icon'],
  shape: (context: ToolContext) => Shape,
): ToolDefinition {
  return {
    id: `add${name}`,
    command: 'object.add',
    icon,
    shortcut: { code: `Digit${String(digit)}`, ctrl: true },
    i18nKey: `tool.add${name}`,
    tutorialId: `tool.add${name}`,
    level: 'basic',
    group: 'moreShapes',
    mode: 'object',
    shape,
    run(context) {
      addNew(context, shape(context));
    },
  };
}

/** Ready-made parts with numbers of their own. They are needed less often than a cube. */
export const partTools: readonly ToolDefinition[] = [
  partTool(
    'Star',
    1,
    Star,
    usual({ kind: 'star', radius: 0.5, innerRadius: 0.2, height: 0.2, points: 5 }),
  ),
  partTool(
    'Gear',
    2,
    GearIcon,
    usual({ kind: 'gear', toothSize: 0.06, teeth: 16, height: 0.2, holeRadius: 0.1 }),
  ),
  partTool('Screw', 3, ScrewIcon, usual(usualScrew)),
  partTool('Nut', 4, NutIcon, (context) =>
    nutFor(lastScrew(context.session) ?? (usual(usualScrew)(context) as Screw)),
  ),
];
