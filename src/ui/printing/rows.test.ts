import { describe, expect, it } from 'vitest';
import type { Command, PrintFinding, PrintFlaw, PrintReport } from '../../session';
import { repairName, roughly, rowsOf, verdictOf } from './rows';

const finding = (flaw: PrintFlaw): PrintFinding => ({
  ...{ flaw, isSerious: flaw === 'tooLarge' || flaw === 'open', objects: [1] },
  ...{ count: 1, amount: null, repairs: [], places: [] },
});
const report = (findings: PrintFinding[], unmeasured: number[] = []): PrintReport => ({
  ...{ size: [0.1, 0.1, 0.1], thinnest: 0.01 },
  ...{ unmeasured, findings },
});
const statesOf = (it: PrintReport) => rowsOf(it).map(({ flaw, state }) => `${flaw}: ${state}`);

describe('rowsOf', () => {
  it('says something about everything, whether it was found or not', () => {
    const good = rowsOf(report([]));
    expect(good.map(({ state }) => state)).toEqual(Array(6).fill('fine'));
    expect(verdictOf(good)).toBe('ready');
  });

  it('keeps its order and tells problems from what may still turn out well', () => {
    const all = report([finding('hanging'), finding('tooLarge'), finding('crossing')]);
    expect(statesOf(all)).toEqual([
      ...['tooLarge: problem', 'open: fine', 'turned: fine'],
      ...['crossing: warning', 'thin: fine', 'hanging: warning'],
    ]);
    expect(verdictOf(rowsOf(all))).toBe('notYet');
    expect(verdictOf(rowsOf(report([finding('thin')])))).toBe('look');
  });

  it('does not claim to know the walls of what is open', () => {
    const open = report([finding('open')], [1]);
    expect(statesOf(open).slice(3)).toEqual([
      'crossing: fine',
      'thin: unknown',
      'hanging: unknown',
    ]);
    // One of two objects is open, the other one hangs: this is known.
    const both = rowsOf(report([finding('open'), finding('hanging')], [1]));
    expect(both.map(({ state }) => state).slice(4)).toEqual(['unknown', 'warning']);
    // Even if nothing else was found, it is not ready.
    expect(verdictOf(rowsOf(report([], [1])))).toBe('notYet');
  });
});

describe('repairName', () => {
  it('has a name for every command that the core offers, and for no other', () => {
    const repair = (kind: 'closeHoles' | 'fixFacing' | 'joinPieces'): Command => ({
      name: 'object.repair',
      params: { objects: [1], repair: kind },
    });
    expect(repairName(repair('closeHoles'))).toBe('closeHoles');
    expect(repairName(repair('fixFacing'))).toBe('fixFacing');
    expect(repairName(repair('joinPieces'))).toBe('joinPieces');
    const shrink = { objects: [1], factor: 0.5, pivot: [0, 0, 0] as [number, number, number] };
    expect(repairName({ name: 'object.resizeWhole', params: shrink })).toBe('shrink');
    expect(repairName({ name: 'object.delete', params: { objects: [1] } })).toBeNull();
  });
});

describe('roughly', () => {
  it('has two digits and never says more than there is', () => {
    expect(roughly(0.000996)).toBe(0.00099);
    expect(roughly(0.0024)).toBe(0.0024);
    expect(roughly(0.12345)).toBe(0.12);
    expect(roughly(1)).toBe(1);
    expect(roughly(37.9)).toBe(37);
  });

  it('is not misled by the 32 bits of the core', () => {
    for (const metres of [0.0004, 0.001, 0.0024, 0.07, 0.3, 1.1]) {
      expect(roughly(Math.fround(metres))).toBe(metres);
    }
  });

  it('knows nothing thinner than nothing', () => {
    expect([roughly(0), roughly(-1), roughly(NaN)]).toEqual([0, 0, 0]);
  });
});
