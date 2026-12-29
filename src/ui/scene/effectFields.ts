/** What can be set about an effect, as the properties show it: in real measures. */
import type { Modifier, ModifierInfo, ObjectInfo } from '../../session';
import type { TextKey } from '../i18n';
import {
  count as counted,
  degrees,
  lengthIn,
  percent,
  pickLengthUnit,
  type Quantity,
} from '../i18n/numbers';
import type { Settings } from '../state/settings';
import { choice, sideChoices, worldAxes, yesNo, type AdjustableChoice } from './adjustable';

/** Where a slider begins and ends, and how far one step goes. */
export interface SliderRange {
  min: number;
  max: number;
  step: number;
}

export interface EffectValue {
  /** Unique within the effect; also the end of its `data-tutorial-id`. */
  id: string;
  label: TextKey;
  /** Added to the label. */
  axis?: 'X' | 'Y' | 'Z';
  value: number;
  quantity: Quantity;
  /** Without one there is only the field: another slider sets the same. */
  range?: SliderRange;
  /** Numbers to choose with one click. */
  ready?: readonly number[];
  /** The same effect with another number. */
  with(value: number): Modifier;
}

/** From a small part of a game up to what a slicer still opens quickly. */
const readyTriangles = [1_000, 5_000, 20_000, 100_000];

type Vector = readonly [number, number, number];
type Side = 0 | 1 | 2;
const axes = { x: 0, y: 1, z: 2 } as const;
const axisNames = ['X', 'Y', 'Z'] as const;
const allSides: readonly Side[] = [0, 1, 2];

/** 12 digits: 0.1 + 0.2 becomes 0.3 again, and no real difference gets lost. */
const clean = (value: number) => Number(value.toPrecision(12));

/** The next larger one of 1, 2, 5, 10, 20, 50… */
function roundStep(atLeast: number): number {
  const power = 10 ** Math.floor(Math.log10(atLeast));
  const digit = [1, 2, 5].find((it) => it * power >= atLeast * (1 - 1e-9)) ?? 10;
  return clean(digit * power);
}

/**
 * From one width before the object to one width behind it, in about 200 steps that end on round
 * numbers. A value that was typed and lies outside is still on the slider.
 */
export function rangeAround(low: number, high: number, value: number, otherwise = 1): SliderRange {
  const width = high > low ? high - low : otherwise;
  const step = roundStep((3 * width) / 200);
  return {
    min: clean(Math.floor(Math.min(low - width, value) / step + 1e-6) * step),
    max: clean(Math.ceil(Math.max(high + width, value) / step - 1e-6) * step),
    step,
  };
}

