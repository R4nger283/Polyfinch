import { expect, it } from 'vitest';

import { fitFor, fitPicture } from './fitPicture';

/** The beginning of a PNG whose pixels are of this kind: 2 has only colours, 6 has holes as well. */
const png = (kind: number) => Uint8Array.of(0x89, ...new Uint8Array(24), kind);
const jpeg = Uint8Array.of(0xff, 0xd8);

it('makes only what is larger than anybody sees it smaller', () => {
  expect(fitFor(jpeg, [2048, 1000], 'surface')).toBeNull();
  expect(fitFor(jpeg, [4000, 3000], 'surface')).toMatchObject({
    format: 'jpeg',
    size: { resizeWidth: 2048, resizeHeight: 1536 },
  });
  expect(fitFor(png(6), [1000, 4096], 'surface')).toMatchObject({
    format: 'png',
    size: { resizeWidth: 500, resizeHeight: 2048 },
  });
  // One looks at these from nearby.
  expect(fitFor(jpeg, [4096, 3000], 'card')).toBeNull();
  expect(fitFor(jpeg, [8192, 100], 'card')?.size).toMatchObject({ resizeWidth: 4096 });
  const photo = new Uint8Array(8_000_000);
  photo.set(jpeg);
  expect(fitFor(photo, [4000, 3000], 'card')?.size).toMatchObject({ resizeWidth: 3072 });
  expect(fitFor(photo, [3000, 2000], 'card')).toBeNull();
});

it('leaves numbers alone that would get lost on the way', () => {
  expect(fitFor(png(6), [4096, 4096], 'numbers')).toBeNull();
  expect(fitFor(png(2), [4096, 4096], 'numbers')?.format).toBe('png');
  expect(fitFor(jpeg, [4096, 4096], 'numbers')?.format).toBe('jpeg');
});

it('hands back the same file if nothing is to be done', async () => {
  expect(await fitPicture(jpeg, [640, 480], 'surface')).toBe(jpeg);
});
