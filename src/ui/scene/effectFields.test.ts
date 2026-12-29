import { describe, expect, it } from 'vitest';
import type { Modifier, ModifierInfo } from '../../session';
import tr from '../i18n/locales/tr.json';
import {
  effectChoices,
  effectValues,
  firstCircle,
  firstNear,
  firstRounding,
  firstRow,
  firstThickness,
  longestEnd,
  rangeAround,
} from './effectFields';

const settings = { language: 'tr', lengthUnit: 'auto' } as const;
/** On a cube of 2 m. */
const on = (modifier: Modifier): ModifierInfo => ({
  modifier,
  enabled: true,
  problem: null,
  inputMin: [-1, -1, 0],
  inputMax: [1, 1, 2],
  inputTriangles: 12_000,
});

describe('rangeAround', () => {
  it('goes one width beyond both ends, in steps that end on round numbers', () => {
    expect(rangeAround(-1, 1, 0)).toEqual({ min: -3, max: 3, step: 0.05 });
    expect(rangeAround(0, 0.3, 0)).toEqual({ min: -0.3, max: 0.6, step: 0.005 });
    const { min, max, step } = rangeAround(-0.137, 0.451, 0);
    expect(step).toBe(0.01);
    expect(min).toBeLessThanOrEqual(-0.137 - 0.588);
    expect(max).toBeGreaterThanOrEqual(0.451 + 0.588);
    expect(Math.abs(min / step - Math.round(min / step))).toBeLessThan(1e-9);
  });

  it('reaches a value that was typed outside of it', () => {
    expect(rangeAround(-1, 1, 10).max).toBe(10);
    expect(rangeAround(-1, 1, -7.51).min).toBeCloseTo(-7.55);
  });

  it('has room even if the object is flat there', () => {
    expect(rangeAround(2, 2, 2, 4)).toEqual({ min: -2, max: 6, step: 0.1 });
  });
});

describe('effectValues', () => {
  it('shows the place of the mirror in real measures', () => {
    const [place] = effectValues(on({ kind: 'mirror', offset: 0.5 }), [2, 1, 1], settings);
    expect(place).toMatchObject({ id: 'place', value: 1, range: { min: -6, max: 6 } });
    expect(place?.quantity.unit).toBe('m');
    expect(place?.with(3)).toEqual({ kind: 'mirror', offset: 1.5 });
  });

  it('follows the axis of the mirror', () => {
    const [place] = effectValues(on({ kind: 'mirror', axis: 'z' }), [1, 1, 0.5], settings);
    expect(place).toMatchObject({ value: 0, range: { min: -1, max: 2 } });
    expect(place?.with(1)).toEqual({ kind: 'mirror', axis: 'z', offset: 2 });
  });
});

describe('walls', () => {
  const walls = (thickness: number, scale: [number, number, number] = [1, 1, 1]) =>
    effectValues(on({ kind: 'thicken', thickness }), scale, settings)[0];

  it('are as thick as they are seen, however the object is stretched', () => {
    const wall = walls(0.1, [10, 1, 0.1]);
    expect(wall).toMatchObject({ value: 0.1, range: { min: 0.0005, max: 0.1 } });
    expect(wall?.with(0.02)).toEqual({ kind: 'thicken', thickness: 0.02 });
    // 32 bits do not hold every number exactly.
    expect(walls(Math.fround(0.3))?.value).toBeCloseTo(0.3, 6);
  });

  it('are given in a unit that suits them', () => {
    expect(walls(0.1)?.quantity.unit).toBe('cm');
    expect(walls(0.001, [0.01, 0.01, 0.01])?.quantity.unit).toBe('mm');
  });

  it('begin with a round number that suits the object', () => {
    expect(firstThickness({ size: [1, 2, 1] })).toEqual({ kind: 'thicken', thickness: 0.05 });
    expect(firstThickness({ size: [0.08, 0.08, 0] })).toEqual({
      kind: 'thicken',
      thickness: 0.005,
    });
    expect(firstThickness({ size: [0, 0, 0] })).toEqual({ kind: 'thicken' });
  });
});