/** `scale` is that of the object: an effect counts in the measure from before it. */
export function effectValues(
  { modifier, inputMin, inputMax, inputTriangles }: ModifierInfo,
  scale: Vector,
  { language, lengthUnit }: Pick<Settings, 'language' | 'lengthUnit'>,
): EffectValue[] {
  const real = (value: number, side: Side) => value * scale[side];
  const width = (side: Side) => Math.abs(real(inputMax[side] - inputMin[side], side));
  const largest = Math.max(width(0), width(1), width(2)) || 1;
  const quantity = lengthIn(pickLengthUnit(largest, lengthUnit), language);

  /** Where something stands. From what the effect gets, not from what it makes: that grows while
   * the slider is dragged. */
  const place = (offset: number, side: Side, around = 0) => {
    const [low, high] = [real(inputMin[side], side), real(inputMax[side], side)];
    const value = real(offset, side);
    const range = rangeAround(low - around, high + around, value, largest);
    return { value, quantity, range };
  };
  /** How far something goes: from one width back to two widths on. */
  const way = (offset: number, side: Side) => {
    const value = real(offset, side);
    return { value, quantity, range: rangeAround(0, width(side) || largest, value) };
  };
  const copies = (value: number, build: (count: number) => Modifier): EffectValue => ({
    ...{ id: 'count', label: 'field.copies', value, quantity: counted(language) },
    range: { min: 1, max: Math.max(24, value), step: 1 },
    with: build,
  });

  const turn = (
    [id, label]: [id: string, label: TextKey],
    /** In radians; 32 bits do not hold a whole turn exactly. */
    angle: number,
    { min, max, step = 5 }: { min: number; max: number; step?: number },
    build: (angle: number) => Modifier,
  ): EffectValue => {
    const value = Number(((angle * 180) / Math.PI).toPrecision(6));
    return {
      ...{ id, label, value, quantity: degrees(language) },
      range: { min: Math.min(min, value), max: Math.max(max, value), step },
      with: (next) => build((next * Math.PI) / 180),
    };
  };
  const steps = (value: number, most: number, build: (steps: number) => Modifier): EffectValue => ({
    ...{ id: 'steps', label: 'field.steps', value, quantity: counted(language) },
    range: { min: 1, max: Math.max(most, value), step: 1 },
    with: build,
  });

  switch (modifier.kind) {
    case 'mirror': {
      const { axis = 'x', offset = 0 } = modifier;
      const at = axes[axis];
      return [
        {
          ...{ id: 'place', label: 'field.mirrorPlace', ...place(offset, at) },
          with: (next) => ({ ...modifier, offset: next / scale[at] }),
        },
      ];
    }
    case 'repeat': {
      const { count = 3, gap = [0, 0, 0] } = modifier;
      return [
        copies(count, (next) => ({ ...modifier, count: next })),
        ...allSides.map((side): EffectValue => ({
          ...{ id: `gap${axisNames[side]}`, label: 'field.gap', axis: axisNames[side] },
          ...way(gap[side], side),
          with: (next) => ({ ...modifier, gap: replaced(gap, side, next / scale[side]) }),
        })),
      ];
    }
    case 'repeatAround': {
      const { count = 6, axis = 'z', angle = 2 * Math.PI, center = [0, 0, 0], rise = 0 } = modifier;
      const along = axes[axis];
      return [
        copies(count, (next) => ({ ...modifier, count: next })),
        turn(['angle', 'field.angle'], angle, { min: angle < 0 ? -360 : 0, max: 360 }, (next) => ({
          ...modifier,
          angle: next,
        })),
        // Along the axis its place makes no difference.
        ...allSides
          .filter((side) => side !== along)
          .map((side): EffectValue => ({
            ...{ id: `center${axisNames[side]}`, label: 'field.center', axis: axisNames[side] },
            // Usually beside the object.
            ...place(center[side], side, largest),
            with: (next) => ({ ...modifier, center: replaced(center, side, next / scale[side]) }),
          })),
        {
          ...{ id: 'rise', label: 'field.riseOfEach', ...way(rise, along) },
          with: (next) => ({ ...modifier, rise: next / scale[along] }),
        },
      ];
    }
    case 'smoothSurface': {
      const { level = 2 } = modifier;
      return [
        {
          ...{ id: 'level', label: 'field.level', value: level, quantity: counted(language) },
          range: { min: 1, max: 4, step: 1 },
          with: (next) => ({ ...modifier, level: next }),
        },
      ];
    }
    case 'thicken': {
      const { thickness = 0.05 } = modifier;
      const thinnest = Math.min(...allSides.map(width).filter((it) => it > 0), largest);
      const step = roundStep(thinnest / 400);
      return [
        {
          // As it is seen, whatever the scale: walls do not grow with the object.
          ...{ id: 'thickness', label: 'field.thickness', value: clean(thickness) },
          // A wall is much thinner than the object, so its unit may be a smaller one.
          quantity: lengthIn(pickLengthUnit(thinnest / 10, lengthUnit), language),
          // Thicker ones would run through each other.
          range: { min: step, max: Math.max(roundStep(thinnest / 2), thickness), step },
          with: (next) => ({ ...modifier, thickness: next }),
        },
      ];
    }
    case 'roundEdges': {
      const { width: strip = 0.02, segments = 3, angle = Math.PI / 6 } = modifier;
      const thinnest = Math.min(...allSides.map(width).filter((it) => it > 0), largest);
      const step = roundStep(thinnest / 400);
      return [
        {
          ...{ id: 'width', label: 'field.width', value: clean(strip) },
          quantity: lengthIn(pickLengthUnit(thinnest / 10, lengthUnit), language),
          // Beyond half of the object nothing fits any more.
          range: { min: step, max: Math.max(roundStep(thinnest / 2), strip), step },
          with: (next) => ({ ...modifier, width: next }),
        },
        steps(segments, 8, (next) => ({ ...modifier, segments: next })),
        turn(['angle', 'field.leastBend'], angle, { min: 0, max: 180 }, (next) => ({
          ...modifier,
          angle: next,
        })),
      ];
    }
    case 'bend': {
      const { angle = Math.PI / 2, direction = 0, steps: count = 12 } = modifier;
      return [
        turn(['angle', 'field.angle'], angle, { min: angle < 0 ? -360 : 0, max: 360 }, (next) => ({
          ...modifier,
          angle: next,
        })),
        turn(
          ['direction', 'field.bendsTowards'],
          direction,
          { min: direction < 0 ? -360 : 0, max: 360, step: 15 },
          (next) => ({ ...modifier, direction: next }),
        ),
        steps(count, 32, (next) => ({ ...modifier, steps: next })),
      ];
    }
    case 'twist': {
      const { angle = Math.PI / 2, steps: count = 12 } = modifier;
      return [
        turn(['angle', 'field.angle'], angle, { min: -360, max: 360 }, (next) => ({
          ...modifier,
          angle: next,
        })),
        steps(count, 32, (next) => ({ ...modifier, steps: next })),
      ];
    }
    case 'taper': {
      const { size = 0.5 } = modifier;
      const value = clean(Number(size.toPrecision(6)));
      return [
        {
          ...{ id: 'size', label: 'field.endSize', value, quantity: percent(language) },
          range: { min: 0, max: Math.max(2, value), step: 0.05 },
          with: (next) => ({ ...modifier, size: next }),
        },
      ];
    }
    case 'simplify': {
      const value = clean(Number((modifier.share ?? 0.5).toPrecision(6)));
      return [
        {
          ...{ id: 'share', label: 'field.share', value, quantity: percent(language) },
          range: { min: 0, max: 1, step: 0.01 },
          with: (next) => ({ ...modifier, share: next }),
        },
        {
          ...{ id: 'triangles', label: 'field.triangleCount' },
          value: Math.round(inputTriangles * (modifier.share ?? 0.5)),
          quantity: counted(language),
          ready: readyTriangles.filter((it) => it < inputTriangles),
          // More than there are is simply all of them.
          with: (next) => ({
            ...modifier,
            share: inputTriangles > 0 ? Math.min(next / inputTriangles, 1) : 1,
          }),
        },
      ];
    }
    case 'triangulate':
    case 'combine':
      return [];
    case 'mergeNear': {
      const { distance = 0.001 } = modifier;
      const thinnest = Math.min(...allSides.map(width).filter((it) => it > 0), largest);
      const step = roundStep(thinnest / 2000);
      return [
        {
          ...{ id: 'distance', label: 'field.near', value: clean(distance) },
          quantity: lengthIn(pickLengthUnit(thinnest / 100, lengthUnit), language),
          range: { min: step, max: Math.max(roundStep(thinnest / 10), distance), step },
          with: (next) => ({ ...modifier, distance: next }),
        },
      ];
    }
  }
}

