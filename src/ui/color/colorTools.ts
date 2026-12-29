/** The colour of what is selected. The ready ones are in the properties (`PaintSection.tsx`). */
import { Image } from 'lucide-react';
import { CoverIcon, MixColorIcon, TakeColorIcon } from '../icons';
import { useUi } from '../state/store';
import { defineTool } from '../tools/editTools';
import { goToProperty } from '../tools/goToProperty';
import type { ToolDefinition } from '../tools/registry';
import { refusePictures, selectedIds } from '../tools/selected';
import { putChosenPicture } from './chosenPicture';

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
  {
    ...{ id: 'coverWithPicture', command: 'object.setTexture', icon: CoverIcon },
    ...{ i18nKey: 'tool.coverWithPicture', tutorialId: 'tool.coverWithPicture' },
    ...{ level: 'basic', group: 'picture', shortcut: { code: 'F3', shift: true } },
    run(context) {
      void putChosenPicture(context);
    },
  },
  {
    ...{ id: 'pictureToPlane', command: 'image.toPlane', icon: Image },
    ...{ i18nKey: 'tool.pictureToPlane', tutorialId: 'tool.pictureToPlane' },
    ...{ level: 'basic', group: 'card', shortcut: { code: 'F4', shift: true }, mode: 'object' },
    run({ session }) {
      session.execute({ name: 'image.toPlane', params: { objects: selectedIds(session) } });
    },
  },
];