describe('round edges', () => {
  it('are as wide as they are seen, and show their angle in degrees', () => {
    const effect = { kind: 'roundEdges', width: 0.1, segments: 12 } as const;
    const values = effectValues(on(effect), [10, 1, 0.1], settings);
    expect(values.map(({ id, value }) => [id, value])).toEqual([
      ['width', 0.1],
      ['steps', 12],
      ['angle', 30],
    ]);
    const [width, steps, angle] = values;
    expect(width?.range?.max).toBe(0.1);
    expect(steps?.range?.max).toBe(12);
    expect(angle?.with(90)).toEqual({ ...effect, angle: Math.PI / 2 });
  });

  it('begin with a round number that suits the object', () => {
    expect(firstRounding({ size: [1, 2, 1] })).toEqual({ kind: 'roundEdges', width: 0.05 });
    expect(firstRounding({ size: [0, 0, 0] })).toEqual({ kind: 'roundEdges' });
  });
});

describe('bending, twisting and tapering', () => {
  const values = (modifier: Modifier) =>
    effectValues(on(modifier), [1, 1, 1], settings).map(({ id, value, range }) => [
      ...[id, value],
      ...[range?.min, range?.max],
    ]);

  it('show angles in degrees and sizes as parts', () => {
    expect(values({ kind: 'bend' })).toEqual([
      ['angle', 90, 0, 360],
      ['direction', 0, 0, 360],
      ['steps', 12, 1, 32],
    ]);
    expect(values({ kind: 'bend', angle: -1, direction: -Math.PI, steps: 40 })).toEqual([
      ['angle', -57.2958, -360, 360],
      ['direction', -180, -360, 360],
      ['steps', 40, 1, 40],
    ]);
    // More than one turn can be typed, and is on the slider then.
    expect(values({ kind: 'twist', angle: 4 * Math.PI })[0]).toEqual(['angle', 720, -360, 720]);
    expect(values({ kind: 'taper', size: 0.3 })).toEqual([['size', 0.3, 0, 2]]);
  });

  it('take a full turn back exactly', () => {
    const [angle] = effectValues(on({ kind: 'twist', end: 'left' }), [1, 1, 1], settings);
    expect(angle?.with(360)).toEqual({ kind: 'twist', end: 'left', angle: 2 * Math.PI });
  });

  it('begin at the end of the longest side', () => {
    expect(longestEnd({ size: [1, 1, 1] })).toBe('top');
    expect(longestEnd({ size: [1, 1, 0.9999999] })).toBe('top');
    expect(longestEnd({ size: [3, 1, 2] })).toBe('right');
    expect(longestEnd({ size: [1, 3, 2] })).toBe('back');
    expect(longestEnd({ size: [2, 2, 0] })).toBe('right');
  });
});

describe('fewer faces and points', () => {
  it('can be asked for as a number of triangles', () => {
    const values = (share: number, inputTriangles = 12_000) =>
      effectValues({ ...on({ kind: 'simplify', share }), inputTriangles }, [1, 1, 1], settings);
    const [, triangles] = values(0.25);
    expect(triangles).toMatchObject({ id: 'triangles', value: 3000, ready: [1000, 5000] });
    expect(triangles?.with(1500)).toEqual({ kind: 'simplify', share: 0.125 });
    expect(triangles?.with(50_000)).toEqual({ kind: 'simplify', share: 1 });
    // The core counts with 32 bits.
    const [, typed] = values(Math.fround(12_345 / 987_654), 987_654);
    expect(typed?.value).toBe(12_345);
    expect(values(0.5, 0)[1]).toMatchObject({ value: 0, ready: [] });
  });

  it('are set as a part of all, and as a distance as it is seen', () => {
    const [share] = effectValues(on({ kind: 'simplify' }), [1, 1, 1], settings);
    expect(share).toMatchObject({ value: 0.5, range: { min: 0, max: 1, step: 0.01 } });
    expect(share?.with(0.1)).toEqual({ kind: 'simplify', share: 0.1 });
    expect(effectValues(on({ kind: 'triangulate' }), [1, 1, 1], settings)).toEqual([]);
    const [near] = effectValues(on({ kind: 'mergeNear', distance: 0.02 }), [10, 1, 1], settings);
    expect(near?.value).toBe(0.02);
    expect(near?.with(0.1)).toEqual({ kind: 'mergeNear', distance: 0.1 });
    expect(firstNear({ size: [1, 2, 0] })).toEqual({ kind: 'mergeNear', distance: 0.001 });
    expect(firstNear({ size: [0, 0, 0] })).toEqual({ kind: 'mergeNear' });
  });
});

