import type { Test, Value } from '../types';

export const operators = ['eq', 'lt', 'gt', 'between', 'in'] as const;

/** So that 0.1 + 0.2 is 0.3, and what is typed is what the core has rounded. */
const CLOSE = 1e-4;

function equal(value: Value, wanted: Value): boolean {
  return typeof value === 'number' && typeof wanted === 'number'
    ? Math.abs(value - wanted) <= CLOSE
    : value === wanted;
}

/** Whether a value passes every operator of the test. Only numbers are smaller or greater. */
export function passes(value: Value, test: Test): boolean {
  const number = typeof value === 'number' ? value : NaN;
  return (
    (test.eq === undefined || equal(value, test.eq)) &&
    (test.lt === undefined || number < test.lt) &&
    (test.gt === undefined || number > test.gt) &&
    (test.between === undefined || (number >= test.between[0] && number <= test.between[1])) &&
    (test.in === undefined || test.in.some((wanted) => equal(value, wanted)))
  );
}
