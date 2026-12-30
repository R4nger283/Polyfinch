import i18next from 'i18next';
import { platform, PlatformError } from '../../platform';
import type { CoreSession, ObjectId } from '../../session';
import { showProblem } from '../errors/showProblem';
import { objectName } from '../scene/objectName';
import type { ToolContext } from '../tools/registry';
import { addPicture, isPicture } from './pictures';

/**
 * Copied objects stay in the core. Their names go to the clipboard, so that a picture found there
 * when pasting is always the newer one of the two.
 */
export function copyObjects(session: CoreSession, objects: ObjectId[]): void {
  session.copy(objects);
  const copied = session.objects().filter(({ id }) => objects.includes(id));
  const names = copied.map(({ name }) => objectName(i18next.t, name));
  platform.copyText(names.join('\n')).catch((error: unknown) => {
    platform.log('warn', `The clipboard could not be written: ${String(error)}`);
  });
}

/**
 * Whether the browser follows this key with a `paste` event, the only way to see what other
 * programs have copied without a question to the user. It goes by the letter, our shortcuts by the
 * place of the key: with a Turkish F keyboard the two are not the same.
 */
export const isFollowedByPaste = (event: KeyboardEvent): boolean =>
  event.ctrlKey && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 'v';

/** Pictures copied in another program or in the Explorer. */
export const picturesIn = (clipboard: DataTransfer | null): File[] =>
  [...(clipboard?.files ?? [])].filter(isPicture);

export async function addPastedPictures(
  context: ToolContext,
  pictures: readonly File[],
): Promise<void> {
  try {
    for (const picture of pictures) {
      context.session.checkImageBytes(picture.size);
      const bytes = new Uint8Array(await readCopied(picture));
      // That is how browsers call what has no name, like a piece of the screen.
      await addPicture(context, picture.name === 'image.png' ? '' : picture.name, bytes);
    }
  } catch (error) {
    showProblem(error);
  }
}

/** A copied file may have been deleted since. */
async function readCopied(picture: File): Promise<ArrayBuffer> {
  try {
    return await picture.arrayBuffer();
  } catch (error) {
    throw new PlatformError('file.notFound', `${picture.name}: ${String(error)}`);
  }
}
