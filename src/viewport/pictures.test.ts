import { Color, type Mesh, type ShaderMaterial } from 'three';
import { describe, expect, it, vi } from 'vitest';

import type { CoreError, CoreSession, ImageId, ImageLook, ObjectInfo } from '../session';
import { BEHIND_LAYER, FRONT_LAYER, PICTURE_LAYER, SELECTED_LAYER } from './layers';
import { withoutExif } from './decode';
import { createPictureCards, shrunk } from './pictures';
import { objectInfo } from './testing';
import type { ViewportTheme } from './theme';

const look: ImageLook = { opacity: 1, depth: 'scene', mirrored: false, locked: false };
const card = (
  id: number,
  image: ImageId,
  change: Partial<ImageLook> = {},
  object: Partial<ObjectInfo> = {},
) =>
  objectInfo(id, {
    ...{ pointCount: 0, localMin: [-0.5, 0, -0.25], localMax: [0.5, 0, 0.25] },
    ...{ image: { image, look: { ...look, ...change } }, ...object },
  });

function setUp(decodes: (id: ImageId) => boolean = () => true) {
  const read: ImageId[] = [];
  const bitmaps: { close: () => void }[] = [];
  const problems: CoreError[] = [];
  const onChange = vi.fn();
  const session = {
    images: () =>
      [1, 2, 3].map((id) => ({ id, format: 'png', pixels: [40, 20], byteCount: 1 }) as const),
    imageBytes(id: ImageId) {
      read.push(id);
      return Uint8Array.of(id);
    },
  } as unknown as CoreSession;
  const cards = createPictureCards({
    theme: { grid: new Color(), handle: new Color() } as ViewportTheme,
    limits: { maxTextureSize: 4096, getMaxAnisotropy: () => 4 },
    onChange,
    onProblem: (error) => problems.push(error),
    decode([id = 0]) {
      if (!decodes(id)) return Promise.reject(new Error('damaged'));
      const bitmap = { close: vi.fn() };
      bitmaps.push(bitmap);
      return Promise.resolve(bitmap as unknown as ImageBitmap);
    },
  });
  const sync = (objects: ObjectInfo[], changed: ImageId[] = []) => {
    cards.sync(session, objects, new Set(changed));
  };
  const loaded = () => vi.waitFor(() => expect(cards.isLoading()).toBe(false));
  const meshes = () => cards.group.children as Mesh<never, ShaderMaterial>[];
  const uniform = (index: number, name: string): unknown =>
    meshes()[index]?.material.uniforms[name]?.value;
  return { cards, sync, loaded, read, bitmaps, problems, onChange, meshes, uniform };
}

