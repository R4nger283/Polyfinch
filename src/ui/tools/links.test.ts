import { expect, it } from 'vitest';
import { objectInfo } from '../../viewport/testing';
import { cutsLinks } from './links';

/** Objects 1, 2, 3… with these shapes. */
const scene = (...sources: number[]) =>
  sources.map((sourceId, index) => objectInfo(index + 1, { sourceId }));

it('notices when linked copies go separate ways', () => {
  expect(cutsLinks(scene(5, 5, 6), scene(5, 7, 6))).toBe(true);
  expect(cutsLinks(scene(5, 5, 5), scene(7, 7, 5))).toBe(true);
});

it('says nothing when all of them change together, or were never linked', () => {
  expect(cutsLinks(scene(5, 5, 6), scene(5, 5, 6))).toBe(false);
  expect(cutsLinks(scene(5, 5, 6), scene(7, 7, 6))).toBe(false);
  expect(cutsLinks(scene(5, 6), scene(5, 7))).toBe(false);
  // Becoming linked, or gone, or new.
  expect(cutsLinks(scene(5, 6), scene(5, 5))).toBe(false);
  expect(cutsLinks(scene(5, 5), scene(5))).toBe(false);
  expect(cutsLinks(scene(5), scene(5, 6))).toBe(false);
});
