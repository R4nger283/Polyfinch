import { showProblem } from '../errors/showProblem';
import { withJob } from '../jobs/withJob';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';

let isAdding = false;

/**
 * Adds what is in a file as one thing of this name, where the user is looking or beside whatever
 * already stands there. `refused` may take a problem; then nothing else is said about it.
 */
export async function addFromFile(
  { session, viewport }: ToolContext,
  name: string,
  read: () => Promise<Uint8Array>,
  refused?: (problem: unknown) => boolean,
): Promise<void> {
  // Many people click twice.
  if (isAdding) return;
  isAdding = true;
  try {
    const packed = await read();
    const bytes = await withJob('importing', name, (control) =>
      session.jobs.loosen(packed, control),
    );
    const [x, y] = viewport.getCamera().target;
    session.addSaved(bytes, name, [x, y]);
    viewport.bringIntoView();
    useUi.getState().openPopover(null);
  } catch (error) {
    if (!refused?.(error)) showProblem(error);
  } finally {
    isAdding = false;
  }
}
