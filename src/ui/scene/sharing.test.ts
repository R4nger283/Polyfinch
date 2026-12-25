import { expect, it } from 'vitest';
import { objectInfo } from '../../viewport/testing';
import { sharingOf } from './sharing';

const [a, b, c, alone] = [5, 5, 5, 6].map((sourceId, index) => objectInfo(index + 1, { sourceId }));

it('counts the others that change together with an object', () => {
  if (!a || !b || !c || !alone) throw new Error('four objects expected');
  const all = [a, b, c, alone];
  expect(sharingOf([a], all)).toEqual({ selected: 1, others: 2 });
  expect(sharingOf([alone], all)).toBeNull();
  expect(sharingOf([], all)).toBeNull();
  // Of several, how many: also if they share it only with each other.
  expect(sharingOf([a, b, alone], all)).toEqual({ selected: 2, others: 0 });
  expect(sharingOf([a, b], [a, b])).toEqual({ selected: 2, others: 0 });
});
