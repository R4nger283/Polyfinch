import { ExternalTexture } from 'three';

import {
  CoreError,
  type CoreSession,
  type ImageId,
  type ImageInfo,
  type Texture,
} from '../session';
import { decodePicture } from './decode';

/**
 * The pictures on surfaces, in two stacks on the graphics card: pictures of the same size, one
 * above the other. A shader can take any of them, so an object with many pictures is still drawn
 * with one command. How they are repeated and turned says the table of the colours (`paints.ts`).
 *
 * In a stack every picture takes as much room as the largest one. So the small ones, like the
 * ready-made patterns, have a stack of their own: next to a photo each would take 22 MB.
 */
export interface TextureStacks {
  /** For the shaders: the stack of the small pictures. Null while there is none. */
  readonly pictures: { value: ExternalTexture | null };
  readonly largePictures: { value: ExternalTexture | null };
  /**
   * The place of a picture in its stack, with `FIRST_LARGE` added in that of the large ones; null
   * as long as it is not there. `isNumbers`: not its colours are meant, but the numbers that stand
   * in it, like how rough something is.
   */
  layerOf(image: ImageId, isNumbers?: boolean): number | null;
  /**
   * Fetches what the materials show and forgets everything else. `changedImages` are read again:
   * after undoing, the same id can stand for another picture. Whenever something has arrived,
   * `onChange` is called.
   */
  sync(session: CoreSession, changedImages: Iterable<ImageId>): void;
  /** Whether something is still on its way. */
  isLoading(): boolean;
  /** Forgets everything, also after the graphics card has. */
  clear(): void;
}

type Calls = 'createTexture' | 'deleteTexture' | 'bindTexture' | 'getParameter' | 'getExtension';
type Writes = 'texStorage3D' | 'texSubImage3D' | 'texParameteri' | 'generateMipmap';
type Kinds = 'TEXTURE_2D_ARRAY' | 'TEXTURE_BINDING_2D_ARRAY' | 'RGBA8' | 'RGBA' | 'UNSIGNED_BYTE';
type Ways = 'TEXTURE_MIN_FILTER' | 'TEXTURE_MAG_FILTER' | 'LINEAR_MIPMAP_LINEAR' | 'LINEAR';
/** What this needs of WebGL. */
export type StackMemory = Pick<
  WebGL2RenderingContext,
  Calls | Writes | Kinds | Ways | 'MAX_TEXTURE_SIZE' | 'MAX_ARRAY_TEXTURE_LAYERS'
>;

/** Turns the bytes of a file into so many pixels on each side; the unit tests bring their own. */
type Decode = (
  bytes: Uint8Array<ArrayBuffer>,
  info: ImageInfo,
  side: number,
  isNumbers: boolean,
) => Promise<ImageBitmap>;

export interface TextureOptions {
  gl: StackMemory;
  onChange(): void;
  onProblem(error: CoreError): void;
  decode?: Decode;
}

/** The largest side of a layer: more is seldom seen, and one of them takes 22 MB. */
export const LARGEST = 2048;
const SMALLEST = 64;
/** From here on it goes in steps; doubling would take four times the room for a few pixels more. */
const STEP = 256;
/** A picture whose longer side has more pixels is a large one. */
const MOST_SMALL = 512;
/** More than there can be of the small ones. */
export const FIRST_LARGE = 4096;
/** The stacks take no more than this. With many pictures each is a little smaller. */
const MOST_BYTES = { small: 32 * 1024 * 1024, large: 160 * 1024 * 1024 };
/** Four numbers for a pixel, and a third more for the smaller copies. */
const BYTES_PER_PIXEL = (4 * 4) / 3;
const MOST_ANISOTROPY = 8;
/**
 * While many pictures arrive, those that are there are shown this often. Each time the smaller
 * copies of all of them are made, which takes long without a graphics card.
 */
const SHOW_EVERY_MS = 300;

const longestSide = ({ pixels }: ImageInfo) => Math.max(...pixels);

