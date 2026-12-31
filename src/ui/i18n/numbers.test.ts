import { describe, expect, it } from 'vitest';
import {
  count,
  degrees,
  factor,
  formatLength,
  formatNumber,
  lengthIn,
  parseNumber,
  percent,
  pickLengthUnit,
} from './numbers';

describe('formatNumber', () => {
  it('uses the decimal separator of the language and no thousands separator', () => {
    expect(formatNumber(1234.5, 'tr')).toBe('1234,5');
    expect(formatNumber(1234.5, 'en')).toBe('1234.5');
  });

  it('hides 32-bit float noise and negative zero', () => {
    expect(formatNumber(Math.fround(0.1), 'en')).toBe('0.1');
    expect(formatNumber(-0.0001, 'tr')).toBe('0');
    expect(formatNumber(-0.05, 'tr')).toBe('-0,05');
  });
});

describe('parseNumber', () => {
  it.each([
    ['2,5', 2.5],
    ['2.5', 2.5],
    [' -2,5 ', -2.5],
    ['\u22122.5', -2.5],
    ['+3', 3],
    [',5', 0.5],
    ['5,', 5],
    ['1,234', 1.234],
    ['1.234', 1.234],
    ['1.234,5', 1234.5],
    ['1,234.5', 1234.5],
    ['1.234.567,8', 1234567.8],
    ['1 234,5', 1234.5],
  ])('reads %j', (text, expected) => {
    expect(parseNumber(text)).toBeCloseTo(expected, 10);
  });

  it.each(['', '-', ',', 'abc', '2,5 cm', '1,2,3', '1.2.3', '12.34,5', '1,23.4', '1e3', 'NaN'])(
    'rejects %j',
    (text) => {
      expect(parseNumber(text)).toBeNull();
    },
  );

  it('reads back everything formatNumber writes', () => {
    for (const language of ['tr', 'en'] as const) {
      for (const value of [0, 2.5, -1234567.25, 0.01]) {
        expect(parseNumber(formatNumber(value, language))).toBe(value);
      }
    }
  });
});

describe('length units', () => {
  it('chooses a readable unit', () => {
    expect(pickLengthUnit(2)).toBe('m');
    expect(pickLengthUnit(Math.fround(0.999999999))).toBe('m');
    expect(pickLengthUnit(0.25)).toBe('cm');
    expect(pickLengthUnit(Math.fround(0.01))).toBe('cm');
    expect(pickLengthUnit(0.004)).toBe('mm');
  });

  it('writes a length in the number format of the language', () => {
    expect(formatLength(0.025, 'tr')).toBe('2,5 cm');
    expect(formatLength(0.025, 'en')).toBe('2.5 cm');
    expect(formatLength(2, 'tr')).toBe('2 m');
    expect(formatLength(Math.fround(1e-6), 'tr')).toBe('0,001 mm');
    expect(formatLength(0.2, 'en', 'm')).toBe('0.2 m');
  });
});

describe('quantities', () => {
  const [cm, m] = [lengthIn('cm', 'tr'), lengthIn('m', 'tr')];

  it('reads a length in the unit on the screen or in the one that was typed', () => {
    expect(cm.parse('30')).toBe(0.3);
    expect(cm.parse('2,5 cm')).toBe(0.025);
    expect(cm.parse('2 m')).toBe(2);
    expect(m.parse('30CM')).toBe(0.3);
    expect(m.parse(' 125 mm ')).toBe(0.125);
    expect(m.parse('cm')).toBeNull();
    expect(m.parse('3 km')).toBeNull();
  });

  it('is exact to a tenth of a millimetre and beyond', () => {
    for (let tenths = 1; tenths < 2000; tenths += 1) {
      const text = lengthIn('mm', 'tr').format(tenths / 10_000);
      expect(lengthIn('mm', 'tr').parse(text)).toBe(tenths / 10_000);
    }
  });

  it('never steps to nothing where nothing is no size', () => {
    expect(percent('tr').nudge(0.05, -1)).toBe(0);
    expect(percent('tr', false).nudge(0.05, -1)).toBe(0.045);
  });

  it('steps to the next round value', () => {
    expect(cm.nudge(0.3, 1)).toBe(0.31);
    expect(cm.nudge(Math.fround(0.3), 1)).toBeCloseTo(0.31, 6);
    expect(cm.nudge(Math.fround(0.3), -1)).toBe(0.29);
    expect(cm.nudge(0.257, -1)).toBe(0.25);
    expect(m.nudge(1.2, 1)).toBe(1.3);
    expect(degrees('tr').nudge(20, 1)).toBe(30);
    expect(degrees('tr').nudge(0, -1)).toBe(-15);
    expect(count('tr').nudge(32, -1)).toBe(31);
    expect(factor('tr').nudge(1, -1)).toBe(0.9);
  });

  it('comes closer to 0 in ever smaller steps if there is nothing at 0', () => {
    const [mm, wide] = [lengthIn('mm', 'tr', false), lengthIn('cm', 'tr', false)];
    expect(mm.nudge(Math.fround(0.0003), 1)).toBeCloseTo(0.0004, 9);
    expect(mm.nudge(0.0009, 1)).toBe(0.001);
    expect(mm.nudge(0.001, 1)).toBe(0.002);
    expect(mm.nudge(Math.fround(0.001), -1)).toBeCloseTo(0.0009, 9);
    expect(mm.nudge(0.0001, -1)).toBe(0.00009);
    expect(wide.nudge(0.02, -1)).toBe(0.01);
    expect(wide.nudge(0.01, -1)).toBe(0.009);
    // No smaller than what the field can show.
    expect(wide.nudge(0.0001, -1)).toBe(0);
    expect(cm.nudge(0.01, -1)).toBe(0);
  });

  it('reads signs that are shown, and only whole numbers as a count', () => {
    expect(degrees('tr').parse('45°')).toBe(45);
    expect(factor('tr').parse('× 1,5')).toBe(1.5);
    expect(count('tr').parse('12')).toBe(12);
    expect(count('tr').parse('1,5')).toBeNull();
  });

  it('takes a separator in a whole number for that of the thousands', () => {
    const read = (texts: string[]) => texts.map((text) => count('tr').parse(text));
    expect(read(['5.000', '5,000', ' 1.250.000 ', '20 000', '5000'])).toEqual([
      5000, 5000, 1_250_000, 20_000, 5000,
    ]);
    expect(read(['5.00', '1.234,567', '12345.678', '5.000.0'])).toEqual([5, null, null, null]);
  });
});
