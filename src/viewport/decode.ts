import type { ImageInfo } from '../session';

/**
 * Not through an `<img>`, which the security policy of the app would refuse for bytes from
 * memory. A photo taken with the camera on its side comes out upright, as the core counts it.
 */
export function decodePicture(
  bytes: Uint8Array<ArrayBuffer>,
  { format }: Pick<ImageInfo, 'format'>,
  resize: ImageBitmapOptions,
): Promise<ImageBitmap> {
  return createImageBitmap(new Blob(format === 'png' ? withoutExif(bytes) : [bytes]), {
    imageOrientation: 'from-image',
    premultiplyAlpha: 'premultiply',
    ...resize,
  });
}

/**
 * The parts of a PNG file around its `eXIf` chunks. Browsers turn the picture by what is written
 * there. Other programs do not agree about it, and the core leaves it out: its measures would not
 * fit.
 */
export function withoutExif(png: Uint8Array<ArrayBuffer>): Uint8Array<ArrayBuffer>[] {
  const view = new DataView(png.buffer, png.byteOffset, png.byteLength);
  const parts = [];
  let begin = 0;
  // Behind the signature: length, name, contents and checksum, again and again.
  for (let at = 8; at + 12 <= png.length;) {
    const end = at + 12 + view.getUint32(at);
    if (view.getUint32(at + 4) === 0x65584966) {
      parts.push(png.subarray(begin, at));
      begin = end;
    }
    at = end;
  }
  return [...parts, png.subarray(begin)];
}

/** A picture that becomes another file of the same kind. */
export interface PictureJob {
  file: Uint8Array;
  format: ImageInfo['format'];
  /** How large it becomes, among others. */
  way: ImageBitmapOptions;
  /** From 0 to 1. */
  quality: number;
}

/** The pixels are read right away: they need not go to the graphics card and back. */
export const TO_READ: CanvasRenderingContext2DSettings = { willReadFrequently: true };

/** What a canvas in the window and one without a window have in common. */
export interface Paper {
  canvas: HTMLCanvasElement | OffscreenCanvas;
  pen: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D | null;
  write(type: string, quality: number): Promise<Blob | null>;
}

export async function remakePicture(
  { file, format, way, quality }: PictureJob,
  paper: Paper,
): Promise<Uint8Array<ArrayBuffer>> {
  const { canvas, pen } = paper;
  const bitmap = await decodePicture(new Uint8Array(file), { format }, way);
  [canvas.width, canvas.height] = [bitmap.width, bitmap.height];
  pen?.drawImage(bitmap, 0, 0);
  bitmap.close();
  const blob = pen && (await paper.write(`image/${format}`, quality));
  // Frees the pixels now and not at some time.
  [canvas.width, canvas.height] = [0, 0];
  if (!blob) throw new Error('the picture could not be written');
  return new Uint8Array(await blob.arrayBuffer());
}