/** A picture in the way in which it is read. One that is needed in both ways is there twice. */
interface Sheet {
  image: ImageId;
  isNumbers: boolean;
}
const keyOf = ({ image, isNumbers }: Sheet) => 2 * image + Number(isNumbers);

/** All that belong to it. */
function sheetsOf({ image, maps }: Texture): Sheet[] {
  const all = (ids: (ImageId | undefined)[], isNumbers: boolean) =>
    ids.flatMap((id) => (id === undefined ? [] : [{ image: id, isNumbers }]));
  return [
    ...all([image, maps?.glow], false),
    ...all([maps?.roughness, maps?.metallic, maps?.bumps], true),
  ];
}

const powerOfTwo = (atLeast: number) => 2 ** Math.ceil(Math.log2(Math.max(atLeast, 1)));

/** 1, 2, 3, 4, 6, 8, 12 and so on: with a little to spare, not every new one needs a new stack. */
function roomFor(count: number) {
  const room = powerOfTwo(count);
  return room > 2 && count <= room * 0.75 ? room * 0.75 : room;
}

const sideFor = (pixels: number) =>
  pixels > STEP ? STEP * Math.ceil(pixels / STEP) : powerOfTwo(Math.max(pixels, SMALLEST));

/** How large the layers have to be for these pictures, and how many there are. */
export function sizeOfStack(
  images: readonly ImageInfo[],
  { side: longest, layers, bytes }: { side: number; layers: number; bytes: number },
) {
  const room = Math.min(roomFor(images.length), layers);
  let side = Math.min(sideFor(Math.max(...images.map(longestSide))), LARGEST, longest);
  while (side > SMALLEST && side * side * room * BYTES_PER_PIXEL > bytes) {
    side = side > STEP ? side - STEP : side / 2;
  }
  return { side, room };
}

interface Stack {
  side: number;
  room: number;
  memory: WebGLTexture | null;
  /** Of every sheet, by its key. */
  layers: Map<number, number>;
  /** Those that have just arrived: without their smaller copies nobody may look at them. */
  fresh: Map<number, number>;
}

export function createTextureStacks(options: TextureOptions): TextureStacks {
  const small = createKeeper(options, MOST_BYTES.small);
  const large = createKeeper(options, MOST_BYTES.large);
  return {
    pictures: small.pictures,
    largePictures: large.pictures,
    layerOf(image, isNumbers = false) {
      const key = keyOf({ image, isNumbers });
      const layer = large.layerOf(key);
      return layer === undefined ? (small.layerOf(key) ?? null) : FIRST_LARGE + layer;
    },
    sync(session, changedImages) {
      const infos = new Map(session.images().map((info) => [info.id, info]));
      const isLarge = ({ image }: Sheet) => {
        const info = infos.get(image);
        return info !== undefined && longestSide(info) > MOST_SMALL;
      };
      const textures = session.materials().flatMap(({ look }) => look.texture ?? []);
      const sheets = textures.flatMap(sheetsOf);
      const changed = [...changedImages];
      small.sync(
        session,
        sheets.filter((sheet) => !isLarge(sheet)),
        changed,
      );
      large.sync(session, sheets.filter(isLarge), changed);
    },
    isLoading: () => small.isLoading() || large.isLoading(),
    clear() {
      small.clear();
      large.clear();
    },
  };
}

/** Looks after one of the stacks. */
interface Keeper extends Pick<TextureStacks, 'pictures' | 'isLoading' | 'clear'> {
  layerOf(key: number): number | undefined;
  /** `sheets` are all that belong into it, some of them perhaps twice. */
  sync(session: CoreSession, sheets: readonly Sheet[], changedImages: readonly ImageId[]): void;
}

