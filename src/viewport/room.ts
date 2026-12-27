/**
 * The light of the material view: a small photo studio of which only the lights exist. Everything
 * is worked out from a few numbers, in a few milliseconds, so that nothing has to be loaded.
 *
 * What a surface mirrors is read from a picture of the studio, one blurred copy of it for every
 * degree of roughness. That costs the same for one light and for ten.
 */
import { cross, normalized, type Vec3 } from './vectors';

/** A bright rectangle, as seen from the middle of the studio. */
interface Lamp {
  /** Where it hangs. Z is up, and the viewer mostly stands at the front, towards -Y. */
  towards: Vec3;
  /** Half its width and height, for a distance of 1. */
  half: readonly [number, number];
  /** 1 is a white wall in good light. */
  color: Vec3;
}

/** Together they give the six sides of a box the same order of brightness as the solid view. */
const lamps: readonly Lamp[] = [
  // Above the viewer, a little to the right: most of the light.
  { towards: [0.2, -0.66, 0.82], half: [0.62, 0.4], color: [3.2, 3.1, 2.95] },
  // Narrow and tall, for a long streak on everything round.
  { towards: [0.96, 0.02, 0.24], half: [0.13, 0.75], color: [1.6, 1.6, 1.64] },
  // Behind the model: it draws a bright rim around it.
  { towards: [-0.62, 0.74, 0.5], half: [0.5, 0.3], color: [1.2, 1.28, 1.4] },
  { towards: [-0.93, -0.36, 0.12], half: [0.2, 0.45], color: [0.7, 0.74, 0.82] },
];

/**
 * The studio itself from the floor to the ceiling: the height of a direction, and how bright it is
 * there. The floor is lit all around but not below the model. The dark line where it meets the
 * wall is what lets one tell metal from grey plastic.
 */
const walls: readonly (readonly [height: number, light: number])[] = [
  [-1, 0.07],
  [-0.75, 0.18],
  [-0.35, 0.4],
  [-0.12, 0.38],
  [0.02, 0.14],
  [0.2, 0.25],
  [0.6, 0.35],
  [1, 0.46],
];

/** The sides of the pictures in pixels. The first is for a mirror, the last for something dull. */
export const ROOM_SIZES = [64, 32, 16, 8, 4] as const;

export interface Room {
  /**
   * A picture for each of `ROOM_SIZES`: the six sides of a cube around the studio one after the
   * other, in the order of WebGL (+X, -X, +Y, -Y, +Z, -Z). Three numbers for a pixel, red, green
   * and blue.
   */
  levels: readonly Float32Array[];
  /**
   * What dull surfaces make of all light together: for a direction [x, y, z] the sum of these
   * colours times 1, x, y, z, xy, yz, 3zz - 1, xz and xx - yy.
   */
  glow: readonly Vec3[];
}

export function createRoom(): Room {
  const last = ROOM_SIZES.length - 1;
  const waves = wavesOfWalls();
  const pixels = ROOM_SIZES.map(pixelsOf);
  const levels = ROOM_SIZES.map((size, level) => {
    // 0 is for a mirror and 1 for something dull; the same number that a material has.
    const roughness = level / last;
    const light = wallsSeenBy(roughness, waves);
    return pictureOf(pixels[level] ?? new Float32Array(), size, roughness, light);
  });
  return { levels, glow: glowOf(pixels[0] ?? new Float32Array(), levels[0] ?? new Float32Array()) };
}

/** The direction of a place on a side of the cube; the places go from -1 to 1. */
export function directionOf(side: number, s: number, t: number): Vec3 {
  if (side === 0) return [1, -t, -s];
  if (side === 1) return [-1, -t, s];
  if (side === 2) return [s, 1, t];
  if (side === 3) return [s, -1, -t];
  if (side === 4) return [s, -t, 1];
  return [-s, -t, -1];
}

