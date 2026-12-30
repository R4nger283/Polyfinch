import type { ImageInfo } from '../session';
import { remakePicture, TO_READ, type PictureJob } from './decode';
import { LONGEST_SIDE, shrunk } from './pictures';
import { AS_NUMBERS, LARGEST } from './textures';

/**
 * What somebody adds a picture for: to model along it, to see it on a surface, or for the numbers
 * in it, like how rough a surface is.
 */
export type PictureUse = 'card' | 'surface' | 'numbers';

/**
 * One looks at a picture to model along from nearby, so it stays as large as it can be shown. Only
 * a heavy file, which is a photo and not a plan, becomes a little smaller than that.
 */
const HEAVY = { bytes: 4 * 1024 * 1024, side: 3072 };

const PNG_START = 0x89;
/** Where the header of a PNG says what a pixel consists of, and the bit there for holes. */
const PNG_KIND = 25;
const HAS_HOLES = 4;

/**
 * How large the picture has to be for this, and which kind of file it stays; null for one that can
 * stay as it is.
 */
export function fitFor(
  file: Uint8Array,
  pixels: readonly [number, number],
  use: PictureUse,
): { format: ImageInfo['format']; size: ImageBitmapOptions } | null {
  const format = file[0] === PNG_START ? 'png' : 'jpeg';
  // Our way through the canvas forgets the numbers in the holes.
  if (use === 'numbers' && format === 'png' && (file[PNG_KIND] ?? 0) & HAS_HOLES) return null;
  const ofCard = file.length > HEAVY.bytes ? HEAVY.side : LONGEST_SIDE;
  const size = shrunk(pixels, use === 'card' ? ofCard : LARGEST);
  return size ? { format, size } : null;
}

/**
 * The file as the document needs it: no larger than the picture is shown. The photo of a
 * phone would otherwise lie in memory several times whenever the project is saved, and a dozen of
 * them would be too much for a small computer. Whatever is small enough stays byte for byte.
 */
export async function fitPicture(
  file: Uint8Array,
  pixels: readonly [number, number],
  use: PictureUse,
): Promise<Uint8Array> {
  const fit = fitFor(file, pixels, use);
  if (!fit) return file;
  const { format, size } = fit;
  const way = use === 'numbers' ? { ...size, ...AS_NUMBERS } : size;
  const job = { file, format, way, quality: use === 'numbers' ? 1 : 0.92 };
  const smaller = await remadeAside(job).catch(() => remadeHere(job));
  // A drawing with few colours can grow by it, because the edges become soft.
  return smaller.length < file.length ? smaller : file;
}

/**
 * In a thread of its own. The window would stand still for a moment with every photo; and a
 * browser writes such a file only when the window has nothing else to do, which can take many
 * seconds where the processor also has to draw the model.
 */
async function remadeAside(job: PictureJob): Promise<Uint8Array> {
  const helper = new Worker(new URL('./pictureWorker.ts', import.meta.url), { type: 'module' });
  try {
    return await new Promise((resolve, reject) => {
      helper.onmessage = ({ data }: MessageEvent<Uint8Array | null>) => {
        if (data) resolve(data);
        else reject(new Error('the helper could not do it'));
      };
      helper.onerror = (event) => {
        // Otherwise it would count as an error of the window, which has none.
        event.preventDefault();
        reject(new Error(event.message || 'the file did not load'));
      };
      helper.postMessage(job);
    });
  } finally {
    helper.terminate();
  }
}

/** For a browser that can only draw in the window, and to hear what is wrong with a file. */
function remadeHere(job: PictureJob): Promise<Uint8Array> {
  const canvas = document.createElement('canvas');
  return remakePicture(job, {
    canvas,
    pen: canvas.getContext('2d', TO_READ),
    write: (type, quality) =>
      new Promise((resolve) => {
        canvas.toBlob(resolve, type, quality);
      }),
  });
}
