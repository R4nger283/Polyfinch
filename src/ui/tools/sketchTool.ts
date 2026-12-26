import { SketchIcon } from '../icons';
import { useUi } from '../state/store';
import type { ToolDefinition } from './registry';

/** Stays on until a shape is drawn. Chosen again it is put away. */
export const sketchTool: ToolDefinition = {
  id: 'sketch',
  command: 'outline.add',
  icon: SketchIcon,
  shortcut: { code: 'Digit9', shift: true },
  i18nKey: 'tool.sketch',
  tutorialId: 'tool.sketch',
  level: 'basic',
  group: 'shape',
  mode: 'object',
  isOn: ({ activeTool }, edited) => activeTool === 'sketch' && edited === null,
  run() {
    const { activeTool, activateTool } = useUi.getState();
    activateTool(activeTool === 'sketch' ? 'move' : 'sketch');
  },
};
