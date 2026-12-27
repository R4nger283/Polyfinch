/** Colours as people mix them: which one, how strong, and how bright. */
export interface Shade {
  /** Around the circle of colours, from 0 (red) through green and blue back to 360. */
  hue: number;
  /** 0 is grey, 1 as strong as it gets. */
  strength: number;
  /** 0 is black. */
  brightness: number;
}

/** Like `#d0342c`. Greys have no hue of their own: then it is 0. */
export function shadeOf(color: string): Shade {
  const number = Number.parseInt(color.slice(1), 16);
  const [red, green, blue] = [number >> 16, (number >> 8) & 255, number & 255];
  const most = Math.max(red, green, blue);
  const range = most - Math.min(red, green, blue);
  let sixth = 0;
  if (range > 0) {
    if (most === red) sixth = ((green - blue) / range + 6) % 6;
    else if (most === green) sixth = (blue - red) / range + 2;
    else sixth = (red - green) / range + 4;
  }
  return { hue: 60 * sixth, strength: most > 0 ? range / most : 0, brightness: most / 255 };
}

export function colorOf({ hue, strength, brightness }: Shade): string {
  const part = (offset: number) => {
    const place = (offset + hue / 60) % 6;
    const less = strength * Math.max(0, Math.min(place, 4 - place, 1));
    const value = Math.round(255 * brightness * (1 - less));
    return value.toString(16).padStart(2, '0');
  };
  return `#${part(5)}${part(3)}${part(1)}`;
}

/** What somebody has typed or pasted, with or without `#`, also in short: `fa0`. */
export function readColor(text: string): string | null {
  const digits = text.trim().replace(/^#/, '').toLowerCase();
  if (/^[0-9a-f]{6}$/.test(digits)) return `#${digits}`;
  return /^[0-9a-f]{3}$/.test(digits) ? `#${digits.replace(/./g, '$&$&')}` : null;
}
