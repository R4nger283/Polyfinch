import { expect, it } from 'vitest';
import { formatMoment } from './moments';

it('says the day in words when it is close', () => {
  const now = new Date(2026, 11, 23, 0, 30).getTime();
  const at = (day: number, hour: number, year = 2026) => new Date(year, 11, day, hour, 5).getTime();
  expect(formatMoment(at(23, 0), 'tr', now)).toBe('bugün 00:05');
  expect(formatMoment(at(22, 23), 'tr', now)).toBe('dün 23:05');
  expect(formatMoment(at(12, 18), 'tr', now)).toBe('12 Ara 18:05');
  expect(formatMoment(at(12, 18, 2025), 'tr', now)).toBe('12 Ara 2025 18:05');
  expect(formatMoment(at(23, 0), 'en', now)).toMatch(/^today 12:05/);
});
