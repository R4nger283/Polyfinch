import { describe, expect, it, vi } from 'vitest';

import type { CoreError, CoreSession, ImageId, ImageInfo, MaterialInfo, Texture } from '../session';
import { createTextureStacks, FIRST_LARGE, sizeOfStack, type StackMemory } from './textures';

const image = (id: ImageId, pixels: [number, number] = [40, 20]): ImageInfo => ({
  ...{ id, format: 'png', pixels, byteCount: 1 },
});

/** The part of WebGL that keeps the pictures: which one is in which layer. */
function stackMemory() {
  const names = {
    ...{ TEXTURE_2D_ARRAY: 1, TEXTURE_BINDING_2D_ARRAY: 2 },
    ...{ MAX_TEXTURE_SIZE: 3, MAX_ARRAY_TEXTURE_LAYERS: 4 },
  };
  const numbers = new Map([
    [names.MAX_TEXTURE_SIZE, 4096],
    [names.MAX_ARRAY_TEXTURE_LAYERS, 4],
  ]);
  const generateMipmap = vi.fn();
  /** That of Three.js, which remembers what is bound. */
  const inUse = {};
  let bound: object | null = inUse;
  const stacks = new Map<object, { side: number; layers: unknown[] }>();
  const gl = {
    ...names,
    getExtension: () => null,
    getParameter: (name: number) => numbers.get(name) ?? bound,
    createTexture: () => ({}),
    deleteTexture(texture: object) {
      stacks.delete(texture);
    },
    bindTexture(_kind: number, texture: object | null) {
      bound = texture;
    },
    texStorage3D(_kind: number, _levels: number, _format: number, side: number, ...more: number[]) {
      const layers = Array.from({ length: more[1] ?? 0 }, () => null);
      if (bound) stacks.set(bound, { side, layers });
    },
    texSubImage3D(...all: unknown[]) {
      const [layer, picture] = [all[4] as number, all[10] as { id: ImageId }];
      const stack = stacks.get(bound ?? {});
      if (stack) stack.layers[layer] = picture.id;
    },
    texParameteri: () => undefined,
    generateMipmap,
  };
  const isLeftAlone = () => bound === inUse;
  return { gl: gl as unknown as StackMemory, stacks, isLeftAlone, generateMipmap };
}

function setUp(images: ImageInfo[], decodes: (id: ImageId) => boolean = () => true) {
  const memory = stackMemory();
  const read: ImageId[] = [];
  const sides: number[] = [];
  /** The pictures that were read as numbers. */
  const numbers: ImageId[] = [];
  const problems: CoreError[] = [];
  const onChange = vi.fn();
  const close = vi.fn();
  let materials: MaterialInfo[] = [];
  const session = {
    images: () => images,
    materials: () => materials,
    imageBytes(id: ImageId) {
      read.push(id);
      return Uint8Array.of(id);
    },
  } as unknown as CoreSession;
  const textures = createTextureStacks({
    gl: memory.gl,
    onChange,
    onProblem: (error) => problems.push(error),
    decode([id = 0], _info, side, isNumbers) {
      sides.push(side);
      if (isNumbers) numbers.push(id);
      if (!decodes(id)) return Promise.reject(new Error('damaged'));
      return Promise.resolve({ id, close } as unknown as ImageBitmap);
    },
  });
  /** From now on the materials show these. */
  const show = async (ids: ImageId[], changed: ImageId[] = [], maps?: Texture['maps']) => {
    materials = ids.map((id) => {
      const texture = { image: id, size: [1, 1] as [number, number], turn: 0, shift: [0, 0], maps };
      const look = { color: '#ffffff', metallic: 0, roughness: 0.5, glow: 0, transparency: 0 };
      return { id, name: {}, look: { ...look, texture }, objects: 1 } as unknown as MaterialInfo;
    });
    textures.sync(session, changed);
    await vi.waitFor(() => {
      expect(textures.isLoading()).toBe(false);
    });
  };
  /** What a shader would find for this picture. */
  const seen = (id: ImageId) => {
    const layer = textures.layerOf(id);
    if (layer === null) return null;
    const isLarge = layer >= FIRST_LARGE;
    const { value } = isLarge ? textures.largePictures : textures.pictures;
    const stack = memory.stacks.get(value?.sourceTexture ?? {});
    return stack?.layers[isLarge ? layer - FIRST_LARGE : layer];
  };
  return { ...memory, textures, show, seen, read, sides, numbers, problems, onChange, close };
}

