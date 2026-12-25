import { CoreError } from '../../session';
import { isCoreCrash } from '../errors/classify';
import { reportFatal } from '../errors/report';
import { useUi } from '../state/store';
import type { ToolContext, ToolDefinition } from './registry';

/**
 * For everything the user asks of the core. What it refuses becomes a sentence with advice at the
 * bottom of the window; only a crash ends the session.
 */
export function attempt(action: () => void): void {
  const { notify, clearNotice } = useUi.getState();
  clearNotice();
  try {
    action();
  } catch (error) {
    if (error instanceof CoreError && !isCoreCrash(error)) notify({ kind: 'coreError', error });
    else reportFatal(error);
  }
}

/** Runs a tool from a button or a key. */
export function runTool(tool: ToolDefinition, context: ToolContext): void {
  attempt(() => {
    const mode = context.session.editInfo() ? 'edit' : 'object';
    if (tool.mode && tool.mode !== mode) {
      useUi.getState().notify({ kind: 'wrongMode', needed: tool.mode, tool });
      return;
    }
    tool.run(context);
  });
}
