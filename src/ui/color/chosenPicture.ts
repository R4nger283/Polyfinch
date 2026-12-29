import { CoreError, type CoreSession, type MapKind, type Surfaces } from '../../session';
import { showProblem } from '../errors/showProblem';
import type { ToolContext } from '../tools/registry';
import { refusePictures, selectedIds } from '../tools/selected';
import { choosePicture } from '../transfer/pictures';
import { putPicture } from './putPicture';
import { showMaterials } from './showMaterials';

/** What is selected, before somebody looks for a file in vain. */
function selectedSurfaces(session: CoreSession): Surfaces {
  const edited = session.editInfo();
  if (!edited) {
    refusePictures(session);
    return { objects: selectedIds(session) };
  }
  if (edited.selectedFaces > 0) return { faces: null };
  throw new CoreError('edit.nothingSelected', 'error.edit.nothingSelected');
}

/**
 * Lets the user choose a photo, a pattern or a label, and covers what is selected with it. With
 * `map` the picture is not for the colours.
 */
export async function putChosenPicture({ session }: ToolContext, map?: MapKind): Promise<void> {
  try {
    const on = selectedSurfaces(session);
    const opened = await choosePicture(session, 'coverWithPicture');
    if (!opened) return;
    await putPicture(session, on, opened.file.name, opened.bytes, map);
    // The other views only show colours.
    if (map) showMaterials();
  } catch (error) {
    showProblem(error);
  }
}
