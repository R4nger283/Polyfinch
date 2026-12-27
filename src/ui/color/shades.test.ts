import { describe, expect, it } from 'vitest';

import { readyColors } from './readyColors';
import { colorOf, readColor, shadeOf } from './shades';

describe('shades', () => {
  it('knows the colours that everybody knows', () => {
    expect(shadeOf('#ff0000')).toEqual({ hue: 0, strength: 1, brightness: 1 });
    expect(shadeOf('#00ff00')).toEqual({ hue: 120, strength: 1, brightness: 1 });
    expect(shadeOf('#0000ff')).toEqual({ hue: 240, strength: 1, brightness: 1 });
    expect(shadeOf('#000000')).toEqual({ hue: 0, strength: 0, brightness: 0 });
    expect(shadeOf('#808080')).toEqual({ hue: 0, strength: 0, brightness: 128 / 255 });
    expect(colorOf({ hue: 60, strength: 1, brightness: 1 })).toBe('#ffff00');
    expect(colorOf({ hue: 360, strength: 1, brightness: 1 })).toBe('#ff0000');
    expect(colorOf({ hue: 200, strength: 0, brightness: 1 })).toBe('#ffffff');
  });

  it('gives back every colour as it was', () => {
    // Every number of red, green and blue is there, and all of their orders of size.
    for (let number = 0; number < 0x1000000; number += 4099) {
      const color = `#${number.toString(16).padStart(6, '0')}`;
      expect(colorOf(shadeOf(color))).toBe(color);
    }
    for (const { color } of readyColors) expect(colorOf(shadeOf(color))).toBe(color);
  });

  it('reads what people paste', () => {
    expect(readColor(' #D0342C ')).toBe('#d0342c');
    expect(readColor('d0342c')).toBe('#d0342c');
    expect(readColor('fa0')).toBe('#ffaa00');
    for (const text of ['', '#', 'red', '#12345', '#1234567', '#12345g']) {
      expect(readColor(text)).toBeNull();
    }
  });
});
