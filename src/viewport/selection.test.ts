import { describe, expect, it } from 'vitest';
import { boxBetween, boxMode, clickMode, combineSelection } from './selection';

const keys = (shiftKey: boolean, ctrlKey: boolean) => ({ shiftKey, ctrlKey });

describe('selection', () => {
  it('replaces without a key; Shift adds, Ctrl removes, a click with either swaps', () => {
    expect([clickMode(keys(false, false)), boxMode(keys(false, false))]).toEqual([
      'replace',
      'replace',
    ]);
    expect([clickMode(keys(true, false)), clickMode(keys(false, true))]).toEqual([
      'toggle',
      'toggle',
    ]);
    expect([boxMode(keys(true, false)), boxMode(keys(false, true))]).toEqual(['add', 'remove']);
  });

  it('combines what was selected with what was touched', () => {
    expect(combineSelection([1, 2], [2, 3], 'replace')).toEqual([2, 3]);
    expect(combineSelection([1, 2], [2, 3], 'add')).toEqual([1, 2, 3]);
    expect(combineSelection([1, 2], [2, 3], 'remove')).toEqual([1]);
    expect(combineSelection([1, 2], [2], 'toggle')).toEqual([1]);
    // A group of which only a part is selected becomes complete first.
    expect(combineSelection([1, 2], [2, 3], 'toggle')).toEqual([1, 2, 3]);
    expect(combineSelection([1, 2], [], 'replace')).toEqual([]);
  });

  it('draws a box from any corner', () => {
    expect(boxBetween({ x: 30, y: 5 }, { x: 10, y: 25 })).toEqual({
      ...{ left: 10, top: 5 },
      ...{ width: 20, height: 20 },
    });
  });
});
