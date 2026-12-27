import { describe, expect, it } from 'vitest';
import type { Command } from '../../session';
import en from '../i18n/locales/en.json';
import tr from '../i18n/locales/tr.json';
import { adjustableChoices, adjustableValues } from './adjustable';

const cylinder: Command = {
  name: 'object.add',
  params: {
    shape: { kind: 'cylinder', radius: 0.5, height: 1, segments: 32 },
    position: [1, 2, 3],
  },
};
/** One half of a cup, 40 cm wide and 60 cm high. */
const cup = (wall?: number): Command => ({
  name: 'outline.add',
  params: {
    outline: {
      ...{ corners: [0, 1, 2, 3].map((at) => [at % 3 ? 0.2 : 0, at < 2 ? 0.1 : 0.7]) },
      body: { kind: 'turned', segments: 32, ...(wall !== undefined && { wall }) },
    },
    position: [1, 2, 3],
  },
});
/** A shelf on a wall that faces the viewer. */
const shelf = (depth?: number): Command => ({
  name: 'object.placeOn',
  params: {
    ...{ objects: [1], at: [0, -1, 2], side: 'back' },
    on: { facing: [0, -1, 0], along: [1, 0, 0] },
    ...(depth !== undefined && { depth }),
  },
});
const settings = { language: 'tr', lengthUnit: 'auto' } as const;
const ids = (command: Command) => adjustableValues(command, settings).map(({ id }) => id);

