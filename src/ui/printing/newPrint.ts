import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';

/** Edges of the first cube, in metres: beside it the plate is seen well, and on the plate the cube. */
const FIRST_SIZE = 0.05;

/** Begins a model that is meant for the printer: small, and with the plate below it. */
export async function beginPrint(context: Pick<ToolContext, 'session' | 'project'>) {
  const { session, project } = context;
  const isOpen = await project.beginWith(() => Promise.resolve(session.startingFile(FIRST_SIZE)));
  if (isOpen) useUi.setState({ isForPrinting: true, shapeScale: FIRST_SIZE });
}
