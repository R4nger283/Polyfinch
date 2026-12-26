/** Numbers that are typed while something is being dragged or drawn. */

/** Metres that a 1 with this unit stands for. */
const UNITS = new Map([
  ['mm', 0.001],
  ['cm', 0.01],
  ['m', 1],
]);

/**
 * Adds what a key means to a number: digits, one decimal separator, a sign, Backspace, and for a
 * length the letters of its unit, which end the number.
 */
export function typeInto(text: string, key: string, isLength = false): string {
  if (key === '-') return text.startsWith('-') ? text.slice(1) : `-${text}`;
  const [number = '', unit = ''] = text.split(' ');
  if (key === 'Backspace') return unit.length === 1 ? number : text.slice(0, -1);
  const longer = unit + key.toLowerCase();
  const isUnit = isLength && [...UNITS.keys()].some((name) => name.startsWith(longer));
  if (isUnit && /\d/.test(number)) return `${number} ${longer}`;
  if (unit) return text;
  if (/^\d$/.test(key)) return text + key;
  if (key === ',' || key === '.') return /[.,]/.test(text) ? text : `${text || '0'}${key}`;
  return text;
}

/** Metres per unit is missing without a unit, or with half of one: then it is the usual one. */
export function amountIn(text: string): { typed: number | null; unit?: number } {
  const [number = '', unit = ''] = text.split(' ');
  if (!/\d/.test(number)) return { typed: null };
  return { typed: Number(number.replace(',', '.')), unit: UNITS.get(unit) };
}