function replaced(vector: Vector, side: Side, value: number): [number, number, number] {
  const next: [number, number, number] = [...vector];
  next[side] = value;
  return next;
}

const combinings = ['cut', 'join', 'overlap'] as const;
const wallSides = ['inside', 'outside', 'both'] as const;
const ends = ['top', 'bottom', 'left', 'right', 'front', 'back'] as const;
const besides = ['right', 'left', 'back', 'front', 'top', 'bottom', 'nothing'] as const;

export function effectChoices(modifier: Modifier): AdjustableChoice<Modifier>[] {
  if (modifier.kind === 'mirror') {
    return sideChoices(modifier, (sides) => ({ ...modifier, ...sides }));
  }
  if (modifier.kind === 'thicken') {
    const { side = 'inside' } = modifier;
    return [choice('wall', 'field.wall', wallSides, side, (next) => ({ ...modifier, side: next }))];
  }
  if (modifier.kind === 'bend' || modifier.kind === 'twist' || modifier.kind === 'taper') {
    const { end = 'top' } = modifier;
    return [choice('end', 'field.end', ends, end, (next) => ({ ...modifier, end: next }))];
  }
  if (modifier.kind === 'combine') {
    const { how = 'cut' } = modifier;
    return [choice('how', 'field.how', combinings, how, (next) => ({ ...modifier, how: next }))];
  }
  if (modifier.kind !== 'repeat' && modifier.kind !== 'repeatAround') return [];
  const { join = true } = modifier;
  const joined = choice('join', 'field.join', yesNo, join ? 'yes' : 'no', (next): Modifier => ({
    ...modifier,
    join: next === 'yes',
  }));
  if (modifier.kind === 'repeat') {
    const { beside = 'right' } = modifier;
    return [
      choice('beside', 'field.beside', besides, beside, (next) => ({ ...modifier, beside: next })),
      joined,
    ];
  }
  const { axis = 'z' } = modifier;
  return [
    choice('axis', 'field.axis', worldAxes, axis, (next) => ({ ...modifier, axis: next })),
    joined,
  ];
}

