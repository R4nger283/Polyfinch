import { platform, type FileRef } from '../../platform';
import type { CoreSession, ExportOptions } from '../../session';
import { showProblem } from '../errors/showProblem';
import { withJob } from '../jobs/withJob';
import { useUi } from '../state/store';

const withoutEnding = (name: string) => name.replace(/\.[^.]+$/, '');

/** Writes the scene as it is now; the user can go on meanwhile. */
export async function exportTo(
  file: FileRef,
  session: CoreSession,
  options: ExportOptions,
): Promise<void> {
  try {
    const materials = await withJob('exporting', file.name, async (control) => {
      const { triangleCount } = session.exportMeasures(options.objects ?? null);
      const fileName = withoutEnding(file.name);
      const companion = session.exportCompanion({ ...options, fileName });
      const snapshot = session.snapshot();
      if (!companion) {
        const bytes = await session.jobs.convertFile(snapshot, options, triangleCount, control);
        await platform.saveFile(file, bytes);
        return null;
      }
      // The model says what the second file is called, so that has to be known first.
      const name = await platform.nameBeside(file, companion.name);
      const named = { ...options, fileName: withoutEnding(name) };
      const bytes = await session.jobs.convertFile(snapshot, named, triangleCount, control);
      await platform.saveBeside(file, name, new TextEncoder().encode(companion.text));
      await platform.saveFile(file, bytes);
      return name;
    });
    const { name } = file;
    useUi
      .getState()
      .notify(materials ? { kind: 'exportedWith', name, materials } : { kind: 'exported', name });
  } catch (error) {
    showProblem(error);
  }
}