describe('values of the last command that can be changed', () => {
  it('are the measures of a new shape, all lengths in one unit', () => {
    const values = adjustableValues(cylinder, settings);
    expect(values.map(({ id, quantity, value }) => `${id} ${quantity.format(value)}`)).toEqual([
      'radius 0,5',
      'height 1',
      'segments 32',
    ]);
    expect(values[1]?.with(2)).toEqual({
      name: 'object.add',
      params: { ...cylinder.params, shape: { ...cylinder.params.shape, height: 2 } },
    });
  });

  it('use the unit that the user has chosen', () => {
    const [radius] = adjustableValues(cylinder, { language: 'tr', lengthUnit: 'mm' });
    expect(radius?.quantity.format(radius.value)).toBe('500');
    expect(radius?.quantity.unit).toBe('mm');
  });

  it('are how something is turned on a face, and how deep it goes into it', () => {
    const [turn, depth, ...others] = adjustableValues(shelf(), settings);
    expect(others).toEqual([]);
    expect(`${turn?.quantity.format(turn.value) ?? ''} ${depth?.quantity.unit ?? ''}`).toBe('0 cm');
    expect(turn?.with(90)).toMatchObject({
      params: { on: { facing: [0, -1, 0], along: [1, 0, 0], turn: Math.PI / 2 }, side: 'back' },
    });
    expect(depth?.with(0.02)).toEqual(shelf(0.02));
    const [side] = adjustableChoices(shelf(0.02), 0);
    expect(side?.value).toBe('back');
    expect(side?.with('left')).toMatchObject({ params: { side: 'left', depth: 0.02 } });
  });

  it('are the measures of a shape on a face as well, and keep it there', () => {
    const on = { facing: [1, 0, 0] as [number, number, number] };
    const onFace = { ...cylinder, params: { ...cylinder.params, on } } as Command;
    expect(ids(onFace)).toEqual(['radius', 'height', 'segments', 'turn']);
    const height = adjustableValues(onFace, settings).find(({ id }) => id === 'height');
    expect(height?.with(2)).toMatchObject({ params: { shape: { height: 2 }, on } });
  });

  it('are the thickness of what was drawn, or how round and how thin it is', () => {
    const thick = structuredClone(cup());
    if (thick.name !== 'outline.add') throw new Error();
    thick.params.outline.body = { kind: 'thick', height: 0.2 };
    const [thickness, ...others] = adjustableValues(thick, settings);
    expect(others).toEqual([]);
    expect(thickness?.quantity.format(thickness.value)).toBe('20');
    expect(thickness?.with(0.5)).toEqual({
      ...{ name: 'outline.add' },
      params: {
        ...thick.params,
        outline: { ...thick.params.outline, body: { kind: 'thick', height: 0.5 } },
      },
    });
    expect(ids(cup())).toEqual(['segments']);
    expect(ids(cup(0.01))).toEqual(['segments', 'wall']);
    expect(adjustableValues(cup(), settings)[0]?.with(6)).toMatchObject({
      params: { outline: { body: { kind: 'turned', segments: 6 } } },
    });
  });

  it('are the numbers of a movement, one per axis', () => {
    const move: Command = { name: 'object.move', params: { objects: [1], offset: [0.1, 0, 0] } };
    expect(ids(move)).toEqual(['x', 'y', 'z']);
    const [, y] = adjustableValues(move, settings);
    expect(y?.with(-1)).toEqual({
      name: 'object.move',
      params: { objects: [1], offset: [0.1, -1, 0] },
    });
  });

  it('stretch a picture only as a whole', () => {
    const resize: Command = {
      name: 'object.resize',
      params: { objects: [1, 2], factor: [2, 2, 2], pivot: [0, 0, 0] },
    };
    expect(ids(resize)).toEqual(['x', 'y', 'z']);
    const values = adjustableValues(resize, settings, true);
    expect(values.map(({ id, label, axis, value }) => [id, label, axis, value])).toEqual([
      ['factor', 'field.factor', undefined, 2],
    ]);
    expect(values[0]?.with(3)).toEqual({
      ...resize,
      params: { ...resize.params, factor: [3, 3, 3] },
    });
  });

  it('have one number for a new size as a whole', () => {
    const shrink: Command = {
      name: 'object.resizeWhole',
      params: { objects: [1], factor: 0.25, pivot: [0, 0, 0] },
    };
    const [value, ...others] = adjustableValues(shrink, settings);
    expect([value?.id, value?.value, others]).toEqual(['factor', 0.25, []]);
    expect(value?.with(0.5)).toEqual({ ...shrink, params: { ...shrink.params, factor: 0.5 } });
  });

  it('are degrees for a rotation and factors for a new size', () => {
    const pivot: [number, number, number] = [0, 0, 0];
    const rotate: Command = {
      name: 'object.rotate',
      params: { objects: [1], axis: [0, 0, 1], angle: Math.PI / 2, pivot },
    };
    const [angle] = adjustableValues(rotate, settings);
    expect(angle?.value).toBeCloseTo(90, 9);
    const turned = angle?.with(45);
    expect(turned?.name === 'object.rotate' && turned.params.angle).toBeCloseTo(Math.PI / 4, 9);
    expect(
      ids({ name: 'object.resize', params: { objects: [1], factor: [2, 1, 1], pivot } }),
    ).toEqual(['x', 'y', 'z']);
  });

  it('do not exist for commands without numbers', () => {
    expect(ids({ name: 'object.delete', params: { objects: [1] } })).toEqual([]);
  });
});

