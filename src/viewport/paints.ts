import {
  DataTexture,
  NearestFilter,
  RGBAFormat,
  UnsignedByteType,
  type Object3D,
  type ShaderMaterial,
} from 'three';

import type { MaterialInfo, MaterialLook, Palette } from '../session';

/**
 * The materials of everything in one small table on the graphics card. A vertex knows only its slot,
 * and an object where its colours begin: so an object of many colours is drawn with one command, and
 * objects of the same shape are drawn together whatever their colours are.
 */
export interface Paints {
  /** For the shaders. The table is another one as soon as it needs more room. */
  readonly table: { value: DataTexture };
  /** What there is from now on. All places are new ones. */
  set(materials: readonly MaterialInfo[], palettes: Iterable<Palette>): void;
  /** Where the colours of an object with this palette begin. */
  placeOf(palette: Palette): number;
  dispose(): void;
}

/** The place of an object that looks like the theme says, whatever its slots are. */
export const PLAIN = -1;
/** Texels in a row of the table. */
const WIDTH = 256;
const CHANNELS = 4;
/** Texels of a colour: itself, what it is like, its own light, and one to spare. */
const PARTS = 4;
const BYTES = PARTS * CHANNELS;
/** The strongest own light. */
const MAX_GLOW = 100;

/**
 * `ownColor(first, usual)` for the vertex shader: the colour of this vertex in an object whose
 * colours begin at `first`. Slots without a material are transparent in the table.
 */
export const PAINT_SHADER = /* glsl */ `
  /** Missing in shapes whose faces all have the first one. */
  attribute float slot;
  uniform highp sampler2D paints;

  vec4 paintAt(float first, int part) {
    int texel = ${String(PARTS)} * int(first + slot + 0.5) + part;
    return texelFetch(paints, ivec2(texel % ${String(WIDTH)}, texel / ${String(WIDTH)}), 0);
  }
  vec3 ownColor(float first, vec3 usual) {
    if (first < 0.0) return usual;
    vec4 paint = paintAt(first, 0);
    return mix(usual, paint.rgb, paint.a);
  }
`;

/**
 * The same for shaders that show more than the colour: `ownTraits(first)` is how metallic, rough
 * and transparent it is, and `ownGlow(first)` its own light, which is linear.
 */
export const TRAIT_SHADER = /* glsl */ `
  /** Like dry clay. */
  const vec3 USUAL_TRAITS = vec3(0.0, 0.8, 0.0);

  /** From the numbers of the screen to light. */
  vec3 toLinear(vec3 color) {
    vec3 bright = pow((color + 0.055) / 1.055, vec3(2.4));
    return mix(color / 12.92, bright, step(0.04045, color));
  }
  vec3 ownTraits(float first) {
    if (first < 0.0) return USUAL_TRAITS;
    return mix(USUAL_TRAITS, paintAt(first, 1).rgb, paintAt(first, 0).a);
  }
  vec3 ownGlow(float first) {
    if (first < 0.0) return vec3(0.0);
    vec4 light = paintAt(first, 2);
    return toLinear(light.rgb) * (light.a * light.a * ${String(MAX_GLOW)}.0);
  }
`;

function createTable(rows: number): DataTexture {
  const numbers = new Uint8Array(rows * WIDTH * CHANNELS);
  const table = new DataTexture(numbers, WIDTH, rows, RGBAFormat, UnsignedByteType);
  // Our shaders write the numbers of the colours to the screen as they are.
  table.magFilter = NearestFilter;
  table.minFilter = NearestFilter;
  table.needsUpdate = true;
  return table;
}

/** Red, green and blue as numbers up to 255. */
function bytesOf(color: string): [number, number, number] {
  const number = Number.parseInt(color.slice(1), 16);
  return [number >> 16, (number >> 8) & 255, number & 255];
}

/** Nothing of a slot without a material counts. */
const NO_TEXELS = new Array<number>(BYTES).fill(0);
const share = (value: number) => Math.round(255 * value);

function texelsOf({ color, glowColor, ...look }: MaterialLook): number[] {
  // The root, so that also a faint light has steps enough.
  const glow = share(Math.sqrt(look.glow / MAX_GLOW));
  return [
    ...[...bytesOf(color), 255],
    ...[share(look.metallic), share(look.roughness), share(look.transparency), 0],
    ...[...bytesOf(glowColor ?? color), glow],
    ...[0, 0, 0, 0],
  ];
}

export function createPaints(): Paints {
  const table = { value: createTable(1) };
  const places = new Map<string, number>();
  const nameOf = (palette: Palette) => palette.join();

  function makeRoom(count: number) {
    const { height } = table.value.image;
    const rows = Math.ceil(count / WIDTH);
    if (rows <= height) return;
    table.value.dispose();
    table.value = createTable(2 ** Math.ceil(Math.log2(rows)));
  }

  return {
    table,
    set(materials, palettes) {
      places.clear();
      if (materials.length === 0) return;
      const texels = new Map(materials.map(({ id, look }) => [id, texelsOf(look)]));
      const all: (number | null)[] = [];
      for (const palette of palettes) {
        const name = nameOf(palette);
        if (palette.length === 0 || places.has(name)) continue;
        places.set(name, all.length);
        for (const material of palette) all.push(material);
      }
      makeRoom(all.length * PARTS);
      const { data } = table.value.image as { data: Uint8Array };
      let isChanged = false;
      all.forEach((material, place) => {
        const paint = (material === null ? null : texels.get(material)) ?? NO_TEXELS;
        paint.forEach((value, byte) => {
          const at = BYTES * place + byte;
          isChanged ||= data[at] !== value;
          data[at] = value;
        });
      });
      // While something is moved nothing has to be sent.
      if (isChanged) table.value.needsUpdate = true;
    },
    placeOf: (palette) => (palette.length === 0 ? PLAIN : (places.get(nameOf(palette)) ?? PLAIN)),
    dispose() {
      table.value.dispose();
    },
  };
}

/**
 * Lets this one be drawn with the colours that begin at `userData.paint` of `owner`. All objects
 * share their materials, so that is said right before each of them.
 */
export function drawFrom(shape: Object3D, owner: Object3D = shape): void {
  shape.onBeforeRender = (_renderer, _scene, _eye, _geometry, material) => {
    const { uniforms } = material as Partial<ShaderMaterial>;
    const first = (owner.userData as { paint?: number }).paint ?? PLAIN;
    if (!uniforms?.firstPaint || uniforms.firstPaint.value === first) return;
    uniforms.firstPaint.value = first;
    (material as ShaderMaterial).uniformsNeedUpdate = true;
  };
}
