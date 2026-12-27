import { expect, it } from 'vitest';
import type { DragInfo } from '../../viewport';
import { measures } from './DragLabel';

const at = { x: 0, y: 0, typed: null, dock: null, reach: null };
const shown = (drag: DragInfo) =>
  measures(drag, { language: 'tr', lengthUnit: 'auto' }).map(
    ({ axis, text }) => `${axis === null ? '' : 'XYZ'.charAt(axis)} ${text}`,
  );

it('shows how far something was moved, with height only when it changes', () => {
  expect(shown({ ...at, kind: 'move', axis: null, offset: [0.25, -0.1, 0] })).toEqual([
    'X 25 cm',
    'Y -10 cm',
  ]);
  expect(shown({ ...at, kind: 'move', axis: null, offset: [1.5, 0, 0.2] })).toHaveLength(3);
  expect(shown({ ...at, kind: 'move', axis: 2, offset: [0, 0, 1.5] })).toEqual(['Z 1,5 m']);
});

it('counts along the axes of the object if the arrows do', () => {
  const move = { ...at, kind: 'move', offset: [0.5, 0.5, 0.1], own: [0.7, 0, 0.1] } as const;
  const drag = (axis: 0 | null): DragInfo => ({
    ...{ ...move, axis, offset: [...move.offset], own: [...move.own] },
  });
  expect(shown(drag(0))).toEqual(['X 70 cm']);
  expect(shown(drag(null))).toEqual(['X 70 cm', 'Y 0 cm', 'Z 10 cm']);
});

it('shows degrees and real sizes', () => {
  expect(shown({ ...at, kind: 'rotate', axis: 2, angle: Math.PI / 4 })).toEqual(['Z 45°']);
  const size: [number, number, number] = [2, 1, 0.5];
  expect(shown({ ...at, kind: 'resize', axis: 0, factor: 2, size })).toEqual(['X 2 m']);
  expect(shown({ ...at, kind: 'resize', axis: null, factor: 2, size })).toEqual([
    'X 2 m',
    'Y 1 m',
    'Z 0,5 m',
  ]);
  expect(shown({ ...at, kind: 'resize', axis: null, factor: 1.5, size: null })).toEqual([' × 1,5']);
});

it('shows how wide a rounding is, in a unit that fits', () => {
  expect(shown({ ...at, kind: 'bevel', width: 0.125 })).toEqual([' 12,5 cm']);
  expect(shown({ ...at, kind: 'bevel', width: 0.0004 })).toEqual([' 0,4 mm']);
  expect(shown({ ...at, kind: 'bevel', width: 0.1, typed: '0,1' })).toEqual([' 0,1 m']);
});

it('counts new lines, and shows sliding in percent', () => {
  const cut: DragInfo = { ...at, kind: 'cutLoop', cuts: 1, slide: 0 };
  expect(shown(cut)).toEqual([' × 1']);
  expect(shown({ ...cut, slide: -0.253, typed: '2' })).toEqual([' × 2', ' %-25']);
  const line: DragInfo = {
    ...{ ...at, kind: 'bisect', from: { x: 9, y: 9 }, steepness: Math.PI / 4, onlyFaces: false },
  };
  expect(shown(line)).toEqual([' 45°']);
  const slide: DragInfo = { ...at, kind: 'slide', amount: 0.5 };
  expect(shown(slide)).toEqual([' %50']);
  const typed = measures({ ...slide, typed: '12,' }, { language: 'en', lengthUnit: 'auto' });
  expect(typed).toEqual([{ axis: null, text: '12,%' }]);
});

it('repeats a number exactly as it is being typed', () => {
  const move: DragInfo = { ...at, kind: 'move', axis: 0, offset: [1, 0, 0], typed: '1,' };
  expect(shown(move)).toEqual(['X 1, m']);
  const inCentimetres = measures(move, { language: 'tr', lengthUnit: 'cm' });
  expect(inCentimetres).toEqual([{ axis: 0, text: '1, cm' }]);
  expect(shown({ ...move, typed: '30 c' })).toEqual(['X 30 c']);
  expect(shown({ ...move, typed: '30 cm' })).toEqual(['X 30 cm']);
});

it('shows how far something is turned on a face, once it is', () => {
  const place = { ...at, kind: 'place', on: 'face', isCentered: false } as const;
  expect(shown({ ...place, degrees: 0 })).toEqual([]);
  expect(shown({ ...place, degrees: -15 })).toEqual([' -15°']);
  expect(shown({ ...place, degrees: 0, typed: '0' })).toEqual([' 0°']);
});
