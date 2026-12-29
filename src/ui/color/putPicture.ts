import type { Command, CoreSession, MapKind, Surfaces } from '../../session';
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
  // Whatever is wrong with the file is said before anybody waits for the rest.
  session.imageSize(bytes);
  const data = '';
  const command: Command =
    'objects' in on
      ? { name: 'object.setTexture', params: { objects: on.objects, data } }
      : { name: 'mesh.setTexture', params: { data, ...(on.faces && { faces: on.faces }) } };
  await prepared(session, command, name);
  session.setTexture(bytes, on, map);
}

/**
 * Before a command that may put a picture on something: the surface is laid out flat for it, which
 * can take seconds. `name` is that of the picture or the material.
 */
export const prepared = (session: CoreSession, command: Command, name: string) =>
  withJob('layingOut', name, async (control) => {
    await session.prepare(command, control);
  });
