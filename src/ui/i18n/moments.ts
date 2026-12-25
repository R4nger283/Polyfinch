import type { Language } from './language';

const DAY = 24 * 60 * 60 * 1000;

/** "bugün 14:32", "dün 09:05", "12 Ara 18:20"; `now` is only given by tests. */
export function formatMoment(time: number, language: Language, now = Date.now()): string {
  const clock = new Intl.DateTimeFormat(language, { hour: '2-digit', minute: '2-digit' });
  const startOfDay = (moment: number) => new Date(moment).setHours(0, 0, 0, 0);
  // Rounded, because a day in which the clocks change has 23 or 25 hours.
  const days = Math.round((startOfDay(time) - startOfDay(now)) / DAY);
  const day =
    days === 0 || days === -1
      ? new Intl.RelativeTimeFormat(language, { numeric: 'auto' }).format(days, 'day')
      : new Intl.DateTimeFormat(language, {
          day: 'numeric',
          month: 'short',
          ...(new Date(time).getFullYear() !== new Date(now).getFullYear() && { year: 'numeric' }),
        }).format(time);
  return `${day} ${clock.format(time)}`;
}
