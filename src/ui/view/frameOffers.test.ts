import { describe, expect, it } from 'vitest';
import { defaultSettings } from '../state/settings';
import { aroundOffer, axesOffer, toolFrames } from './frameOffers';

const usual = defaultSettings('en');
const one = { count: 1, isEditing: false };
const several = { count: 3, isEditing: false };
const parts = { count: 1, isEditing: true };

describe('the place and the axes of a tool', () => {
  it('have no effect in Basic mode, where nobody can see them', () => {
    const changed = { ...usual, rotateAxes: 'own' } as const;
    expect(toolFrames(changed)).toBeNull();
    expect(toolFrames({ ...changed, level: 'advanced' })).toEqual({
      move: { axes: 'world' },
      rotate: { around: 'middle', axes: 'own' },
      resize: { around: 'base', axes: 'own' },
    });
  });

  it('are offered only where they differ, and the used one is chosen', () => {
    const values = (...args: Parameters<typeof aroundOffer>) => {
      const offer = aroundOffer(...args);
      return offer && [offer.value, offer.choices.map(({ value }) => value)];
    };
    expect(values('move', usual, several)).toBeNull();
    expect(values('rotate', usual, several)).toEqual(['middle', ['middle', 'origins']]);
    expect(values('resize', usual, several)).toEqual(['base', ['base', 'middle', 'origins']]);
    expect(values('resize', usual, one)).toEqual(['origins', ['middle', 'origins']]);
    // Parts keep their middle in place, unless told otherwise.
    expect(values('resize', usual, parts)).toEqual(['middle', ['middle', 'origins']]);
    expect(values('rotate', { ...usual, rotateAround: 'origins' }, parts)?.[0]).toBe('origins');
  });

  it('are remembered for each tool on its own', () => {
    expect(aroundOffer('rotate', usual, one)?.change('origins')).toEqual({
      rotateAround: 'origins',
    });
    expect(aroundOffer('resize', usual, one)?.change('middle')).toEqual({ resizeAround: 'middle' });
    expect(axesOffer('move', usual, false).change('own')).toEqual({ moveAxes: 'own' });
  });

  it('say that parts can be stretched only along the axes of the object', () => {
    const settings = { ...usual, resizeAxes: 'world' } as const;
    expect(axesOffer('resize', settings, false).value).toBe('world');
    const offer = axesOffer('resize', settings, true);
    expect(offer.value).toBe('own');
    expect(offer.choices.filter(({ idle }) => idle).map(({ value }) => value)).toEqual(['world']);
    expect(axesOffer('rotate', settings, true).choices.some(({ idle }) => idle)).toBe(false);
  });
});