describe('createTextureStacks', () => {
  it('reads each picture once and says where it is', async () => {
    const { textures, show, seen, read, onChange, close, isLeftAlone } = setUp([
      image(1),
      image(2),
    ]);
    await show([1]);
    expect(seen(1)).toBe(1);
    expect(textures.layerOf(2)).toBeNull();
    onChange.mockClear();
    await show([1, 1]);
    expect(read).toEqual([1]);
    // Whoever hears of a change asks again; that must come to an end.
    expect(onChange).not.toHaveBeenCalled();
    await show([1, 2]);
    expect([seen(1), seen(2)]).toEqual([1, 2]);
    expect(close).toHaveBeenCalledTimes(read.length);
    expect(isLeftAlone()).toBe(true);
  });

  it('keeps showing what is there until a larger stack is full', async () => {
    const { textures, show, seen, stacks } = setUp([image(1), image(2), image(3, [300, 100])]);
    await show([1]);
    const first = textures.pictures.value;
    const growing = show([1, 2, 3]);
    expect(textures.pictures.value).toBe(first);
    expect(seen(1)).toBe(1);
    await growing;
    expect([1, 2, 3].map(seen)).toEqual([1, 2, 3]);
    expect([...stacks.values()].map(({ side }) => side)).toEqual([512]);
  });

  it('keeps small pictures small next to a large one', async () => {
    const { textures, show, seen, stacks, sides } = setUp([
      ...[image(1, [512, 512]), image(2, [512, 512])],
      ...[image(3, [1200, 900]), image(4, [4000, 3000])],
    ]);
    await show([1, 2]);
    const patterns = textures.pictures.value;
    expect(textures.largePictures.value).toBeNull();
    await show([1, 2, 3]);
    expect(textures.pictures.value).toBe(patterns);
    expect([1, 2, 3].map(seen)).toEqual([1, 2, 3]);
    expect(sides).toEqual([512, 512, 1280]);
    expect([...stacks.values()].map(({ side, layers }) => [side, layers.length])).toEqual([
      [512, 2],
      [1280, 1],
    ]);
    await show([4]);
    expect(textures.pictures.value).toBeNull();
    expect([...stacks.values()].map(({ side }) => side)).toEqual([2048]);
    expect(seen(4)).toBe(4);
  });

  it('gives the place of a picture that is gone to another one', async () => {
    const { show, seen, stacks } = setUp([image(1), image(2), image(3)]);
    await show([1, 2]);
    await show([2, 3]);
    expect([seen(1), seen(2), seen(3)]).toEqual([null, 2, 3]);
    expect([...stacks.values()].map(({ layers }) => layers.length)).toEqual([2]);
    await show([]);
    expect(stacks.size).toBe(0);
  });

  it('reads again what is another picture with the same id', async () => {
    const { show, read } = setUp([image(1)]);
    await show([1]);
    await show([1], [1]);
    expect(read).toEqual([1, 1]);
  });

  it('says once that a picture is damaged, and shows the others', async () => {
    const { show, seen, problems, onChange } = setUp([image(1), image(2)], (id) => id !== 1);
    await show([1, 2]);
    await show([1, 2]);
    expect([seen(1), seen(2)]).toEqual([null, 2]);
    expect(problems.map(({ code }) => code)).toEqual(['image.damagedOnSurface']);
    expect(onChange).toHaveBeenCalled();
  });

  it('makes the smaller copies once for all that arrive together', async () => {
    const { show, seen, generateMipmap } = setUp([image(1), image(2), image(3)]);
    await show([1, 2, 3]);
    expect([1, 2, 3].map(seen)).toEqual([1, 2, 3]);
    expect(generateMipmap).toHaveBeenCalledTimes(1);
  });

  it('reads the numbers of a picture as they are, also if its colours are shown', async () => {
    const { textures, show, read, numbers } = setUp([image(1), image(2)]);
    await show([1], [], { bumps: 1, roughness: 2, metallic: 2 });
    expect(read).toEqual([1, 2, 1]);
    expect(numbers).toEqual([2, 1]);
    const layers = [textures.layerOf(1), textures.layerOf(1, true), textures.layerOf(2, true)];
    expect(new Set(layers).size).toBe(3);
    expect(layers).not.toContain(null);
    expect(textures.layerOf(2)).toBeNull();
    // Another picture with this id is another one in both ways.
    await show([1], [1], { bumps: 1 });
    expect(read).toEqual([1, 2, 1, 1, 1]);
  });

  it('shows as many as the graphics card has room for, and says so once', async () => {
    const all = [1, 2, 3, 4, 5, 6];
    const { show, seen, problems } = setUp(all.map((id) => image(id)));
    await show(all);
    await show(all);
    expect(all.map(seen)).toEqual([1, 2, 3, 4, null, null]);
    expect(problems.map(({ code, params }) => [code, params])).toEqual([
      ['image.tooManyOnSurfaces', { count: 4 }],
    ]);
    await show([2, 3, 4, 5, 6]);
    expect(all.map(seen)).toEqual([null, 2, 3, 4, 5, null]);
    expect(problems).toHaveLength(1);
    await show([3, 4, 5, 6]);
    expect(all.map(seen)).toEqual([null, null, 3, 4, 5, 6]);
  });

  it('forgets what arrives after the graphics card is gone', async () => {
    const { textures, show, close } = setUp([image(1)]);
    const loading = show([1]);
    textures.clear();
    await loading;
    expect(textures.pictures.value).toBeNull();
    expect(textures.layerOf(1)).toBeNull();
    expect(close).toHaveBeenCalledTimes(1);
  });
});

it('makes the pictures smaller when there are many', () => {
  const photos = (count: number) =>
    Array.from({ length: count }, (_, at) => image(at, [4000, 3000]));
  const most = { side: 4096, layers: 256, bytes: 160 * 1024 * 1024 };
  expect(sizeOfStack([image(1, [10, 10])], most)).toEqual({ side: 64, room: 1 });
  expect(sizeOfStack([image(1, [100, 200])], most)).toEqual({ side: 256, room: 1 });
  expect(sizeOfStack([image(1, [900, 1200])], most)).toEqual({ side: 1280, room: 1 });
  expect(sizeOfStack(photos(1), most)).toEqual({ side: 2048, room: 1 });
  expect(sizeOfStack(photos(5), most)).toEqual({ side: 2048, room: 6 });
  expect(sizeOfStack(photos(7), most)).toEqual({ side: 1792, room: 8 });
  expect(sizeOfStack(photos(40), most)).toEqual({ side: 768, room: 48 });
  expect(sizeOfStack(photos(300), most)).toEqual({ side: 256, room: 256 });
  expect(sizeOfStack(photos(1), { ...most, side: 1024 })).toEqual({ side: 1024, room: 1 });
  expect(sizeOfStack(photos(2), { ...most, bytes: 1 })).toEqual({ side: 64, room: 2 });
});
