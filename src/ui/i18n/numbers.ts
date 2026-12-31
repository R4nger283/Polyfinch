import type { Language } from './language';

const locales: Record<Language, string> = { tr: 'tr-TR', en: 'en-US' };

/** No thousands separator: a shown value must be safe to type back into a field. */
export function formatNumber(value: number, language: Language, maximumFractionDigits = 2): string {
  const text = new Intl.NumberFormat(locales[language], {
    maximumFractionDigits,
    useGrouping: false,
  }).format(value);
  return /[1-9]/.test(text) ? text : text.replace('-', '');
}

/** Only to be read, so that large numbers may have their separators. */
export const formatCount = (count: number, language: Language): string =>
  new Intl.NumberFormat(locales[language]).format(count);

/** 0.25 as "%25" in Turkish and "25%" in English; `typed` stands there as it is. */
export function formatPercent(share: number, language: Language, typed?: string | null): string {
  const number = typed ?? formatNumber(share * 100, language, 0);
  return language === 'tr' ? `%${number}` : `${number}%`;
}

/**
 * Reads a typed number; comma and dot both work as the decimal separator in every language.
 * A single separator is therefore always decimal ("1,234" is 1.234). Only when both are present
 * is the first one a thousands separator ("1.234,5"). Returns null when it is not a number.
 */
export function parseNumber(input: string): number | null {
  let text = input
    .trim()
    .replace(/\u2212/g, '-')
    .replace(/[\s\u00A0\u202F]/g, '');
  const grouped = /^[+-]?\d{1,3}(?:(?:\.\d{3})+,\d*|(?:,\d{3})+\.\d*)$/;
  if (text.includes(',') && text.includes('.')) {
    if (!grouped.test(text)) return null;
    const thousands = text.lastIndexOf(',') > text.lastIndexOf('.') ? /\./g : /,/g;
    text = text.replace(thousands, '');
  }
  text = text.replace(',', '.');
  return /^[+-]?(?:\d+\.?\d*|\.\d+)$/.test(text) ? Number(text) : null;
}

export type LengthUnit = 'mm' | 'cm' | 'm';
const unitsPerMetre: Record<LengthUnit, number> = { mm: 1000, cm: 100, m: 1 };

export const isLengthUnit = (unit: string): unit is LengthUnit => unit in unitsPerMetre;

/** For numbers typed without a unit: metres unless another unit was chosen. */
export const typedUnit = (choice: UnitChoice): LengthUnit => (choice === 'auto' ? 'm' : choice);
export const metresPer = (unit: LengthUnit): number => 1 / unitsPerMetre[unit];

/** A fixed unit, or the one that suits each length. */
export type UnitChoice = LengthUnit | 'auto';

/** What the user chose, otherwise the unit in which the largest side reads naturally. */
export function pickLengthUnit(largestMetres: number, choice: UnitChoice = 'auto'): LengthUnit {
  if (choice !== 'auto') return choice;
  // Rounded first: the core stores 32-bit floats, so 1 cm may arrive as 0.0099999998.
  const metres = Math.round(Math.abs(largestMetres) * 1e6) / 1e6;
  if (metres >= 1) return 'm';
  return metres >= 0.01 ? 'cm' : 'mm';
}

/** Metres as "2,5 cm". Pass a unit to keep several lengths comparable. */
export function formatLength(
  metres: number,
  language: Language,
  unit: LengthUnit = pickLengthUnit(metres),
): string {
  const digits = { mm: 3, cm: 2, m: 3 }[unit];
  return `${formatNumber(metres * unitsPerMetre[unit], language, digits)} ${unit}`;
}

/**
 * How a kind of number is written, read and stepped through. Every field and label in the
 * interface goes through one of these, so that units have a single place to change.
 */
