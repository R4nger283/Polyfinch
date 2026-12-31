import type { Command, Footing, Outline, OutlineBody, Soft } from '../../session';
import { roundLength } from '../../viewport';
import type { TextKey } from '../i18n';
import {
  count,
  degrees,
  factor,
  lengthIn,
  percent,
  pickLengthUnit,
  plain,
  type LengthUnit,
  type Quantity,
} from '../i18n/numbers';
import type { Level, Settings } from '../state/settings';
import { countedFields } from '../tools/newShapes';

/** One number of the last command that can still be changed. */
export interface AdjustableValue {
  /** Unique within the command; also the end of its `data-tutorial-id`. */
  id: string;
  label: TextKey;
  /** Added to the label, e.g. X. */
  axis?: 'X' | 'Y' | 'Z';
  value: number;
  quantity: Quantity;
  /** The number says nothing by itself, only that another one gives another result. */
  isChance?: boolean;
  /** The same command with another number. */
  with(value: number): Command;
}

/** One of a few ways to do it. */
export interface AdjustableChoice<Result = Command> {
  /** Like the one of a number. */
  id: string;
  label: TextKey;
  value: string;
  choices: readonly { value: string; text: TextKey }[];
  with(value: string): Result;
}

type Vector = [number, number, number];
const axes = ['X', 'Y', 'Z'] as const;
export const worldAxes = ['x', 'y', 'z'] as const;

const shapeLabels: Partial<Record<string, TextKey>> = {
  size: 'field.size',
  radius: 'field.radius',
  height: 'field.height',
  tubeRadius: 'field.tubeRadius',
  segments: 'field.segments',
  rings: 'field.rings',
  tubeSegments: 'field.tubeSegments',
  subdivisions: 'field.subdivisions',
  innerRadius: 'field.innerRadius',
  points: 'field.tips',
  toothSize: 'field.toothSize',
  teeth: 'field.teeth',
  holeRadius: 'field.holeRadius',
  length: 'field.screwLength',
  screwRadius: 'field.screwRadius',
  pitch: 'field.pitch',
  gap: 'field.screwGap',
};
/** So much smaller than the shape itself that they are read in a unit of their own. */
const detailFields: ReadonlySet<string> = new Set(['toothSize', 'pitch', 'gap']);

/** What the core takes for `mesh.joinTriangles` when nothing is said: 40 degrees. */
const USUAL_FLAW = (40 * Math.PI) / 180;
/** Of a number that must not be negative, so that the core can say between what it has to be. */
const whole = (value: number) => Math.min(Math.max(value, 0), 2 ** 32 - 1);

/**
 * Empty for commands that have nothing to adjust, such as deleting. `unitAtZero` is for lengths that
 * are all 0 and do not say themselves in which unit they read naturally: metres, like the grid.
 */
