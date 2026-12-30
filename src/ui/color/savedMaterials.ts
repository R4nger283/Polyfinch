/** "My Materials": what the user keeps to paint with it in any project. */
import i18next from 'i18next';
import { platform } from '../../platform';
import type { CoreSession, MaterialId, MaterialInfo, SavedPaint, Surfaces } from '../../session';
import { showProblem } from '../errors/showProblem';
import { withJob } from '../jobs/withJob';
import { createKeptFiles, type Kept } from '../kept/keptFiles';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import { refusePictures } from '../tools/selected';
import { materialName, materialsOf } from './materials';
import { prepared } from './putPicture';

export const savedMaterials = createKeptFiles('savedMaterials');

/** Read from its file and ready to paint with. Whoever has it calls `saved.free()` at the end. */
export type ReadMaterial = Omit<SavedPaint, 'on'>;

/** What unpacks for longer than the window may stand still. */
const LARGE_BYTES = 1024 * 1024;

/** Null when it cannot be read; then that has been said already. */
export async function readMaterial(
  session: CoreSession,
  material: Kept,
): Promise<ReadMaterial | null> {
  const { file, name } = material;
  try {
    const { bytes } = await platform.readFile(file);
    const loose =
      bytes.length < LARGE_BYTES
        ? bytes
        : await withJob('importing', name, (control) => session.jobs.loosen(bytes, control));
    return { saved: session.materialIn(loose), name };
  } catch (error) {
    if (savedMaterials.isDamaged(material, error)) {
      useUi.getState().notify({ kind: 'materialDamaged', name });
    } else showProblem(error);
    return null;
  }
}

let isPainting = false;

/** One step. Many people click twice: the second click has nothing left to do. */
export async function paintSaved(session: CoreSession, material: Kept, on: Surfaces) {
  if (isPainting) return;
  isPainting = true;
  const paint = await readMaterial(session, material);
  try {
    if (!paint) return;
    await prepared(session, { ...paint, on }, material.name);
    session.execute({ ...paint, on });
  } catch (error) {
    showProblem(error);
  } finally {
    paint?.saved.free();
    isPainting = false;
  }
}

/** What all selected things have in common; null if they are plain or have different ones. */
function onlyMaterial(session: CoreSession): MaterialInfo | null {
  const edited = session.editInfo();
  const ids: (MaterialId | null)[] =
    edited?.materials ?? materialsOf(session.objects().filter(({ selected }) => selected));
  const [only] = ids;
  if (only == null || ids.length > 1) return null;
  return session.materials().find(({ id }) => id === only) ?? null;
}

/** Keeps the material of what is selected and lets the user type a name for it. */
export function keepMaterial({ session, viewport }: ToolContext): void {
  if (!session.editInfo()) refusePictures(session);
  const material = onlyMaterial(session);
  if (!material) {
    useUi.getState().notify({ kind: 'nothingToKeep' });
    return;
  }
  const keep = async () => {
    const name = materialName(i18next.t, material);
    // First what belongs to this moment. Without a picture it is of use as well.
    const picture = await viewport.sample(material.id).catch(() => null);
    const bytes = session.savedMaterial(material.id, picture ?? undefined);
    const kept = await savedMaterials.add(session, name, bytes, picture);
    useUi.getState().showPanel('properties');
    savedMaterials.useKept.setState({ naming: kept.file.id });
    useUi.getState().notify({ kind: 'materialKept', name: kept.name });
  };
  keep().catch(showProblem);
}
