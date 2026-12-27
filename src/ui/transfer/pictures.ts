import i18next from 'i18next';
import { platform, PlatformError, type FileRef, type OpenedFile } from '../../platform';
import type { CoreSession } from '../../session';
import { showProblem } from '../errors/showProblem';
import { objectName } from '../scene/objectName';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';

const longestName = 100;

/** Also kinds that cannot be read: the core then says which ones can. */
export const isPicture = ({ name }: { name: string }): boolean =>
  /\.(png|jpe?g|jfif|webp|gif|bmp|heic|avif|tiff?)$/i.test(name);

/** Lets the user choose a photo or a drawing and stands it up in the scene. */
export async function addChosenPicture(context: ToolContext): Promise<void> {
  try {
    const extensions = ['png', 'jpg', 'jpeg', 'jfif'];
    const kind = { label: i18next.t('picture.fileKind'), extensions };
    const title = i18next.t('tool.addPicture.name');
    const opened = await readPicture(context.session, (limit) =>
      platform.openFile({ title, filters: [kind], limit }),
    );
    if (opened) addPicture(context, opened.file.name, opened.bytes);
  } catch (error) {
    showProblem(error);
  }
}

export async function addDroppedPicture(context: ToolContext, file: FileRef): Promise<void> {
  const { session } = context;
  const { bytes } = await readPicture(session, (limit) => platform.readFile(file, limit));
  addPicture(context, file.name, bytes);
}

/**
 * An ending says little: the film behind it must not get into the memory of the core, which never
 * becomes smaller again. How large a picture may be, the core says.
 */
async function readPicture<T extends OpenedFile | null>(
  session: CoreSession,
  read: (limit: number) => Promise<T>,
): Promise<T> {
  const limit = session.largestImage();
  try {
    return await read(limit);
  } catch (error) {
    // The core has the sentence that names the limit.
    const isTooLarge = error instanceof PlatformError && error.code === 'file.tooLarge';
    if (isTooLarge) session.checkImageBytes(limit + 1);
    throw error;
  }
}

/**
 * What it is, the core finds out from the bytes; the ending of the name does not count. Without a
 * name it gets the usual one with a number.
 */
export function addPicture(
  { session, viewport }: ToolContext,
  fileName: string,
  bytes: Uint8Array,
): void {
  const { isInView, ...place } = viewport.placeForPicture(session.imageSize(bytes));
  const name = fileName.replace(/\.[^.]+$/, '');
  const wasEditing = session.editInfo() !== null;
  session.addImage(bytes, { text: [...name].slice(0, longestName).join(''), ...place });
  if (!isInView) viewport.showAll();
  const added = session.objects().find(({ selected }) => selected);
  if (added) {
    const kind = wasEditing ? 'editingEnded' : 'pictureAdded';
    useUi.getState().notify({ kind, name: objectName(i18next.t, added.name) });
  }
}
