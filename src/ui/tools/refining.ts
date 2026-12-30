import type { Command, CoreSession, ObjectId } from '../../session';
import { showProblem } from '../errors/showProblem';
import { withJob } from '../jobs/withJob';
import { changeSomething } from './selected';

/**
 * Puts the points of these objects closer to each other: once so that they can be painted, and then
 * twice as close each time. The largest one decides, and small ones follow when it is as fine.
 * What takes long about it happens beside the window.
 */
export async function refineObjects(
  session: CoreSession,
  objects: readonly ObjectId[],
): Promise<void> {
  try {
    const spacing = Math.max(...objects.map((object) => session.fineness(object).nextSpacing));
    const params = { objects: [...objects], spacing };
    const command: Command = { name: 'object.refine', params };
    await withJob('refining', '', async (control) => {
      await session.prepare(command, control);
    });
    changeSomething(session, command);
  } catch (error) {
    showProblem(error);
  }
}
