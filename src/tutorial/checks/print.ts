import { defineCheck, type Check } from './check.ts';

export const printChecks = {
  /** What "Ready to Print?" says: `ready`, `look` or `notYet`; nothing while it is closed or busy. */
  'print.verdict': defineCheck(
    'nothing',
    ['verdict'],
    ({ now }) => now.print && { verdict: now.print },
  ),
} satisfies Record<string, Check>;