describe('createPictureCards', () => {
  it('reads a picture once, however many cards show it', async () => {
    const { sync, loaded, read, onChange, uniform } = setUp();
    const objects = [card(1, 1), card(2, 1), objectInfo(3)];
    sync(objects);
    expect(uniform(0, 'isReady')).toBe(false);
    await loaded();
    expect(onChange).toHaveBeenCalledTimes(1);
    sync(objects);
    expect(read).toEqual([1]);
    expect(uniform(0, 'isReady')).toBe(true);
    expect(uniform(1, 'picture')).toBe(uniform(0, 'picture'));
  });

  it('does not read what nobody sees', async () => {
    const { cards, sync, loaded, read } = setUp();
    sync([card(1, 1, {}, { visible: false })]);
    expect(cards.isLoading()).toBe(false);
    expect(cards.shows('scene')).toBe(false);
    sync([card(1, 1)]);
    await loaded();
    expect(read).toEqual([1]);
  });

  it('reads again what stands for another picture now', async () => {
    const { sync, loaded, read, uniform } = setUp();
    sync([card(1, 1)]);
    await loaded();
    sync([card(1, 1)]);
    const disposed = vi.fn();
    (uniform(0, 'picture') as { addEventListener: typeof addEventListener }).addEventListener(
      'dispose',
      disposed,
    );
    sync([card(1, 1)], [1]);
    expect(disposed).toHaveBeenCalled();
    expect(uniform(0, 'isReady')).toBe(false);
    await loaded();
    expect(read).toEqual([1, 1]);
  });

  it('throws away what arrives too late', async () => {
    const { cards, sync, read, bitmaps, onChange } = setUp();
    sync([card(1, 1), card(2, 2)]);
    await Promise.resolve();
    cards.clear();
    await new Promise((resolve) => setTimeout(resolve));
    // The second one was still waiting and was not even read.
    expect(read).toEqual([1]);
    expect(bitmaps[0]?.close).toHaveBeenCalled();
    expect(onChange).not.toHaveBeenCalled();
    expect(cards.group.children).toHaveLength(0);
  });

  it('reports a damaged picture once and goes on with the next', async () => {
    const { sync, loaded, problems, uniform } = setUp((id) => id !== 1);
    const objects = [card(1, 1), card(2, 2)];
    sync(objects);
    await loaded();
    sync(objects);
    sync(objects);
    await loaded();
    expect(problems.map(({ messageKey }) => messageKey)).toEqual(['error.image.unreadable']);
    expect([uniform(0, 'isDamaged'), uniform(1, 'isReady')]).toEqual([true, true]);
  });

  it('puts every depth on a layer of its own', () => {
    const { cards, sync, meshes } = setUp();
    sync([
      card(1, 1, { depth: 'behind' }),
      card(2, 1, {}, { selected: true }),
      card(3, 1, { depth: 'front', opacity: 0.5 }),
    ]);
    expect(meshes().map(({ layers }) => layers.mask)).toEqual([
      1 << BEHIND_LAYER,
      (1 << PICTURE_LAYER) | (1 << SELECTED_LAYER),
      1 << FRONT_LAYER,
    ]);
    expect(meshes().map(({ material }) => material.depthTest)).toEqual([false, true, false]);
    expect((['behind', 'scene', 'front'] as const).map((depth) => cards.shows(depth))).toEqual([
      true,
      true,
      true,
    ]);
    sync([card(2, 1)]);
    expect(cards.shows('front')).toBe(false);
  });
});

describe('withoutExif', () => {
  const chunk = (name: string, ...contents: number[]) => [
    ...[0, 0, 0, contents.length, ...[...name].map((letter) => letter.charCodeAt(0))],
    ...[...contents, 1, 2, 3, 4],
  ];
  const start = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, ...chunk('IHDR', 5, 6)];
  const joined = (file: number[]) =>
    withoutExif(Uint8Array.from(file)).flatMap((part) => [...part]);

  it('leaves out only the note about turning', () => {
    const [image, end] = [chunk('IDAT', 7, 8, 9), chunk('IEND')];
    const plain = [...start, ...image, ...end];
    expect(joined(plain)).toEqual(plain);
    expect(joined([...start, ...chunk('eXIf', 1, 1), ...image, ...end])).toEqual(plain);
    expect(joined([...start, ...image, ...chunk('eXIf'), ...end])).toEqual(plain);
  });

  it('comes to an end with a file that breaks off or lies about its lengths', () => {
    expect(joined(start.slice(0, 5))).toEqual(start.slice(0, 5));
    const lying = [...start, 0xff, 0xff, 0xff, 0xff, ...chunk('eXIf').slice(4)];
    expect(joined(lying)).toEqual(start);
  });
});

describe('shrunk', () => {
  it('keeps small pictures and the proportions of large ones', () => {
    expect(shrunk([4096, 10], 4096)).toBeNull();
    expect(shrunk([8192, 4096], 4096)).toMatchObject({ resizeWidth: 4096, resizeHeight: 2048 });
    expect(shrunk([1, 16384], 4096)).toMatchObject({ resizeWidth: 1, resizeHeight: 4096 });
  });
});
