import { describe, expect, it } from 'vitest';
import { tidied } from './freehand';
import type { ScreenPoint } from './types';

/** Always the same, up to so many pixels to each side. */
const tremble = (step: number, by = 1.2) => by * Math.sin(step * 12.9898) * Math.cos(step * 4.1414);
const away = (a: ScreenPoint, b: ScreenPoint) => Math.hypot(a.x - b.x, a.y - b.y);

function drawn(corners: ScreenPoint[], step = 4): ScreenPoint[] {
  return corners.slice(1).flatMap((to, index) => {
    const from = corners[index] as ScreenPoint;
    const count = Math.ceil(away(from, to) / step);
    return Array.from({ length: count + 1 }, (_, at) => ({
      x: from.x + ((to.x - from.x) * at) / count + tremble(index * 50 + at),
      y: from.y + ((to.y - from.y) * at) / count + tremble(index * 50 + at + 0.5),
    }));
  });
}
const nearest = (points: ScreenPoint[], to: ScreenPoint) =>
  Math.min(...points.map((point) => away(point, to)));

describe('a line that was drawn by hand', () => {
  it.each([
    ['whose ends do not meet', 0.94, 0],
    ['that goes on beyond its beginning', 1.05, 0],
    ['that comes back beside its beginning', 1.03, 9],
  ])('is round again after a trembling circle %s', (_name, turns, beside) => {
    const circle = Array.from({ length: 90 }, (_, at) => {
      const angle = (at / 89) * 2 * Math.PI * turns;
      const radius = 100 + tremble(at) + (beside * at) / 89;
      return { x: 300 + radius * Math.cos(angle), y: 300 + radius * Math.sin(angle) };
    });
    const tidy = tidied(circle, true);
    expect(tidy.length).toBeGreaterThan(14);
    expect(tidy.length).toBeLessThan(60);
    for (const point of tidy) {
      expect(Math.abs(away(point, { x: 300, y: 300 }) - 100)).toBeLessThan(3 + beside);
    }
    // No corner anywhere: neither where it began nor on the way.
    const bends = tidy.map((point, at) => {
      const before = tidy.at(at - 1) as ScreenPoint;
      const after = tidy[(at + 1) % tidy.length] as ScreenPoint;
      const turn =
        Math.atan2(after.y - point.y, after.x - point.x) -
        Math.atan2(point.y - before.y, point.x - before.x);
      return Math.abs(Math.atan2(Math.sin(turn), Math.cos(turn)));
    });
    expect(Math.max(...bends)).toBeLessThan(0.7);
  });

  it('keeps the corners that were meant', () => {
    const corners = [
      { x: 100, y: 100 },
      { x: 400, y: 110 },
      { x: 390, y: 300 },
      { x: 240, y: 200 },
      { x: 110, y: 310 },
    ];
    const tidy = tidied(drawn([...corners, corners[0] as ScreenPoint]), true);
    for (const corner of corners) expect(nearest(tidy, corner)).toBeLessThan(4);
    expect(tidy.length).toBeLessThan(20);
  });

  it('begins and ends where the hand did, and stays short', () => {
    const line = drawn([
      { x: 10, y: 10 },
      { x: 200, y: 15 },
      { x: 210, y: 200 },
    ]);
    const tidy = tidied(line, false);
    expect(away(tidy[0] as ScreenPoint, line[0] as ScreenPoint)).toBeLessThan(0.01);
    expect(away(tidy.at(-1) as ScreenPoint, line.at(-1) as ScreenPoint)).toBeLessThan(0.01);
    expect(nearest(tidy, { x: 200, y: 15 })).toBeLessThan(4);
    expect(tidy.length).toBeLessThan(14);
    expect(
      tidied(drawn([line[0] as ScreenPoint, { x: 300, y: 300 }], 2), false).length,
    ).toBeLessThan(8);
  });

  it('takes whatever comes', () => {
    const place = { x: 5, y: 5 };
    expect(tidied([], false)).toEqual([]);
    expect(tidied([place], false)).toEqual([place]);
    expect(tidied([place, place, place], true)).toEqual([place]);
    expect(tidied([place, { x: 9, y: 5 }], false)).toHaveLength(2);
    // To and fro on the same way, with the places far apart like those of a quick hand.
    expect(tidied([place, { x: 200, y: 5 }, place], true).length).toBeGreaterThan(1);
  });
});