describe('copies', () => {
  const of = (modifier: Modifier, id: string) =>
    effectValues(on(modifier), [2, 1, 1], settings).find((it) => it.id === id);

  it('counts them in whole numbers', () => {
    const row = { kind: 'repeat', count: 40 } as const;
    expect(of(row, 'count')).toMatchObject({ value: 40, range: { min: 1, max: 40, step: 1 } });
    expect(of({ kind: 'repeat' }, 'count')).toMatchObject({ value: 3, range: { max: 24 } });
    expect(of(row, 'count')?.with(5)).toEqual({ kind: 'repeat', count: 5 });
  });

  it('measures the gap as it is seen, and changes one direction only', () => {
    const row = { kind: 'repeat', gap: [0.5, 0, 1] } as const satisfies Modifier;
    // The object is 4 m wide.
    expect(of({ ...row, gap: [0.5, 0, 1] }, 'gapX')).toMatchObject({
      ...{ axis: 'X', value: 1, range: { min: -4, max: 8 } },
    });
    expect(of(row, 'gapX')?.with(3)).toEqual({ kind: 'repeat', gap: [1.5, 0, 1] });
  });

  it('shows angles in degrees and the center beside the axis', () => {
    // As the core returns it: in 32 bits.
    const circle: Modifier = { kind: 'repeatAround', angle: Math.fround(2 * Math.PI) };
    const ids = effectValues(on(circle), [1, 1, 1], settings).map(({ id }) => id);
    expect(ids).toEqual(['count', 'angle', 'centerX', 'centerY', 'rise']);
    expect(of(circle, 'angle')?.value).toBe(360);
    expect(of(circle, 'angle')?.with(360)).toMatchObject({ angle: 2 * Math.PI });
    expect(of(circle, 'centerY')?.with(2)).toMatchObject({ center: [0, 2, 0] });
    const lying = effectValues(on({ ...circle, axis: 'x' }), [1, 1, 1], settings);
    expect(lying.map(({ id }) => id)).toContain('centerZ');
  });

  it('begins with something to be seen, whatever the size', () => {
    const transform = { scale: [2, 1, 1], position: [0, 0, 0], rotation: [0, 0, 0, 1] };
    const object = { size: [4, 6, 1], transform } as Parameters<typeof firstRow>[0];
    expect(firstRow(object)).toEqual({ kind: 'repeat', gap: [0.5, 0, 0] });
    expect(firstCircle(object)).toEqual({ kind: 'repeatAround', center: [-9, 0, 0] });
  });
});

describe('effectChoices', () => {
  it('has a text for everything that can be chosen', () => {
    const kinds = [
      ...(['mirror', 'repeat', 'repeatAround', 'smoothSurface'] as const),
      ...(['thicken', 'roundEdges', 'bend', 'twist', 'taper'] as const),
      ...(['simplify', 'triangulate', 'mergeNear', 'combine'] as const),
    ];
    for (const { choices, label } of kinds.flatMap((kind) => effectChoices({ kind }))) {
      for (const key of [label, ...choices.map(({ text }) => text)]) {
        const text = key.split('.').reduce<unknown>((at, part) => (at as never)[part], tr);
        expect(text, key).toBeTypeOf('string');
      }
    }
  });

  it('says where the copies stand', () => {
    const [beside, join] = effectChoices({ kind: 'repeat', gap: [0, 0, 1] });
    expect([beside?.value, join?.value]).toEqual(['right', 'yes']);
    expect(beside?.with('top')).toEqual({ kind: 'repeat', gap: [0, 0, 1], beside: 'top' });
    expect(join?.with('no')).toEqual({ kind: 'repeat', gap: [0, 0, 1], join: false });
  });

  it('names the sides after their direction', () => {
    const [sides, side] = effectChoices({ kind: 'mirror', axis: 'z', keep: 'negative', offset: 1 });
    expect([sides?.value, side?.value]).toEqual(['z', 'bottom']);
    const upper = { kind: 'mirror', axis: 'z', keep: 'positive', offset: 1 };
    expect(side?.with('top')).toEqual(upper);
    expect(sides?.with('x')).toEqual({ ...upper, axis: 'x', keep: 'negative' });
  });
});
