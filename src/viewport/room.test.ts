import { describe, expect, it } from 'vitest';

import { createRoom, directionOf, glowTerms, packed, ROOM_SIZES } from './room';
import { dot, normalized, type Vec3 } from './vectors';

const room = createRoom();
const grey = (color: Vec3) => dot(color, [0.2126, 0.7152, 0.0722]);

/** The light on a dull white surface that looks this way, as the shader works it out. */
function lightOn([x, y, z]: Vec3): Vec3 {
  const terms = glowTerms(x, y, z);
  const sum = (channel: 0 | 1 | 2) =>
    terms.reduce((total, term, index) => total + term * (room.glow[index]?.[channel] ?? 0), 0);
  return [sum(0), sum(1), sum(2)];
}

/** Every direction, evenly spread. */
const directions = Array.from({ length: 500 }, (_, index): Vec3 => {
  const z = 1 - (2 * (index + 0.5)) / 500;
  const around = index * 2.39996;
  const aside = Math.sqrt(1 - z * z);
  return [aside * Math.cos(around), aside * Math.sin(around), z];
});

/** The light that comes from there, and the part of all directions that the pixel covers. */
function eachPixel(level: number, visit: (way: Vec3, share: number, light: Vec3) => void) {
  const size = ROOM_SIZES[level] ?? 1;
  const picture = room.levels[level] ?? new Float32Array();
  const place = (index: number) => ((index + 0.5) / size) * 2 - 1;
  for (let index = 0; index < size * size * 6; index += 1) {
    const [s, t] = [place(index % size), place(Math.floor(index / size) % size)];
    const share = ((2 / size) ** 2 * (1 + s * s + t * t) ** -1.5) / (4 * Math.PI);
    const [red = 0, green = 0, blue = 0] = picture.subarray(index * 3, index * 3 + 3);
    const way = normalized(directionOf(Math.floor(index / (size * size)), s, t));
    visit(way, share, [red, green, blue]);
  }
}

describe('the light of the material view', () => {
  it('shows the six sides of a box in the order of the solid view', () => {
    const top = grey(lightOn([0, 0, 1]));
    const front = grey(lightOn([0, -1, 0]));
    const right = grey(lightOn([1, 0, 0]));
    const left = grey(lightOn([-1, 0, 0]));
    const back = grey(lightOn([0, 1, 0]));
    const bottom = grey(lightOn([0, 0, -1]));
    const sides = [top, front, right, left, back, bottom];
    sides.slice(1).forEach((side, index) => {
      expect(side).toBeLessThan((sides[index] ?? 0) - 0.08);
    });
    // White paper stays white: the colours of a model are to look like the ones that were chosen.
    expect(top).toBeGreaterThan(0.9);
    expect(top).toBeLessThan(1.15);
  });

  it('is nowhere dark, and nearly without a colour of its own', () => {
    for (const way of directions) {
      const light = lightOn(way);
      expect(grey(light)).toBeGreaterThan(0.1);
      expect(Math.max(...light) / Math.min(...light)).toBeLessThan(1.08);
    }
  });

  it('is the same light for a mirror and for something dull', () => {
    const sums = ROOM_SIZES.map((_, level) => {
      let sum = 0;
      eachPixel(level, (_way, share, light) => {
        sum += share * grey(light);
      });
      return sum;
    });
    for (const sum of sums) expect(sum / (sums[0] ?? 0)).toBeCloseTo(1, 1);
  });

  it('gets softer with every degree of roughness, and never darker than nothing', () => {
    const contrasts = ROOM_SIZES.map((_, level) => {
      let sum = 0;
      eachPixel(level, (_way, share, light) => {
        sum += share * grey(light) ** 2;
      });
      return sum;
    });
    contrasts.slice(1).forEach((contrast, index) => {
      expect(contrast).toBeLessThan((contrasts[index] ?? 0) * 0.97);
    });
    for (const picture of room.levels) expect(picture.every((value) => value > 0)).toBe(true);
  });

  it('lights a dull surface with everything in front of it', () => {
    for (const facing of directions.filter((_, index) => index % 100 === 0)) {
      let sum = 0;
      eachPixel(0, (way, share, light) => {
        sum += 4 * Math.max(dot(way, facing), 0) * share * grey(light);
      });
      // Nine numbers cannot say it more exactly.
      expect(Math.abs(grey(lightOn(facing)) / sum - 1)).toBeLessThan(0.1);
    }
  });

  it('packs a colour into four bytes', () => {
    const unpacked = (word: number): Vec3 => {
      const scale = 2 ** ((word >>> 27) - 24);
      return [(word & 511) * scale, ((word >>> 9) & 511) * scale, ((word >>> 18) & 511) * scale];
    };
    const colors: Vec3[] = [
      [0, 0, 0],
      [1, 1, 1],
      [3.2, 0.1, 0.02],
      // One more and the red number would no longer fit.
      [0.9999, 0.5, 0.25],
      [0.0003, 0.0002, 0.0001],
    ];
    for (const color of colors) {
      const back = unpacked(packed(...color));
      const largest = Math.max(...color, 2 ** -16);
      back.forEach((value, channel) => {
        expect(Math.abs(value - (color[channel] ?? 0))).toBeLessThanOrEqual(largest / 256);
      });
    }
  });
});