export interface Quantity {
  /** Shown after the number; empty for plain numbers. */
  unit: string;
  format(value: number): string;
  /** Null when the text is no such number. */
  parse(text: string): number | null;
  /** One small step up (1) or down (-1), ending on a round value. */
  nudge(value: number, direction: 1 | -1): number;
}

function quantity(
  unit: string,
  language: Language,
  { perUnit = 1, step = 1, digits = 2, canBeZero = true },
  readUnits: (text: string) => [number: string, factor: number] = (text) => [text, 1 / perUnit],
): Quantity {
  // Twelve digits: 0.1 + 0.2 becomes 0.3 again, and no real difference gets lost.
  const clean = (value: number) => Number(value.toPrecision(12));
  return {
    unit,
    format: (value) => formatNumber(value * perUnit, language, digits),
    parse(text) {
      const [number, factor] = readUnits(text.trim());
      const value = parseNumber(number);
      return value === null ? null : clean(value * factor);
    },
    nudge(value, direction) {
      let used = step;
      if (!canBeZero) {
        // One whole step would double it or take it away: 0.3 becomes 0.4, and 1 becomes 0.9.
        const isTooLarge = () => value * perUnit < used * (direction > 0 ? 0.999 : 1.001);
        while (used > 2 * 10 ** -digits && isTooLarge()) used /= 10;
      }
      const exact = (value * perUnit) / used;
      // The core stores 32-bit floats: 30 cm may arrive as 30.000001 and must count as 30.
      const steps = Math.abs(exact - Math.round(exact)) < 1e-3 ? Math.round(exact) : exact;
      const next = direction > 0 ? Math.floor(steps) + 1 : Math.ceil(steps) - 1;
      return clean((next * used) / perUnit);
    },
  };
}

/** Metres in the core, `unit` on the screen. "30 cm" can be typed whatever the unit is. */
export function lengthIn(unit: LengthUnit, language: Language, canBeZero = true): Quantity {
  const size = { mm: { step: 1, digits: 3 }, cm: { step: 1 }, m: { step: 0.1, digits: 3 } }[unit];
  return quantity(unit, language, { ...size, perUnit: unitsPerMetre[unit], canBeZero }, (text) => {
    const typed = /^(.*?)\s*(mm|cm|m)$/i.exec(text);
    const used = (typed?.[2]?.toLowerCase() ?? unit) as LengthUnit;
    return [typed?.[1] ?? text, 1 / unitsPerMetre[used]];
  });
}

const withoutSign =
  (sign: RegExp) =>
  (text: string): [string, number] => [text.replace(sign, ''), 1];

export const degrees = (language: Language, step = 15): Quantity =>
  quantity('°', language, { step }, withoutSign(/\s*°$/));
export const factor = (language: Language): Quantity =>
  quantity('×', language, { step: 0.1, digits: 3 }, withoutSign(/^×\s*|\s*×$/));
/** Of something that is not measured, such as a place in a picture. */
export const plain = (language: Language): Quantity =>
  quantity('', language, { step: 0.05, digits: 3 });
/** Shares of 1 in the core; "25" and "%25" mean a quarter. */
export const percent = (language: Language, canBeZero = true): Quantity =>
  quantity('%', language, { perUnit: 100, step: 5, digits: 1, canBeZero }, (text) => [
    text.replace(/^%\s*|\s*%$/, ''),
    0.01,
  ]);
/** Of the screen, not of the model. */
export const pixels = (language: Language): Quantity =>
  quantity('px', language, { step: 10, digits: 0 }, withoutSign(/\s*px$/i));
export const count = (language: Language): Quantity => ({
  ...quantity('', language, { digits: 0 }),
  parse(text) {
    // Without a fraction "5.000" can only be five thousand.
    const isGrouped = /^\s*\d{1,3}(?:([.,])\d{3})(?:\1\d{3})*\s*$/.test(text);
    const value = parseNumber(isGrouped ? text.replace(/[.,]/g, '') : text);
    return value !== null && Number.isInteger(value) ? value : null;
  },
});