export function adjustableValues(
  command: Command,
  { language, lengthUnit }: Pick<Settings, 'language' | 'lengthUnit'>,
  hasPicture = false,
  unitAtZero: LengthUnit = 'm',
): AdjustableValue[] {
  const perAxis = (
    label: TextKey,
    vector: Vector,
    quantity: Quantity,
    rebuild: (vector: Vector) => Command,
  ) =>
    axes.map((axis, index) => ({
      ...{ id: axis.toLowerCase(), label, axis, quantity },
      value: vector[index] ?? 0,
      with: (value: number) => {
        const next: Vector = [...vector];
        next[index] = value;
        return rebuild(next);
      },
    }));
  const metresLike = (values: readonly number[], canBeZero = true) => {
    const largest = Math.max(...values.map(Math.abs));
    const isOpen = largest === 0 && lengthUnit === 'auto';
    const unit = isOpen ? unitAtZero : pickLengthUnit(largest, lengthUnit);
    return lengthIn(unit, language, canBeZero);
  };

  /** How far something is turned on the surface on which it stands. */
  const turnOn = (on: Footing, build: (on: Footing) => Command): AdjustableValue => ({
    ...{ id: 'turn', label: 'field.angle', quantity: degrees(language) },
    value: ((on.turn ?? 0) * 180) / Math.PI,
    with: (value) => build({ ...on, turn: (value * Math.PI) / 180 }),
  });

  const softReach = (command: Command): AdjustableValue[] => {
    const soft = softOf(command);
    if (!soft) return [];
    return [
      {
        ...{ id: 'reach', label: 'field.reach', value: soft.radius },
        quantity: metresLike([soft.radius]),
        with: (radius) => withSoft(command, { ...soft, radius }),
      },
    ];
  };

  switch (command.name) {
    case 'object.add': {
      const { params } = command;
      const entries = Object.entries(params.shape).flatMap(([key, value]) =>
        typeof value === 'number' ? [[key, value] as const] : [],
      );
      const lengths = entries.flatMap(([key, value]) => (countedFields.has(key) ? [] : [value]));
      const measures = entries.flatMap(([id, value]) => {
        const label = shapeLabels[id];
        if (!label) return [];
        const withMeasure = (next: number) => ({ ...params.shape, [id]: next });
        return {
          ...{ id, label, value },
          quantity: countedFields.has(id)
            ? count(language)
            : // Without a hole its radius is 0; nothing else can be.
              metresLike(detailFields.has(id) ? [value] : lengths, id === 'holeRadius'),
          with: (next: number) => ({
            ...command,
            params: { ...params, shape: withMeasure(next) },
          }),
        };
      });
      const { on } = params;
      if (!on) return measures;
      const turn = turnOn(on, (next) => ({ ...command, params: { ...params, on: next } }));
      return [...measures, turn];
    }
    case 'object.placeOn': {
      const { params } = command;
      const { depth = 0 } = params;
      return [
        turnOn(params.on, (on) => ({ ...command, params: { ...params, on } })),
        {
          ...{ id: 'depth', label: 'field.sunk', value: depth },
          // From 0 on in centimetres: nobody sinks a shelf into a wall by whole metres.
          quantity: metresLike([depth === 0 ? 0.01 : depth]),
          with: (next) => ({ ...command, params: { ...params, depth: next } }),
        },
      ];
    }
    case 'outline.add': {
      const { body } = command.params.outline;
      if (body.kind === 'thick') {
        const { height } = body;
        return [
          {
            ...{ id: 'thickness', label: 'field.thickness', value: height },
            quantity: metresLike([height], false),
            with: (next) => withBody(command, { ...body, height: next }),
          },
        ];
      }
      const { segments, wall } = body;
      const values: AdjustableValue[] = [
        {
          ...{ id: 'segments', label: 'field.segments', value: segments },
          quantity: count(language),
          with: (next) => withBody(command, { ...body, segments: next }),
        },
      ];
      if (wall === undefined) return values;
      return [
        ...values,
        {
          ...{ id: 'wall', label: 'field.wallThickness', value: wall },
          quantity: metresLike([wall], false),
          with: (next) => withBody(command, { ...body, wall: next }),
        },
      ];
    }
    case 'object.move':
    case 'object.duplicate': {
      const { offset } = command.params;
      return perAxis(
        'field.offset',
        offset,
        metresLike(offset),
        // Written twice because TypeScript cannot keep name and parameters together here.
        (next) =>
          command.name === 'object.move'
            ? { ...command, params: { ...command.params, offset: next } }
            : { ...command, params: { ...command.params, offset: next } },
      );
    }
    case 'object.rotate':
    case 'mesh.rotate':
      return [
        ...softReach(command),
        {
          ...{ id: 'angle', label: 'field.angle' as const, quantity: degrees(language) },
          value: (command.params.angle * 180) / Math.PI,
          with(value) {
            const angle = (value * Math.PI) / 180;
            return command.name === 'object.rotate'
              ? { ...command, params: { ...command.params, angle } }
              : { ...command, params: { ...command.params, angle } };
          },
        },
      ];
    case 'image.setLook': {
      const { params } = command;
      if (params.opacity === undefined) return [];
      return [
        {
          ...{ id: 'opacity', label: 'field.opacity', value: params.opacity },
          quantity: percent(language),
          with: (opacity) => ({ ...command, params: { ...params, opacity } }),
        },
      ];
    }
    case 'object.resize':
      if (hasPicture) {
        const { params } = command;
        return [
          {
            ...{ id: 'factor', label: 'field.factor', value: params.factor[0] },
            quantity: factor(language),
            with: (all) => ({ ...command, params: { ...params, factor: [all, all, all] } }),
          },
        ];
      }
      return perAxis('field.factor', command.params.factor, factor(language), (next) => ({
        ...command,
        params: { ...command.params, factor: next },
      }));
    case 'object.resizeWhole': {
      const { params } = command;
      return [
        {
          ...{ id: 'factor', label: 'field.factor', value: params.factor },
          quantity: factor(language),
          with: (next) => ({ ...command, params: { ...params, factor: next } }),
        },
      ];
    }
    case 'mesh.move': {
      const { params } = command;
      const { offset } = params;
      const values = perAxis('field.offset', offset, metresLike(offset), (next) => ({
        ...command,
        params: { ...params, offset: next },
      }));
      return [...values, ...softReach(command)];
    }
    case 'mesh.rip': {
      const { offset } = command.params;
      return perAxis('field.offset', offset, metresLike(offset), (next) => ({
        ...command,
        params: { offset: next },
      }));
    }
    case 'mesh.resize': {
      const { params } = command;
      const values = perAxis('field.factor', params.factor, factor(language), (next) => ({
        ...command,
        params: { ...params, factor: next },
      }));
      return [...values, ...softReach(command)];
    }
    case 'mesh.transformPlaces': {
      const { params } = command;
      const { offset = [0, 0], angle = 0, factor: size = [1, 1] } = params;
      const across = (id: 'offset' | 'factor', pair: [number, number], quantity: Quantity) =>
        ([0, 1] as const).map((index) => ({
          ...{ id: `${id}.${index === 0 ? 'x' : 'y'}`, label: `field.${id}` as const, quantity },
          axis: axes[index],
          value: pair[index],
          with: (value: number): Command => {
            const next: [number, number] = [...pair];
            next[index] = value;
            return { ...command, params: { ...params, [id]: next } };
          },
        }));
      return [
        ...across('offset', offset, plain(language)),
        {
          ...{ id: 'angle', label: 'field.angle', quantity: degrees(language) },
          value: (angle * 180) / Math.PI,
          with: (value) => ({
            ...command,
            params: { ...params, angle: (value * Math.PI) / 180 },
          }),
        },
        ...across('factor', size, factor(language)),
      ];
    }
    case 'mesh.extrude': {
      const { params } = command;
      return [
        {
          ...{ id: 'distance', label: 'field.distance', value: params.distance },
          quantity: metresLike([params.distance]),
          with: (distance) => ({ ...command, params: { ...params, distance } }),
        },
      ];
    }
    case 'mesh.inflate': {
      const { params } = command;
      return [
        {
          ...{ id: 'distance', label: 'field.distance', value: params.distance },
          quantity: metresLike([params.distance]),
          with: (distance) => ({ ...command, params: { ...params, distance } }),
        },
        ...softReach(command),
      ];
    }
    case 'mesh.relax': {
      const { params } = command;
      return [
        {
          ...{ id: 'strength', label: 'field.strength', value: params.strength },
          quantity: percent(language),
          with: (strength) => ({ ...command, params: { ...params, strength } }),
        },
        {
          ...{ id: 'repeats', label: 'field.repeats', value: params.repeats ?? 1 },
          quantity: count(language),
          with: (next) => ({ ...command, params: { ...params, repeats: whole(next) } }),
        },
        ...softReach(command),
      ];
    }
    case 'mesh.toSphere': {
      const { params } = command;
      return [
        {
          ...{ id: 'share', label: 'field.roundness', value: params.share },
          quantity: percent(language),
          with: (share) => ({ ...command, params: { ...params, share } }),
        },
        ...softReach(command),
      ];
    }
    case 'mesh.scatter': {
      const { params } = command;
      return [
        {
          ...{ id: 'distance', label: 'field.distance', value: params.distance },
          quantity: metresLike([params.distance]),
          with: (distance) => ({ ...command, params: { ...params, distance } }),
        },
        {
          ...{ id: 'seed', label: 'field.seed', value: params.seed ?? 0, isChance: true },
          quantity: count(language),
          with: (next) => ({ ...command, params: { ...params, seed: whole(next) } }),
        },
        ...softReach(command),
      ];
    }
    case 'mesh.triangulate': {
      const { params } = command;
      const { way, height = 0 } = params;
      if (way !== 'center') return [];
      return [
        {
          ...{ id: 'height', label: 'field.raise', value: height },
          // From flat on in centimetres: a tip of whole metres would be of no use.
          quantity: metresLike([height === 0 ? 0.01 : height]),
          with: (next) => ({ ...command, params: { ...params, height: next } }),
        },
      ];
    }
    case 'mesh.joinTriangles': {
      const { params } = command;
      const { bend = USUAL_FLAW, slant = USUAL_FLAW } = params;
      return [
        {
          ...{ id: 'bend', label: 'field.bend', quantity: degrees(language) },
          value: (bend * 180) / Math.PI,
          with: (value) => ({ ...command, params: { ...params, bend: (value * Math.PI) / 180 } }),
        },
        {
          ...{ id: 'slant', label: 'field.slant', quantity: degrees(language) },
          value: (slant * 180) / Math.PI,
          with: (value) => ({ ...command, params: { ...params, slant: (value * Math.PI) / 180 } }),
        },
      ];
    }
    case 'mesh.spin': {
      const { params } = command;
      const { angle = 2 * Math.PI, steps = 32, pivot, rise = 0 } = params;
      const quantity = metresLike([rise, ...(pivot ?? [])]);
      return [
        {
          ...{ id: 'angle', label: 'field.angle', quantity: degrees(language) },
          value: (angle * 180) / Math.PI,
          with: (value) => ({ ...command, params: { ...params, angle: (value * Math.PI) / 180 } }),
        },
        {
          ...{ id: 'steps', label: 'field.segments', value: steps, quantity: count(language) },
          with: (next) => ({ ...command, params: { ...params, steps: next } }),
        },
        {
          ...{ id: 'rise', label: 'field.rise', value: rise, quantity },
          with: (next) => ({ ...command, params: { ...params, rise: next } }),
        },
        ...(pivot
          ? perAxis('field.center', pivot, quantity, (next) => ({
              ...command,
              params: { ...params, pivot: next },
            }))
          : []),
      ];
    }
    case 'mesh.shear': {
      const { params } = command;
      const { pivot, up = 'z' } = params;
      const index = worldAxes.indexOf(up);
      return [
        {
          ...{ id: 'angle', label: 'field.angle', quantity: degrees(language) },
          value: (params.angle * 180) / Math.PI,
          with: (value) => ({ ...command, params: { ...params, angle: (value * Math.PI) / 180 } }),
        },
        // Where it lies along the other two axes makes no difference.
        ...perAxis('field.fixedAt', pivot, metresLike(pivot), (next) => ({
          ...command,
          params: { ...params, pivot: next },
        })).slice(index, index + 1),
        ...softReach(command),
      ];
    }
    case 'mesh.inset': {
      const { params } = command;
      const { thickness, depth = 0 } = params;
      const quantity = metresLike([thickness, depth]);
      return [
        {
          ...{ id: 'thickness', label: 'field.frame', value: thickness, quantity },
          with: (next) => ({ ...command, params: { ...params, thickness: next } }),
        },
        {
          ...{ id: 'depth', label: 'field.raise', value: depth, quantity },
          with: (next) => ({ ...command, params: { ...params, depth: next } }),
        },
      ];
    }
    case 'mesh.bevel': {
      const { params } = command;
      const { width, segments } = params;
      return [
        {
          ...{ id: 'width', label: 'field.width', value: width, quantity: metresLike([width]) },
          with: (next) => ({ ...command, params: { ...params, width: next } }),
        },
        {
          ...{ id: 'steps', label: 'field.steps', value: segments, quantity: count(language) },
          with: (next) => ({ ...command, params: { ...params, segments: next } }),
        },
      ];
    }
    case 'mesh.cutLoop': {
      const { params } = command;
      return [
        {
          ...{ id: 'cuts', label: 'field.cuts', value: params.cuts, quantity: count(language) },
          with: (cuts) => ({ ...command, params: { ...params, cuts } }),
        },
        {
          ...{ id: 'slide', label: 'field.slide', value: params.slide ?? 0 },
          quantity: percent(language),
          with: (slide) => ({ ...command, params: { ...params, slide } }),
        },
      ];
    }
    case 'mesh.slide':
      return [
        {
          ...{ id: 'slide', label: 'field.slide', value: command.params.amount },
          quantity: percent(language),
          with: (amount) => ({ ...command, params: { amount } }),
        },
      ];
    case 'mesh.slidePoints': {
      const { params } = command;
      return [
        {
          ...{ id: 'slide', label: 'field.slide', value: params.amount },
          quantity: percent(language),
          with: (amount) => ({ ...command, params: { ...params, amount } }),
        },
      ];
    }
    case 'mesh.bridge': {
      const { params } = command;
      const { cuts = 0, twist = 0 } = params;
      return [
        {
          ...{ id: 'cuts', label: 'field.cuts', value: cuts, quantity: count(language) },
          with: (next) => ({ ...command, params: { ...params, cuts: next } }),
        },
        {
          ...{ id: 'twist', label: 'field.twist', value: twist, quantity: count(language) },
          with: (next) => ({ ...command, params: { ...params, twist: next } }),
        },
      ];
    }
    case 'mesh.mergeNear': {
      const { distance } = command.params;
      return [
        {
          ...{ id: 'distance', label: 'field.near', value: distance },
          quantity: metresLike([distance]),
          with: (next) => ({ ...command, params: { distance: next } }),
        },
      ];
    }
    case 'mesh.closeHoles':
      return [
        {
          ...{ id: 'mostEdges', label: 'field.mostEdges', value: command.params.mostEdges ?? 0 },
          quantity: count(language),
          with: (mostEdges) => ({ ...command, params: { mostEdges } }),
        },
      ];
    case 'mesh.dissolveFlat':
      return [
        {
          ...{ id: 'angle', label: 'field.bend', quantity: degrees(language) },
          value: (command.params.angle * 180) / Math.PI,
          with: (value) => ({ ...command, params: { angle: (value * Math.PI) / 180 } }),
        },
      ];
    case 'edit.selectTrait': {
      const { params } = command;
      if (params.which !== 'sharpEdges') return [];
      return [
        {
          ...{ id: 'angle', label: 'field.leastBend', quantity: degrees(language, 5) },
          value: ((params.angle ?? 0) * 180) / Math.PI,
          with: (value) => ({ ...command, params: { ...params, angle: (value * Math.PI) / 180 } }),
        },
      ];
    }
    case 'edit.selectSimilar': {
      const { params } = command;
      if (params.by === 'size') {
        return [
          {
            ...{ id: 'difference', label: 'field.tolerance', value: params.difference ?? 0 },
            quantity: percent(language),
            with: (difference) => ({ ...command, params: { ...params, difference } }),
          },
        ];
      }
      if (params.by === 'count') return [];
      return [
        {
          ...{ id: 'angle', label: 'field.tolerance', quantity: degrees(language, 5) },
          value: ((params.angle ?? 0) * 180) / Math.PI,
          with: (value) => ({ ...command, params: { ...params, angle: (value * Math.PI) / 180 } }),
        },
      ];
    }
    case 'edit.selectEvery': {
      const { step, first = 0 } = command.params;
      return [
        {
          ...{ id: 'step', label: 'field.oneIn', value: step, quantity: count(language) },
          // There are only as many places to begin at.
          with: (next) => ({
            ...command,
            params: { step: next, first: Math.max(Math.min(first, next - 1), 0) },
          }),
        },
        {
          ...{ id: 'first', label: 'field.passOver', value: first, quantity: count(language) },
          // After the last place comes the first one again.
          with: (next) => ({ ...command, params: { step, first: ((next % step) + step) % step } }),
        },
      ];
    }
    case 'object.refine': {
      const { params } = command;
      return [
        {
          ...{ id: 'spacing', label: 'field.spacing', value: params.spacing },
          quantity: metresLike([params.spacing], false),
          with: (spacing) => ({ ...command, params: { ...params, spacing } }),
        },
      ];
    }
    case 'object.smoothByAngle': {
      const { params } = command;
      return [
        {
          ...{ id: 'angle', label: 'field.smoothUpTo', quantity: degrees(language) },
          value: (params.angle * 180) / Math.PI,
          with: (value) => ({ ...command, params: { ...params, angle: (value * Math.PI) / 180 } }),
        },
      ];
    }
    case 'mesh.subdivide':
      return [
        {
          ...{ id: 'cuts', label: 'field.cuts', value: command.params.cuts },
          quantity: count(language),
          with: (cuts) => ({ ...command, params: { cuts } }),
        },
      ];
    case 'mesh.unsubdivide':
      return [
        {
          ...{ id: 'cuts', label: 'field.cuts', value: command.params.cuts },
          quantity: count(language),
          with: (cuts) => ({ ...command, params: { cuts } }),
        },
      ];
    default:
      return [];
  }
}