describe('values of what was done to parts of an object', () => {
  it('are the lengths and counts of the tool', () => {
    expect(ids({ name: 'mesh.move', params: { offset: [1, 0, 0] } })).toEqual(['x', 'y', 'z']);
    const soft = { radius: 0.5 };
    const hill: Command = { name: 'mesh.move', params: { offset: [1, 0, 0], soft } };
    expect(ids(hill)).toEqual(['x', 'y', 'z', 'reach']);
    expect(adjustableChoices(hill, 1).map(({ id }) => id)).toEqual(['falloff', 'connected']);
    expect(ids({ name: 'mesh.extrude', params: { distance: 0.5 } })).toEqual(['distance']);
    expect(ids({ name: 'mesh.subdivide', params: { cuts: 1 } })).toEqual(['cuts']);
    expect(ids({ name: 'mesh.unsubdivide', params: { cuts: 1 } })).toEqual(['cuts']);
    expect(ids({ name: 'mesh.rip', params: { offset: [0, 0, 0] } })).toEqual(['x', 'y', 'z']);

    const inset: Command = { name: 'mesh.inset', params: { thickness: 0.1, each: true } };
    const [thickness, depth] = adjustableValues(inset, settings);
    expect(thickness?.quantity.format(thickness.value)).toBe('10');
    expect(depth?.value).toBe(0);
    expect(depth?.with(-0.02)).toEqual({
      name: 'mesh.inset',
      params: { thickness: 0.1, each: true, depth: -0.02 },
    });
  });

  it('are the width of a rounding and how many steps it has', () => {
    const bevel: Command = { name: 'mesh.bevel', params: { width: 0.002, segments: 4 } };
    const [width, steps] = adjustableValues(bevel, settings);
    expect([width?.quantity.format(0.002), width?.quantity.unit]).toEqual(['2', 'mm']);
    expect(width?.with(0.01)).toEqual({ name: 'mesh.bevel', params: { width: 0.01, segments: 4 } });
    expect(steps?.with(1)).toEqual({ name: 'mesh.bevel', params: { width: 0.002, segments: 1 } });
    // At 0 it stays in the unit from before, or the next number would mean that many metres.
    const none: Command = { name: 'mesh.bevel', params: { width: 0, segments: 4 } };
    expect(adjustableValues(none, settings)[0]?.quantity.unit).toBe('m');
    expect(adjustableValues(none, settings, false, 'mm')[0]?.quantity.unit).toBe('mm');
  });

  it('are what the tools that repair a model go by', () => {
    const near: Command = { name: 'mesh.mergeNear', params: { distance: 0.0001 } };
    const [distance] = adjustableValues(near, settings);
    expect([distance?.quantity.format(0.0001), distance?.quantity.unit]).toEqual(['0,1', 'mm']);
    const flat: Command = { name: 'mesh.dissolveFlat', params: { angle: Math.PI / 36 } };
    const [bend] = adjustableValues(flat, settings);
    expect(bend?.value).toBeCloseTo(5, 9);
    expect(ids({ name: 'mesh.closeHoles', params: {} })).toEqual(['mostEdges']);
    const bridge: Command = { name: 'mesh.bridge', params: {} };
    const [cuts, twist] = adjustableValues(bridge, settings);
    expect(cuts?.with(2)).toEqual({ name: 'mesh.bridge', params: { cuts: 2 } });
    expect(twist?.with(-1)).toEqual({ name: 'mesh.bridge', params: { twist: -1 } });
  });

  it('show how far lines slide in percent', () => {
    const params = { edge: [4, 5] as [number, number], cuts: 2, slide: 0.25 };
    const [cuts, slide] = adjustableValues({ name: 'mesh.cutLoop', params }, settings);
    expect(cuts?.with(3)).toEqual({ name: 'mesh.cutLoop', params: { ...params, cuts: 3 } });
    expect(slide?.quantity.format(slide.value)).toBe('25');
    expect(slide?.quantity.parse('%-50')).toBe(-0.5);
    const [amount] = adjustableValues({ name: 'mesh.slide', params: { amount: 1 } }, settings);
    expect(amount?.with(-0.5)).toEqual({ name: 'mesh.slide', params: { amount: -0.5 } });
    const point = { direction: [0, 0, -1] as [number, number, number], amount: 0.5 };
    const [share] = adjustableValues({ name: 'mesh.slidePoints', params: point }, settings);
    expect(share?.with(1)).toEqual({ name: 'mesh.slidePoints', params: { ...point, amount: 1 } });
  });

  it('are how far, how fine and around what something is turned', () => {
    const params = { angle: Math.PI, steps: 8, pivot: [1, 2, 3], rise: 0 } satisfies object;
    const spin = { name: 'mesh.spin', params } as Command;
    expect(ids(spin)).toEqual(['angle', 'steps', 'rise', 'x', 'y', 'z']);
    const values = adjustableValues(spin, settings);
    expect(values.map(({ value }) => value)).toEqual([180, 8, 0, 1, 2, 3]);
    expect(values[4]?.with(5)).toEqual({ ...spin, params: { ...params, pivot: [1, 5, 3] } });
    // Without values it is one full turn around the object's own axis.
    const usual: Command = { name: 'mesh.spin', params: {} };
    expect(adjustableValues(usual, settings).map(({ value }) => value)).toEqual([360, 32, 0]);
  });

  it('are for leaning only the place that matters', () => {
    const params = { angle: 0.5, pivot: [1, 2, 3], soft: { radius: 0.2 } } satisfies object;
    const shear = { name: 'mesh.shear', params } as Command;
    const shown = (command: Command) =>
      adjustableValues(command, settings).map(({ id, axis = '', value }) => [id + axis, value]);
    expect(shown(shear).slice(1)).toEqual([
      ['zZ', 3],
      ['reach', 0.2],
    ]);
    const sideways = { ...shear, params: { ...params, up: 'x', along: 'z' } } as Command;
    expect(shown(sideways)[1]).toEqual(['xX', 1]);
  });

  it('are what a search goes by, and nothing where that makes no difference', () => {
    const sharp: Command = {
      name: 'edit.selectTrait',
      params: { which: 'sharpEdges', angle: Math.PI / 6 },
    };
    const [bend] = adjustableValues(sharp, settings);
    expect(bend?.value).toBeCloseTo(30, 9);
    expect(bend?.quantity.nudge(30, -1)).toBe(25);
    expect(ids({ name: 'edit.selectTrait', params: { which: 'loose' } })).toEqual([]);

    const similar = (by: 'size' | 'direction' | 'count'): Command => ({
      name: 'edit.selectSimilar',
      params: { by, difference: 0.01, angle: 0 },
    });
    expect(ids(similar('size'))).toEqual(['difference']);
    expect(ids(similar('direction'))).toEqual(['angle']);
    expect(ids(similar('count'))).toEqual([]);
    const [difference] = adjustableValues(similar('size'), settings);
    expect(difference?.quantity.format(difference.value)).toBe('1');
    expect(difference?.with(0.05)).toEqual({
      name: 'edit.selectSimilar',
      params: { by: 'size', difference: 0.05, angle: 0 },
    });
  });

  it('count every how many-th part stays, beginning at one of those', () => {
    const every = (step: number, first: number): Command => ({
      name: 'edit.selectEvery',
      params: { step, first },
    });
    const [step, first] = adjustableValues(every(4, 3), settings);
    expect(step?.with(5)).toEqual(every(5, 3));
    expect(step?.with(2)).toEqual(every(2, 1));
    // The core refuses it, but as a number out of range.
    expect(step?.with(0)).toEqual(every(0, 0));
    expect(first?.with(4)).toEqual(every(4, 0));
    expect(first?.with(-1)).toEqual(every(4, 3));
  });

  it('keep the axis and the pivot when an angle changes', () => {
    const params = { axis: [0, 0, 1], angle: 1, pivot: [1, 2, 3] } satisfies object;
    const rotate = { name: 'mesh.rotate', params } as Command;
    const [angle] = adjustableValues(rotate, settings);
    expect(angle?.with(180)).toEqual({
      name: 'mesh.rotate',
      params: { ...params, angle: expect.closeTo(Math.PI, 9) as number },
    });
  });
});