/** Four numbers for each pixel: its direction, and the part of all directions that it covers. */
function pixelsOf(size: number): Float32Array {
  const pixels = new Float32Array(size * size * 6 * 4);
  const pixel = 2 / size;
  for (let at = 0, index = 0; at < pixels.length; at += 4, index += 1) {
    const s = ((index % size) + 0.5) * pixel - 1;
    const t = ((Math.floor(index / size) % size) + 0.5) * pixel - 1;
    const [x, y, z] = directionOf(Math.floor(index / (size * size)), s, t);
    const away = 1 / Math.sqrt(1 + s * s + t * t);
    pixels[at] = x * away;
    pixels[at + 1] = y * away;
    pixels[at + 2] = z * away;
    pixels[at + 3] = (pixel * pixel * away * away * away) / (4 * Math.PI);
  }
  return pixels;
}

function pictureOf(
  pixels: Float32Array,
  size: number,
  roughness: number,
  light: Float32Array,
): Float32Array {
  const picture = new Float32Array((pixels.length / 4) * 3);
  for (let at = 0, from = 0; at < picture.length; at += 3, from += 4) {
    const height = pixels[from + 2] ?? 0;
    const place = ((height + 1) / 2) * (light.length - 1);
    const below = Math.min(Math.floor(place), light.length - 2);
    const [lower, upper] = [light[below] ?? 0, light[below + 1] ?? 0];
    const here = lower + (upper - lower) * (place - below);
    // Cool from above, warm from below.
    picture[at] = here * (1 - 0.02 * height);
    picture[at + 1] = here;
    picture[at + 2] = here * (1 + 0.03 * height);
  }
  for (const lamp of lamps) addLamp(lamp, pixels, size, roughness, picture);
  return picture;
}

/**
 * The light of the walls taken apart into waves around the studio, the longest first. In a dull
 * surface each gets weaker by an amount of its own.
 */
function wavesOfWalls(): number[] {
  const steps = 512;
  const waves = new Array<number>(37).fill(0);
  for (let step = 0; step < steps; step += 1) {
    const height = ((step + 0.5) / steps) * 2 - 1;
    const light = lightAt(height) / steps;
    eachWave(waves.length, height, (wave, value) => {
      waves[wave] = (waves[wave] ?? 0) + (2 * wave + 1) * value * light;
    });
  }
  return waves;
}

/** The light of the walls at heights from -1 to 1, as a surface of this roughness sees it. */
function wallsSeenBy(roughness: number, waves: readonly number[]): Float32Array {
  const steps = 128;
  const alpha = roughness * roughness;
  // A little is left even in a mirror: the shortest waves would show as rings.
  const spread = Math.max((0.33 * alpha) / (1 + 0.63 * alpha), 0.004);
  const left = waves.map((strength, wave) => strength * Math.exp(-wave * (wave + 1) * spread));
  return Float32Array.from({ length: steps + 1 }, (_, step) => {
    let sum = 0;
    eachWave(left.length, (step / steps) * 2 - 1, (wave, value) => {
      sum += (left[wave] ?? 0) * value;
    });
    return sum;
  });
}

/** What the first waves are at this height (the polynomials of Legendre). */
function eachWave(count: number, height: number, visit: (wave: number, value: number) => void) {
  let before = 0;
  let now = 1;
  for (let wave = 0; wave < count; wave += 1) {
    visit(wave, now);
    const next = ((2 * wave + 1) * height * now - wave * before) / (wave + 1);
    before = now;
    now = next;
  }
}

function lightAt(height: number): number {
  const above = Math.max(
    walls.findIndex(([place]) => place >= height),
    1,
  );
  const [from = [0, 0], to = [1, 0]] = walls.slice(above - 1, above + 1);
  const way = (height - from[0]) / (to[0] - from[0]);
  return from[1] + (to[1] - from[1]) * way * way * (3 - 2 * way);
}