function createKeeper(options: TextureOptions, mostBytes: number): Keeper {
  const { gl } = options;
  const decode = options.decode ?? decodeSquare;
  const pictures: { value: ExternalTexture | null } = { value: null };
  /** By their keys. Each is an object of its own, which tells two pictures with the same id apart. */
  const wanted = new Map<number, Sheet & { isDamaged: boolean; hasNoRoom: boolean }>();
  /** Said once, until there is room for all again. */
  let hasSaidTooMany = false;
  let shown: Stack | null = null;
  /** Takes the place of the one that is shown as soon as everything is in there. */
  let next: Stack | null = null;
  let isBusy = false;

  /** Three.js remembers what is bound; it finds everything as it was. */
  function withBound(memory: WebGLTexture | null, work: () => void) {
    const inUse = gl.getParameter(gl.TEXTURE_BINDING_2D_ARRAY) as WebGLTexture | null;
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, memory);
    work();
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, inUse);
  }

  function createStack({ side, room }: { side: number; room: number }): Stack {
    const memory = gl.createTexture();
    const kind = gl.TEXTURE_2D_ARRAY;
    withBound(memory, () => {
      // Empty layers let everything through.
      const sizes = Math.floor(Math.log2(side)) + 1;
      gl.texStorage3D(kind, sizes, gl.RGBA8, side, side, room);
      gl.texParameteri(kind, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
      gl.texParameteri(kind, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      const sharper = gl.getExtension('EXT_texture_filter_anisotropic');
      if (!sharper) return;
      const most = gl.getParameter(sharper.MAX_TEXTURE_MAX_ANISOTROPY_EXT) as number;
      const { TEXTURE_MAX_ANISOTROPY_EXT: name } = sharper;
      gl.texParameteri(kind, name, Math.min(most, MOST_ANISOTROPY));
    });
    return { side, room, memory, layers: new Map(), fresh: new Map() };
  }

  function show(stack: Stack | null) {
    if (shown && shown !== stack) gl.deleteTexture(shown.memory);
    shown = stack;
    pictures.value = stack && new ExternalTexture(stack.memory);
  }

  function dropNext() {
    if (next) gl.deleteTexture(next.memory);
    next = null;
  }

  function put(stack: Stack, key: number, bitmap: ImageBitmap) {
    const used = new Set([...stack.layers.values(), ...stack.fresh.values()]);
    const layer = Array.from({ length: stack.room }, (_, at) => at).find((at) => !used.has(at));
    if (layer === undefined) return;
    const { side } = stack;
    withBound(stack.memory, () => {
      const kind = gl.TEXTURE_2D_ARRAY;
      const place = [0, 0, layer, side, side, 1] as const;
      gl.texSubImage3D(kind, 0, ...place, gl.RGBA, gl.UNSIGNED_BYTE, bitmap);
    });
    stack.fresh.set(key, layer);
  }

  /** From now on what has arrived can be shown. */
  function finish(stack: Stack | null) {
    if (!stack || stack.fresh.size === 0) return;
    withBound(stack.memory, () => {
      gl.generateMipmap(gl.TEXTURE_2D_ARRAY);
    });
    for (const [key, layer] of stack.fresh) stack.layers.set(key, layer);
    stack.fresh.clear();
  }

  function report(code: 'damagedOnSurface' | 'tooManyOnSurfaces', cause?: unknown, most = 0) {
    const problem = new CoreError(`image.${code}`, `error.image.${code}`, { count: most });
    problem.cause = cause;
    options.onProblem(problem);
  }

  /** One after another: decoding takes far more memory than what is kept in the end. */
  async function fetchAll(session: CoreSession) {
    if (isBusy) return;
    isBusy = true;
    let hasTried = false;
    let shownAt = performance.now();
    for (;;) {
      const stack = next ?? shown;
      const isMissing = (key: number) => !stack?.layers.has(key) && !stack?.fresh.has(key);
      const missing = [...wanted].find(
        ([key, { isDamaged, hasNoRoom }]) => !isDamaged && !hasNoRoom && isMissing(key),
      );
      if (!stack || !missing) break;
      const [key, sheet] = missing;
      if (stack.layers.size + stack.fresh.size >= stack.room) {
        sheet.hasNoRoom = true;
        if (!hasSaidTooMany) report('tooManyOnSurfaces', undefined, stack.room);
        hasSaidTooMany = true;
        continue;
      }
      hasTried = true;
      try {
        const info = session.images().find(({ id }) => id === sheet.image);
        // Removed meanwhile; the next `sync` will say so.
        if (!info) {
          wanted.delete(key);
          continue;
        }
        const bytes = session.imageBytes(sheet.image);
        const bitmap = await decode(bytes, info, stack.side, sheet.isNumbers);
        if (wanted.get(key) === sheet && stack === (next ?? shown)) put(stack, key, bitmap);
        bitmap.close();
      } catch (cause) {
        sheet.isDamaged = true;
        if (wanted.get(key) === sheet) report('damagedOnSurface', cause);
      }
      if (next || performance.now() - shownAt < SHOW_EVERY_MS) continue;
      finish(shown);
      options.onChange();
      shownAt = performance.now();
    }
    isBusy = false;
    finish(next ?? shown);
    if (next) {
      show(next);
      next = null;
    }
    // Also if nothing has come of it: somebody may be waiting until all is there.
    if (hasTried) options.onChange();
  }

  function clear() {
    wanted.clear();
    dropNext();
    show(null);
  }

  return {
    pictures,
    layerOf: (key) => shown?.layers.get(key),
    sync(session, all, changedImages) {
      const sheets = new Map(all.map((sheet) => [keyOf(sheet), sheet]));
      const forget = (key: number) => {
        wanted.delete(key);
        for (const stack of [shown, next]) {
          stack?.layers.delete(key);
          stack?.fresh.delete(key);
        }
      };
      for (const image of changedImages) {
        for (const isNumbers of [false, true]) forget(keyOf({ image, isNumbers }));
      }
      for (const key of [...wanted.keys()]) if (!sheets.has(key)) forget(key);
      if (sheets.size === 0) {
        if (shown) clear();
        return;
      }
      for (const [key, sheet] of sheets) {
        const known = wanted.get(key);
        // Others may have made room for it.
        if (known) known.hasNoRoom = false;
        else wanted.set(key, { ...sheet, isDamaged: false, hasNoRoom: false });
      }
      const known = new Map(session.images().map((info) => [info.id, info]));
      const infos = [...sheets.values()].flatMap(({ image }) => known.get(image) ?? []);
      const limit = (name: number) => gl.getParameter(name) as number;
      const size = sizeOfStack(infos, {
        side: limit(gl.MAX_TEXTURE_SIZE),
        layers: Math.min(limit(gl.MAX_ARRAY_TEXTURE_LAYERS), FIRST_LARGE),
        bytes: mostBytes,
      });
      if (sheets.size <= size.room) hasSaidTooMany = false;
      const stack = next ?? shown;
      if (!stack || stack.side < size.side || stack.room < size.room) {
        dropNext();
        const larger = createStack(size);
        if (shown) next = larger;
        else show(larger);
      }
      void fetchAll(session);
    },
    isLoading: () => isBusy,
    clear,
  };
}

/** Holes in it say nothing about its numbers, and no colours of a screen are meant. */
export const AS_NUMBERS = { premultiplyAlpha: 'none', colorSpaceConversion: 'none' } as const;

/** All layers are squares; the shader stretches each picture back. */
function decodeSquare(
  bytes: Uint8Array<ArrayBuffer>,
  info: ImageInfo,
  side: number,
  isNumbers: boolean,
) {
  const [width, height] = info.pixels;
  const way: ImageBitmapOptions = isNumbers ? AS_NUMBERS : {};
  if (width === side && height === side) return decodePicture(bytes, info, way);
  const resize = { resizeWidth: side, resizeHeight: side, resizeQuality: 'high' as const };
  return decodePicture(bytes, info, { ...way, ...resize });
}