type Sized = Pick<ObjectInfo, 'size' | 'transform'>;
/** Two digits are enough for a beginning that the user goes on from. */
const about = (value: number) => Number(value.toPrecision(2));

/** With gaps between them; otherwise the copies of a cube look like one long box. */
export function firstRow({ size, transform }: Sized): Modifier {
  const width = size[0] / Math.abs(transform.scale[0]);
  return { kind: 'repeat', gap: [about(width / 4), 0, 0] };
}

/** Thin enough for a cup, and thick enough to be seen. */
export function firstThickness({ size }: Pick<ObjectInfo, 'size'>): Modifier {
  const thinnest = Math.min(...size.filter((it) => it > 0));
  if (!Number.isFinite(thinnest)) return { kind: 'thicken' };
  return { kind: 'thicken', thickness: roundStep(thinnest / 25) };
}

export function firstRounding({ size }: Pick<ObjectInfo, 'size'>): Modifier {
  const thinnest = Math.min(...size.filter((it) => it > 0));
  if (!Number.isFinite(thinnest)) return { kind: 'roundEdges' };
  return { kind: 'roundEdges', width: roundStep(thinnest / 25) };
}

/** Far less than anybody would see. */
export function firstNear({ size }: Pick<ObjectInfo, 'size'>): Modifier {
  const thinnest = Math.min(...size.filter((it) => it > 0));
  if (!Number.isFinite(thinnest)) return { kind: 'mergeNear' };
  return { kind: 'mergeNear', distance: roundStep(thinnest / 1000) };
}

/** The longer it is, the better it bends. Standing objects bend at the top. */
export function longestEnd({
  size: [x, y, z],
}: Pick<ObjectInfo, 'size'>): 'top' | 'right' | 'back' {
  const most = Math.max(x, y, z) * (1 - 1e-6);
  if (z >= most) return 'top';
  return x >= most ? 'right' : 'back';
}

/** Around a centre beside the object: around its own one nothing would be seen of a ball. */
export function firstCircle({ size, transform }: Sized): Modifier {
  const [x, y] = [0, 1].map((side) => size[side as Side] / Math.abs(transform.scale[side as Side]));
  return { kind: 'repeatAround', center: [-about(1.5 * Math.max(x ?? 1, y ?? 1)), 0, 0] };
}