type OutlineCommand = Extract<Command, { name: 'outline.add' }>;

const withBody = (command: OutlineCommand, body: OutlineBody): Command => ({
  ...command,
  params: { ...command.params, outline: { ...command.params.outline, body } },
});

/** Of something hollow that was drawn: thick enough to stand and to be printed. */
function usualWall({ corners }: Outline): number {
  const heights = corners.map(([, y]) => y);
  const height = Math.max(...heights) - Math.min(...heights);
  return roundLength(Math.max(height, ...corners.map(([x]) => x)) / 20);
}

const softNames = [
  ...(['mesh.move', 'mesh.rotate', 'mesh.resize', 'mesh.shear'] as const),
  ...(['mesh.inflate', 'mesh.relax', 'mesh.toSphere', 'mesh.scatter'] as const),
];
type SoftCommand = Extract<Command, { name: (typeof softNames)[number] }>;

const canBeSoft = (command: Command): command is SoftCommand =>
  softNames.some((name) => name === command.name);
const softOf = (command: Command) => (canBeSoft(command) ? (command.params.soft ?? null) : null);

const withSoft = (command: Command, soft: Soft) =>
  ({ ...command, params: { ...command.params, soft } }) as Command;

const insides = ['solid', 'hollow'] as const;
const falloffs = ['smooth', 'round', 'linear', 'sharp'] as const;
const extrudeWays = ['together', 'evenThickness', 'each'] as const;
const mergePlaces = ['center', 'eachPiece'] as const;
const triangleWays = ['corners', 'center'] as const;
export const yesNo = ['no', 'yes'] as const;
const cutParts = ['front', 'back', 'both'] as const;
const sidesOfBox = ['bottom', 'top', 'front', 'back', 'left', 'right'] as const;
/** The side where the axis points comes first. */
const sidesAlong = {
  x: ['right', 'left'],
  y: ['back', 'front'],
  z: ['top', 'bottom'],
} as const;
const traits = [
  ...(['openEdges', 'crowdedEdges', 'interiorFaces', 'loose'] as const),
  ...(['manySided', 'triangles', 'sharpEdges'] as const),
] as const;
const likeness = ['size', 'direction', 'count'] as const;
const places = ['pivot', 'middle', 'origins'] as const;
const fixable = [
  ['position', 'object.position'],
  ['rotation', 'object.rotation'],
  ['scale', 'field.scale'],
] as const;

