import {
  DataTexture,
  FloatType,
  NearestFilter,
  RGBAFormat,
  UnsignedByteType,
  type Object3D,
  type ShaderMaterial,
} from 'three';

import type { ImageId, MaterialId, MaterialInfo, MaterialLook, Palette, Texture } from '../session';

/**
 * The materials of everything in one small table on the graphics card. A vertex knows only its slot,
 * and an object where its colours begin: so an object of many colours is drawn with one command, and
 * objects of the same shape are drawn together whatever their colours are.
 */
export interface Paints {
  /** For the shaders. The table is another one as soon as it needs more room. */
  readonly table: { value: DataTexture };
  /** The same for the pictures on them. */
  readonly placements: { value: DataTexture };
  /** Whether something shows a picture that is there. */
  showsPictures(): boolean;
  /** Whether it also has one for bumps, roughness and the like. */
  showsMaps(): boolean;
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
/**
 * Texels that say how a picture lies: two rows of a matrix, and behind the first its layer. The
 * last one has the layers of the further pictures.
 */
const PLACEMENT_PARTS = 3;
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

/** From the numbers of the screen to light, and back. */
export const LINEAR_SHADER = /* glsl */ `
  vec3 toLinear(vec3 color) {
    vec3 bright = pow((color + 0.055) / 1.055, vec3(2.4));
    return mix(color / 12.92, bright, step(0.04045, color));
  }
  vec3 toScreen(vec3 light) {
    vec3 bright = 1.055 * pow(max(light, 0.0), vec3(1.0 / 2.4)) - 0.055;
    return mix(light * 12.92, bright, step(0.0031308, light));
  }
`;

/**
 * The same, behind `LINEAR_SHADER`, for shaders that show more than the colour: `ownTraits(first)`
 * is how metallic, rough and transparent it is, and `ownGlow(first)` its own light, which is linear.
 */
export const TRAIT_SHADER = /* glsl */ `
  /** Like dry clay. */
  const vec3 USUAL_TRAITS = vec3(0.0, 0.8, 0.0);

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

/**
 * For shaders that show pictures: `inPictureOf(first, metres)` is where a place of the surface is in
 * the picture of this vertex, and `layerOf(first)` which one of the stack that is; below 0 if there
 * is none. `mapsOf(first)` are the same for roughness, metal, bumps and its own light.
 */
export const PICTURE_SHADER = /* glsl */ `
  uniform highp sampler2D placements;

