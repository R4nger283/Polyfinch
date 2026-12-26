import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';

/** Edges of the first cube, in metres: beside it the plate is seen well, and on the plate the cube. */
export const FIRST_SIZE = 0.05;

interface PrintContext {
  session: ToolContext['session'];
  project: Pick<ToolContext['project'], 'beginWith'>;
}

/**
 * Begins a model that is meant for the printer: small, and with the plate below it. False when the
 * user would rather keep the open one.
 */
export async function beginPrint({ session, project }: PrintContext): Promise<boolean> {
  const isOpen = await project.beginWith(() => Promise.resolve(session.startingFile(FIRST_SIZE)));
  if (isOpen) useUi.setState({ isForPrinting: true, shapeScale: FIRST_SIZE });
  return isOpen;
}
