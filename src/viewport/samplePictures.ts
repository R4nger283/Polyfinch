import { CanvasTexture, NoColorSpace, RepeatWrapping } from 'three';

import type { CoreSession, ImageId, Texture } from '../session';
import { decodePicture } from './decode';
import type { SamplePictures } from './samples';

/** More would not be seen on a ball that is as large as a button. */
const SIDE = 256;

/** What a picture on a surface looks like on a small ball (`samples.ts`). */
export async function readSamplePictures(
  session: Pick<CoreSession, 'images' | 'imageBytes'>,
  texture: Texture | undefined,
): Promise<SamplePictures & { dispose(): void }> {
  if (!texture) return { dispose: () => undefined };
  const { image, maps, size, turn } = texture;
  const ids = { color: image, ...maps };
  const read = new Map<ImageId, Promise<CanvasTexture | undefined>>();
  const textureOf = (id: ImageId | undefined) => {
    if (id === undefined) return undefined;
    const known = read.get(id) ?? draw(session, id);
    read.set(id, known);
    return known;
  };
  const [color, roughness, metallic, bumps, glow] = await Promise.all([
    ...[textureOf(ids.color), textureOf(ids.roughness), textureOf(ids.metallic)],
    ...[textureOf(ids.bumps), textureOf(ids.glow)],
  ]);
  return {
    ...(color && { color }),
    ...(roughness && { roughness }),
    ...(metallic && { metallic }),
    ...(bumps && { bumps }),
    ...(glow && { glow }),
    aspect: size[0] / size[1],
    turn,
    dispose() {
      for (const it of [color, roughness, metallic, bumps, glow]) it?.dispose();
    },
  };
}

/** Undefined for a picture that is damaged: the rest of the material can be seen without it. */
async function draw(
  session: Pick<CoreSession, 'images' | 'imageBytes'>,
  id: ImageId,
): Promise<CanvasTexture | undefined> {
  const info = session.images().find((it) => it.id === id);
  if (!info) return undefined;
  try {
    const size = { resizeWidth: SIDE, resizeHeight: SIDE, resizeQuality: 'medium' as const };
    const bitmap = await decodePicture(session.imageBytes(id), info, size);
    const canvas = document.createElement('canvas');
    canvas.width = SIDE;
    canvas.height = SIDE;
    canvas.getContext('2d')?.drawImage(bitmap, 0, 0);
    bitmap.close();
    const texture = new CanvasTexture(canvas);
    texture.wrapS = texture.wrapT = RepeatWrapping;
    // The shader turns the numbers of the screen into light itself.
    texture.colorSpace = NoColorSpace;
    texture.premultiplyAlpha = true;
    texture.anisotropy = 4;
    return texture;
  } catch {
    return undefined;
  }
}