/**
 * `faces` is how many are selected now; with one of them most choices make no difference. What
 * the tools offer only in Advanced mode can be changed only there, too.
 */
export function adjustableChoices(
  command: Command,
  faces: number,
  level: Level = 'basic',
): AdjustableChoice[] {
  const soft = softOf(command);
  if (soft) {
    const { falloff = 'smooth', connected = false } = soft;
    return [
      ...rimChoice(command),
      ...leanChoices(command),
      choice('falloff', 'field.falloff', falloffs, falloff, (next) =>
        withSoft(command, { ...soft, falloff: next }),
      ),
      choice('connected', 'field.connected', yesNo, connected ? 'yes' : 'no', (next) =>
        withSoft(command, { ...soft, connected: next === 'yes' }),
      ),
    ];
  }
  switch (command.name) {
    case 'outline.add': {
      const { outline } = command.params;
      const { body } = outline;
      if (body.kind === 'thick') return [];
      const { wall, ...solid } = body;
      return [
        choice('inside', 'field.inside', insides, wall === undefined ? 'solid' : 'hollow', (next) =>
          withBody(command, next === 'solid' ? solid : { ...solid, wall: usualWall(outline) }),
        ),
      ];
    }
    case 'object.rotate':
    case 'object.resize':
      return level === 'advanced' ? frameChoices(command) : [];
    case 'object.placeOn': {
      const { params } = command;
      const { side } = params;
      if (side === undefined) return [];
      return [
        choice('base', 'field.base', sidesOfBox, side, (next) => ({
          ...command,
          params: { ...params, side: next },
        })),
      ];
    }
    case 'object.applyTransform':
      return fixable.map(([part, label]) =>
        choice(part, label, yesNo, command.params[part] ? 'yes' : 'no', (next) => ({
          ...command,
          params: { ...command.params, [part]: next === 'yes' },
        })),
      );
    case 'mesh.extrude':
      if (faces < 2) return [];
      return [
        choice('way', 'field.way', extrudeWays, command.params.way ?? 'together', (way) => ({
          ...command,
          params: { ...command.params, way },
        })),
      ];
    case 'mesh.inset':
      if (faces < 2) return [];
      return [
        choice('each', 'field.each', yesNo, command.params.each ? 'yes' : 'no', (each) => ({
          ...command,
          params: { ...command.params, each: each === 'yes' },
        })),
      ];
    case 'mesh.relax':
      return rimChoice(command);
    case 'mesh.triangulate':
      return [
        choice(
          'triangles',
          'field.triangles',
          triangleWays,
          command.params.way ?? 'corners',
          (way) => ({ ...command, params: { ...command.params, way } }),
        ),
      ];
    case 'mesh.bisect': {
      const { params } = command;
      const { keep = 'both', close } = params;
      // A line across some faces only: without a part of them there would be a hole.
      if (close === undefined) return [];
      const parts = choice('part', 'field.part', cutParts, keep, (next) => ({
        ...command,
        params: { ...params, keep: next },
      }));
      // Nothing is open between two sides that both stay.
      if (keep === 'both') return [parts];
      return [
        parts,
        choice('close', 'field.close', yesNo, close ? 'yes' : 'no', (next) => ({
          ...command,
          params: { ...params, close: next === 'yes' },
        })),
      ];
    }
    case 'mesh.symmetrize': {
      const { params } = command;
      return sideChoices(params, (sides) => ({ ...command, params: { ...params, ...sides } }));
    }
    case 'mesh.spin': {
      const { axis = [0, 0, 1] } = command.params;
      // For a tilted face it lies between these.
      const main = worldAxes.find((_, index) =>
        axis.every((it, at) => (at === index ? it > 0 : it === 0)),
      );
      if (!main) return [];
      return [
        choice('axis', 'field.axis', worldAxes, main, (next) => ({
          ...command,
          params: {
            ...command.params,
            axis: worldAxes.map((it) => (it === next ? 1 : 0)) as Vector,
          },
        })),
      ];
    }
    case 'mesh.shear':
      return leanChoices(command);
    case 'mesh.merge':
      return [
        choice('at', 'field.mergeAt', mergePlaces, command.params.at ?? 'center', (at) => ({
          ...command,
          params: { at },
        })),
      ];
    case 'mesh.fill':
      return [
        choice('grid', 'field.grid', yesNo, command.params.grid ? 'yes' : 'no', (grid) => ({
          ...command,
          params: { grid: grid === 'yes' },
        })),
      ];
    case 'edit.selectTrait':
      return [
        choice('which', 'field.which', traits, command.params.which, (which) => ({
          ...command,
          params: { ...command.params, which },
        })),
      ];
    case 'edit.selectSimilar':
      return [
        choice('by', 'field.alikeBy', likeness, command.params.by, (by) => ({
          ...command,
          params: { ...command.params, by },
        })),
      ];
    default:
      return [];
  }
}