  vec4 placementAt(float first, int part) {
    int texel = ${String(PLACEMENT_PARTS)} * int(first + slot + 0.5) + part;
    return texelFetch(placements, ivec2(texel % ${String(WIDTH)}, texel / ${String(WIDTH)}), 0);
  }
  vec2 inPictureOf(float first, vec2 metres) {
    if (first < 0.0) return vec2(0.0);
    vec3 from = vec3(metres, 1.0);
    return vec2(dot(placementAt(first, 0).xyz, from), dot(placementAt(first, 1).xyz, from));
  }
  float layerOf(float first) {
    return first < 0.0 ? -1.0 : placementAt(first, 0).w - 1.0;
  }
  vec4 mapsOf(float first) {
    return first < 0.0 ? vec4(-1.0) : placementAt(first, 2) - 1.0;
  }
`;

/**
 * The numbers for a picture: from metres on the surface to its width and height, from the left and
 * from above. The core does the same when it writes a file (`Texture::place_in_picture`).
 * `layerOf` says where a picture is in the stack; null as long as its colours are not there.
 */
export function placementOf(texture: Texture, layerOf: LayerOf): number[] | null {
  const { image, size, turn, shift, maps } = texture;
  const layer = layerOf(image);
  if (layer === null) return null;
  const [cos, sin] = [Math.cos(turn), Math.sin(turn)];
  const row = (x: number, y: number) => [x, y, 0.5 - x * shift[0] - y * shift[1]];
  const [across, down] = [row(cos / size[0], sin / size[0]), row(sin / size[1], -cos / size[1])];
  const further = (id: ImageId | undefined, isNumbers: boolean) =>
    id === undefined ? 0 : (layerOf(id, isNumbers) ?? -1) + 1;
  const numbers = [maps?.roughness, maps?.metallic, maps?.bumps].map((id) => further(id, true));
  const layers = [...numbers, further(maps?.glow, false)];
  return [...across, layer + 1, ...down, 0, ...layers];
}

function createTable(rows: number, type: typeof FloatType | typeof UnsignedByteType): DataTexture {
  const Numbers = type === FloatType ? Float32Array : Uint8Array;
  const numbers = new Numbers(rows * WIDTH * CHANNELS);
  const table = new DataTexture(numbers, WIDTH, rows, RGBAFormat, type);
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
const NO_TEXELS = new Array<number>(PARTS * CHANNELS).fill(0);
const NO_PICTURE = new Array<number>(PLACEMENT_PARTS * CHANNELS).fill(0);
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

/** Like `TextureStacks.layerOf`. */
type LayerOf = (image: ImageId, isNumbers?: boolean) => number | null;

/** `layerOf` says where a picture is in the stack, if it is there. */
export function createPaints(layerOf: LayerOf = () => null): Paints {
  const table = { value: createTable(1, UnsignedByteType) };
  const placements = { value: createTable(1, FloatType) };
  const places = new Map<string, number>();
  const nameOf = (palette: Palette) => palette.join();
  let showsPictures = false;
  let showsMaps = false;

  /** While something is moved nothing changes, and nothing has to be sent. */
  function write(
    to: { value: DataTexture },
    texelsOfAll: readonly (readonly number[])[],
    parts: number,
  ) {
    const { height } = to.value.image;
    const rows = Math.ceil((texelsOfAll.length * parts) / WIDTH);
    if (rows > height) {
      const type = to === placements ? FloatType : UnsignedByteType;
      to.value.dispose();
      to.value = createTable(2 ** Math.ceil(Math.log2(rows)), type);
    }
    const { data } = to.value.image as { data: Uint8Array | Float32Array };
    let isChanged = false;
    texelsOfAll.forEach((texels, place) => {
      texels.forEach((value, number) => {
        const at = parts * CHANNELS * place + number;
        const before = data[at];
        data[at] = value;
        isChanged ||= data[at] !== before;
      });
    });
    if (isChanged) to.value.needsUpdate = true;
  }

  return {
    table,
    placements,
    showsPictures: () => showsPictures,
    showsMaps: () => showsMaps,
    set(materials, palettes) {
      places.clear();
      showsPictures = false;
      showsMaps = false;
      if (materials.length === 0) return;
      const texels = new Map(materials.map(({ id, look }) => [id, texelsOf(look)]));
      const all: (number | null)[] = [];
      for (const palette of palettes) {
        const name = nameOf(palette);
        if (palette.length === 0 || places.has(name)) continue;
        places.set(name, all.length);
        for (const material of palette) all.push(material);
      }
      const inTable = <T>(of: ReadonlyMap<MaterialId, T>, none: T) =>
        all.map((material) => (material === null ? none : (of.get(material) ?? none)));
      write(table, inTable(texels, NO_TEXELS), PARTS);
      const pictures = new Map<MaterialId, number[]>();
      for (const { id, look } of materials) {
        const placement = look.texture ? placementOf(look.texture, layerOf) : null;
        if (placement) pictures.set(id, placement);
      }
      showsPictures = pictures.size > 0;
      showsMaps = [...pictures.values()].some((numbers) => numbers.slice(-CHANNELS).some(Boolean));
      if (showsPictures) write(placements, inTable(pictures, NO_PICTURE), PLACEMENT_PARTS);
    },
    placeOf: (palette) => (palette.length === 0 ? PLAIN : (places.get(nameOf(palette)) ?? PLAIN)),
    dispose() {
      placements.value.dispose();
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