function addLamp(
  lamp: Lamp,
  pixels: Float32Array,
  size: number,
  roughness: number,
  picture: Float32Array,
) {
  const middle = normalized(lamp.towards);
  const right = normalized(cross([0, 0, 1], middle));
  const up = cross(middle, right);
  const [width, height] = lamp.half;
  // How far the surface scatters it was found by comparing with the exact sum (GGX). It never gets
  // sharper than the pixels can show.
  const softness = Math.hypot(2.5 * roughness * roughness, 1.8 / size) * 0.55;
  const [widest, highest] = [width + 9 * softness, height + 9 * softness];
  const lit: number[] = [];
  const amounts: number[] = [];
  let sum = 0;
  for (let from = 0; from < pixels.length; from += 4) {
    const [x, y, z] = [pixels[from] ?? 0, pixels[from + 1] ?? 0, pixels[from + 2] ?? 0];
    const ahead = x * middle[0] + y * middle[1] + z * middle[2];
    if (ahead <= 0.02) continue;
    const aside = Math.abs(x * right[0] + y * right[1] + z * right[2]) / ahead;
    if (aside > widest) continue;
    const above = Math.abs(x * up[0] + y * up[1] + z * up[2]) / ahead;
    if (above > highest) continue;
    const amount = within(aside, width, softness) * within(above, height, softness);
    sum += amount * (pixels[from + 3] ?? 0);
    lit.push((from / 4) * 3);
    amounts.push(amount);
  }
  // Blurred or not, it stays the same light.
  const scale = shareOf(lamp) / sum;
  lit.forEach((at, index) => {
    const amount = (amounts[index] ?? 0) * scale;
    for (const channel of [0, 1, 2] as const) {
      picture[at + channel] = (picture[at + channel] ?? 0) + lamp.color[channel] * amount;
    }
  });
}

/** 1 well inside of a strip that goes from `-half` to `half`, 0 far away from it. */
const within = (place: number, half: number, softness: number) =>
  1 / (1 + Math.exp((place - half) / softness)) - 1 / (1 + Math.exp((place + half) / softness));

/** The part of all directions behind which there is this lamp. */
function shareOf({ half: [width, height] }: Lamp): number {
  const corner = (width * height) / Math.sqrt(1 + width * width + height * height);
  return Math.atan(corner) / Math.PI;
}

export const glowTerms = (x: number, y: number, z: number) =>
  [1, x, y, z, x * y, y * z, 3 * z * z - 1, x * z, x * x - y * y] as const;

/**
 * For each of the nine: one over the mean of its square, times what is left of it when everything
 * in front of a dull surface lights it.
 */
const GLOW_FACTORS = [1, 2, 2, 2, 15 / 4, 15 / 4, 5 / 16, 15 / 4, 15 / 16] as const;

function glowOf(pixels: Float32Array, picture: Float32Array): Vec3[] {
  const sums = GLOW_FACTORS.map((): Vec3 => [0, 0, 0]);
  for (let from = 0, at = 0; from < pixels.length; from += 4, at += 3) {
    const [x = 0, y = 0, z = 0, share = 0] = pixels.subarray(from, from + 4);
    const terms = glowTerms(x, y, z);
    sums.forEach((sum, index) => {
      const weight = (terms[index] ?? 0) * (GLOW_FACTORS[index] ?? 0) * share;
      sum[0] += (picture[at] ?? 0) * weight;
      sum[1] += (picture[at + 1] ?? 0) * weight;
      sum[2] += (picture[at + 2] ?? 0) * weight;
    });
  }
  return sums;
}

/**
 * A colour in four bytes, as the graphics card reads it. Light is brighter than white, for which
 * one byte each is not enough: the first 9 bits are red, then come green and blue, and the last 5
 * say what all three are multiplied with.
 */
export function packed(red: number, green: number, blue: number): number {
  const brightest = Math.max(red, green, blue, 2 ** -16);
  let exponent = Math.floor(Math.log2(brightest)) + 16;
  // Rounded up to 512 it would not fit into its 9 bits.
  if (Math.round(brightest * 2 ** (24 - exponent)) > 511) exponent += 1;
  const scale = 2 ** (24 - exponent);
  const bits = (value: number) => Math.round(Math.max(value, 0) * scale);
  return (bits(red) | (bits(green) << 9) | (bits(blue) << 18) | (exponent << 27)) >>> 0;
}