function rimChoice(command: Command): AdjustableChoice[] {
  if (command.name !== 'mesh.relax') return [];
  return [
    choice('rim', 'field.rim', yesNo, command.params.rim ? 'yes' : 'no', (rim) => ({
      ...command,
      params: { ...command.params, rim: rim === 'yes' },
    })),
  ];
}

/** Choosing one direction for both changes them over. */
function leanChoices(command: Command): AdjustableChoice[] {
  if (command.name !== 'mesh.shear') return [];
  const { params } = command;
  const { along = 'x', up = 'z' } = params;
  return [
    choice('along', 'field.along', worldAxes, along, (next) => ({
      ...command,
      params: { ...params, along: next, up: next === up ? along : up },
    })),
    choice('up', 'field.up', worldAxes, up, (next) => ({
      ...command,
      params: { ...params, up: next, along: next === along ? up : along },
    })),
  ];
}

/** Around what and along which axes objects were turned or stretched. */
function frameChoices(
  command: Extract<Command, { name: 'object.rotate' | 'object.resize' }>,
): AdjustableChoice[] {
  const { around = 'pivot', axes, axesOf, ...rest } = command.params;
  const isRotation = command.name === 'object.rotate';
  // The one that was meant, otherwise the first one of several.
  const one = axesOf ?? (rest.objects.length > 1 ? rest.objects[0] : undefined);
  const usual = isRotation ? 'world' : 'own';
  const build = (change: Partial<typeof command.params>) =>
    ({
      name: command.name,
      params: { ...rest, around, ...change },
    }) as Command;
  const chosenAxes = { axes, axesOf };
  return [
    choice('around', isRotation ? 'frame.rotate' : 'frame.resize', places, around, (next) =>
      build({ ...chosenAxes, around: next }),
    ),
    choice(
      'axes',
      'frame.axes',
      one === undefined ? (['world', 'own'] as const) : (['world', 'own', 'one'] as const),
      axesOf === undefined ? (axes ?? usual) : 'one',
      (next) => build(next === 'one' ? { axesOf: one } : { axes: next }),
    ),
  ];
}

interface Sides {
  axis?: (typeof worldAxes)[number];
  keep?: 'positive' | 'negative';
}

/** Which two sides are made the same, and which one of them stays. */
export function sideChoices<Result>(
  { axis = 'x', keep = 'positive' }: Sides,
  build: (sides: Sides) => Result,
): AdjustableChoice<Result>[] {
  const [positive, negative] = sidesAlong[axis];
  return [
    choice('sides', 'field.sides', worldAxes, axis, (next) => build({ axis: next, keep })),
    choice(
      'side',
      'field.keptSide',
      [positive, negative],
      keep === 'positive' ? positive : negative,
      (side) => build({ axis, keep: side === positive ? 'positive' : 'negative' }),
    ),
  ];
}

export function choice<Value extends string, Result>(
  id: string,
  label: TextKey,
  values: readonly Value[],
  value: Value,
  build: (value: Value) => Result,
): AdjustableChoice<Result> {
  return {
    ...{ id, label, value },
    // Their texts are in `choice.<id>.<value>`; the test looks whether all of them exist.
    choices: values.map((it) => ({ value: it, text: `choice.${id}.${it}` as TextKey })),
    with(chosen) {
      return build(values.find((it) => it === chosen) ?? value);
    },
  };
}
