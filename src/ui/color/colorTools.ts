/** The colour of what is selected. The ready ones are in the properties (`PaintSection.tsx`). */
import { MixColorIcon, TakeColorIcon } from '../icons';
import { useUi } from '../state/store';
import { defineTool } from '../tools/editTools';
import { goToProperty } from '../tools/goToProperty';
import type { ToolDefinition } from '../tools/registry';
import { refusePictures } from '../tools/selected';

const inProperties = { command: 'object.setMaterial', group: 'color', level: 'basic' } as const;

export const colorTools: readonly ToolDefinition[] = [
  {
    ...defineTool(
      {
        ...inProperties,
        id: 'mixColor',
        icon: MixColorIcon,
        shortcut: { code: 'KeyB', ctrl: true },
      },
      (session) => {
        if (!session.editInfo()) refusePictures(session);
        const { isMixing, setMixing } = useUi.getState();
        setMixing(!isMixing);
        if (!isMixing) goToProperty('color.mix');
      },
    ),
    isOn: ({ isMixing }) => isMixing,
  },
  {
    ...defineTool(
      {
        ...{ ...inProperties, id: 'takeColor', icon: TakeColorIcon },
        shortcut: { code: 'F2', shift: true },
      },
      (session) => {
        const { activeTool, activateTool } = useUi.getState();
        if (activeTool === 'takeColor') {
          activateTool('move');
          return;
        }
        if (!session.editInfo()) refusePictures(session);
        activateTool('takeColor');
      },
    ),
    isOn: ({ activeTool }) => activeTool === 'takeColor',
  },
];
