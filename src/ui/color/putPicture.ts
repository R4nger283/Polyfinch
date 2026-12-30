import {
  CoreError,
  type Command,
  type CoreSession,
  type MapKind,
  type SavedPaint,
  type Surfaces,
} from '../../session';
import { fitPicture, type PictureUse } from '../../viewport';
import { withJob } from '../jobs/withJob';

/**
 * One step. What takes long about it happens beside the window. With `map` the picture is not for
 * the colours.
 */
export async function putPicture(
  session: CoreSession,
  on: Surfaces,
  name: string,
  bytes: Uint8Array,
  map?: MapKind,
): Promise<void> {
  const use = !map || map === 'glow' ? 'surface' : 'numbers';
  const file = await usable(session, bytes, use);
  const data = '';
  const command: Command =
    'objects' in on
      ? { name: 'object.setTexture', params: { objects: on.objects, data } }
      : { name: 'mesh.setTexture', params: { data, ...(on.faces && { faces: on.faces }) } };
  await prepared(session, command, name);
  session.setTexture(file, on, map);
}

/**
 * The file as it goes into the document. Whatever is wrong with it is said here, before anybody
 * waits for the rest.
 */
export async function usable(
  session: CoreSession,
  bytes: Uint8Array,
  use: PictureUse,
): Promise<Uint8Array> {
  session.checkImage(bytes);
  try {
    return await fitPicture(bytes, session.imageSize(bytes), use);
  } catch (cause) {
    const problem = new CoreError('image.damaged', 'error.image.damaged');
    problem.cause = cause;
    throw problem;
  }
}

/**
 * Before a command that may put a picture on something: the surface is laid out flat for it, which
 * can take seconds. `name` is that of the picture or the material.
 */
export const prepared = (session: CoreSession, command: Command | SavedPaint, name: string) =>
  withJob('layingOut', name, async (control) => {
    await session.prepare(command, control);
  });
