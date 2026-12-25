import { platform, type FileRef } from '../../platform';
import type { CoreSession, ExportOptions } from '../../session';
import { showProblem } from '../errors/showProblem';
import { withJob } from '../jobs/withJob';
import { useUi } from '../state/store';

/** Writes the scene as it is now; the user can go on meanwhile. */
export async function exportTo(
  file: FileRef,
  session: CoreSession,
  options: ExportOptions,
): Promise<void> {
  try {
    await withJob('exporting', file.name, async (control) => {
      const { triangleCount } = session.exportMeasures(options.objects ?? null);
      const snapshot = session.snapshot();
      const bytes = await session.jobs.convertFile(snapshot, options, triangleCount, control);
      await platform.saveFile(file, bytes);
    });
    useUi.getState().notify({ kind: 'exported', name: file.name });
  } catch (error) {
    showProblem(error);
  }
}
