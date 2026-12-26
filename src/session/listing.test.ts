import { describe, expect, it } from 'vitest';
import { objectInfo } from '../viewport/testing';
import { updated } from './listing';

const start = [1, 3, 5].map((id) => objectInfo(id));
const ids = (objects: ReturnType<typeof updated>) => objects.map(({ id }) => id);

describe('updated', () => {
  it('replaces what changed and keeps the very same value for all others', () => {
    const moved = objectInfo(3, { visible: false });
    const next = updated(start, { changed: [moved], gone: [] });
    expect(next).toHaveLength(3);
    expect(next[0]).toBe(start[0]);
    expect(next[1]).toBe(moved);
    expect(next[2]).toBe(start[2]);
    expect(start[1]).not.toBe(moved);
  });

  it('leaves out what is gone and puts what is new where its id belongs', () => {
    const added = [objectInfo(2), objectInfo(9)];
    expect(ids(updated(start, { changed: added, gone: [3] }))).toEqual([1, 2, 5, 9]);
    expect(ids(updated([], { changed: start, gone: [] }))).toEqual([1, 3, 5]);
    expect(updated(start, { changed: [], gone: [1, 3, 5] })).toEqual([]);
  });

  it('is a new list even without a difference', () => {
    const next = updated(start, { changed: [], gone: [] });
    expect(next).not.toBe(start);
    expect(next).toEqual(start);
  });
});