describe('ways to do it', () => {
  const extrude: Command = { name: 'mesh.extrude', params: { distance: 0.5 } };
  const merge: Command = { name: 'mesh.merge', params: {} };

  it('are offered only where they make a difference', () => {
    expect(adjustableChoices(extrude, 1)).toEqual([]);
    expect(adjustableChoices(extrude, 2).map(({ id, value }) => [id, value])).toEqual([
      ['way', 'together'],
    ]);
    expect(adjustableChoices(merge, 0).map(({ value }) => value)).toEqual(['center']);
    expect(adjustableChoices(cylinder, 5)).toEqual([]);
  });

  it('change only that part of the command', () => {
    expect(adjustableChoices(extrude, 2)[0]?.with('each')).toEqual({
      name: 'mesh.extrude',
      params: { distance: 0.5, way: 'each' },
    });
    expect(adjustableChoices(merge, 0)[0]?.with('eachPiece')).toEqual({
      name: 'mesh.merge',
      params: { at: 'eachPiece' },
    });
  });

  it('make a drawn vase hollow, with a wall that fits its size', () => {
    const [inside] = adjustableChoices(cup(), 0);
    expect(inside).toMatchObject({ id: 'inside', value: 'solid' });
    const hollow = inside?.with('hollow');
    expect(hollow).toEqual(cup(0.02));
    expect(hollow && adjustableChoices(hollow, 0)[0]?.with('solid')).toEqual(cup());
  });

  it('choose what stays of a cut, and whether it is closed only where something was open', () => {
    const plane = { place: [0, 0, 0.5], direction: [0, 0, 1] } satisfies object;
    const cut = {
      name: 'mesh.bisect',
      params: { ...plane, keep: 'front', close: true },
    } as Command;
    const [part, close] = adjustableChoices(cut, 0);
    expect([part?.value, close?.value]).toEqual(['front', 'yes']);
    const both = part?.with('both');
    expect(both).toEqual({ name: 'mesh.bisect', params: { ...plane, keep: 'both', close: true } });
    expect(both && adjustableChoices(both, 0).map(({ id }) => id)).toEqual(['part']);
    expect(close?.with('no')).toEqual({
      name: 'mesh.bisect',
      params: { ...plane, keep: 'front', close: false },
    });
  });

  it('do not offer to take away a part of single faces that were cut', () => {
    const plane = { place: [0, 0, 0.5], direction: [0, 0, 1] };
    expect(adjustableChoices({ name: 'mesh.bisect', params: plane } as Command, 0)).toEqual([]);
  });

  it('call the sides of an object by their names', () => {
    const alike: Command = { name: 'mesh.symmetrize', params: { axis: 'x', keep: 'negative' } };
    const [axis, side] = adjustableChoices(alike, 3);
    expect([axis?.value, side?.value]).toEqual(['x', 'left']);
    expect(side?.with('right')).toEqual({
      name: 'mesh.symmetrize',
      params: { axis: 'x', keep: 'positive' },
    });
    const upright = axis?.with('z');
    const sides = upright && adjustableChoices(upright, 3)[1];
    expect(sides?.choices.map(({ value }) => value)).toEqual(['top', 'bottom']);
    expect(sides?.value).toBe('bottom');
  });

  it('are the main axes, for a spin only if it goes around one of them', () => {
    const spin = (axis: [number, number, number]): Command => ({
      name: 'mesh.spin',
      params: { axis },
    });
    const [axis] = adjustableChoices(spin([0, 2, 0]), 0);
    expect(axis?.value).toBe('y');
    expect(axis?.with('x')).toEqual(spin([1, 0, 0]));
    expect(adjustableChoices({ name: 'mesh.spin', params: {} }, 0)[0]?.value).toBe('z');
    for (const other of [spin([0, 1, 1]), spin([0, -1, 1]), spin([0, 0, -1])]) {
      expect(adjustableChoices(other, 0)).toEqual([]);
    }
  });

  it('never lean along the axis on which it grows', () => {
    const params = { angle: 0.5, pivot: [0, 0, 0] } satisfies object;
    const shear = { name: 'mesh.shear', params } as Command;
    const [along, up] = adjustableChoices(shear, 0);
    expect([along?.value, up?.value]).toEqual(['x', 'z']);
    const lean = (along: string, up: string) => ({ ...shear, params: { ...params, along, up } });
    expect(along?.with('y')).toEqual(lean('y', 'z'));
    expect(along?.with('z')).toEqual(lean('z', 'x'));
    expect(up?.with('x')).toEqual(lean('z', 'x'));
    const soft = { ...shear, params: { ...params, soft: { radius: 1 } } } as Command;
    const all = adjustableChoices(soft, 0).map(({ id }) => id);
    expect(all).toEqual(['along', 'up', 'falloff', 'connected']);
  });

  it('are around what and along which axes objects turn, where the tools offer that', () => {
    const pivot: [number, number, number] = [0, 0, 0];
    const turn = { objects: [3, 4], axis: [1, 0, 0] as [number, number, number], angle: 1, pivot };
    const rotate: Command = { name: 'object.rotate', params: turn };
    expect(adjustableChoices(rotate, 0)).toEqual([]);
    const [around, axes] = adjustableChoices(rotate, 0, 'advanced');
    expect([around?.value, axes?.value]).toEqual(['pivot', 'world']);
    expect(around?.with('origins')).toEqual({
      name: 'object.rotate',
      params: { ...turn, around: 'origins' },
    });
    expect(axes?.with('one')).toEqual({
      name: 'object.rotate',
      params: { ...turn, around: 'pivot', axesOf: 3 },
    });

    // For one object its own axes and those of the first one are the same.
    const resize: Command = {
      name: 'object.resize',
      params: { objects: [3], factor: [2, 1, 1], pivot, around: 'middle' },
    };
    const [, own] = adjustableChoices(resize, 0, 'advanced');
    expect(own?.choices.map(({ value }) => value)).toEqual(['world', 'own']);
    expect(own?.value).toBe('own');

    // What was chosen for one of them is taken back with the others.
    const alongOne: Command = { name: 'object.rotate', params: { ...turn, axesOf: 4 } };
    const [place, along] = adjustableChoices(alongOne, 0, 'advanced');
    expect(along?.value).toBe('one');
    expect(place?.with('middle')).toMatchObject({ params: { around: 'middle', axesOf: 4 } });
    const world = along?.with('world');
    expect(world).toMatchObject({ params: { axes: 'world' } });
    expect(world?.params).not.toHaveProperty('axesOf');
  });

  it('are the parts of a transform that become fixed', () => {
    const apply: Command = {
      name: 'object.applyTransform',
      params: { objects: [1], rotation: true, scale: true },
    };
    const parts = adjustableChoices(apply, 0);
    expect(parts.map(({ id, value }) => [id, value])).toEqual([
      ['position', 'no'],
      ['rotation', 'yes'],
      ['scale', 'yes'],
    ]);
    expect(parts[0]?.with('yes')).toMatchObject({ params: { position: true, rotation: true } });
    expect(parts[1]?.with('no')).toMatchObject({ params: { rotation: false, scale: true } });
  });

  it('all have a text in both languages', () => {
    const inset: Command = { name: 'mesh.inset', params: { thickness: 0.1 } };
    const fill: Command = { name: 'mesh.fill', params: {} };
    const plane = { place: [0, 0, 0], direction: [0, 0, 1] };
    const cut = {
      ...{ name: 'mesh.bisect', params: { ...plane, keep: 'back', close: false } },
    } as Command;
    const alike = (['x', 'y', 'z'] as const).map((axis): Command => ({
      name: 'mesh.symmetrize',
      params: { axis },
    }));
    const spin: Command = { name: 'mesh.spin', params: {} };
    const shear: Command = { name: 'mesh.shear', params: { angle: 1, pivot: [0, 0, 0] } };
    const trait: Command = { name: 'edit.selectTrait', params: { which: 'openEdges' } };
    const similar: Command = { name: 'edit.selectSimilar', params: { by: 'size' } };
    const pivot: [number, number, number] = [0, 0, 0];
    const resize: Command = {
      name: 'object.resize',
      params: { objects: [1, 2], factor: [1, 1, 1], pivot },
    };
    const apply: Command = { name: 'object.applyTransform', params: { objects: [1] } };
    const shapes = [cup(), extrude, inset, merge, fill, cut, spin, shear, shelf(), ...alike];
    const texts = [...shapes, trait, similar, resize, apply]
      .flatMap((command) => adjustableChoices(command, 2, 'advanced'))
      .flatMap(({ choices }) => choices.map(({ text }) => text.split('.')));
    expect(texts).toHaveLength(68);
    for (const path of texts) {
      for (const language of [tr, en]) {
        const text = path.reduce<unknown>(
          (node, key) => (node as Record<string, unknown> | undefined)?.[key],
          language,
        );
        expect(text, path.join('.')).toBeTypeOf('string');
      }
    }
  });
});
