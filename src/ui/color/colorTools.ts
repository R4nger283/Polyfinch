/** The colour of what is selected. The ready ones are in the properties (`PaintSection.tsx`). */
import { BookmarkPlus, Image, Paintbrush } from 'lucide-react';
import { CoverIcon, MixColorIcon, TakeColorIcon } from '../icons';
import { useUi } from '../state/store';
import { defineTool } from '../tools/editTools';
import { goToProperty } from '../tools/goToProperty';
import type { ToolDefinition } from '../tools/registry';
import { refusePictures, selectedIds } from '../tools/selected';
import { putChosenPicture } from './chosenPicture';
import { keepMaterial } from './savedMaterials';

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
    ...defineTool(
      {
        ...{ id: 'paintBrush', command: 'object.paint', icon: Paintbrush, group: 'color' },
        ...{ shortcut: { code: 'F6', shift: true }, mode: 'object' },
      },
      () => {
        const { activeTool, activateTool, changeBrush } = useUi.getState();
        const isOn = activeTool === 'paintBrush';
        activateTool(isOn ? 'move' : 'paintBrush');
        // Nobody expects a brush that was put away as an eraser to take paint off.
        if (!isOn) changeBrush({ isErasing: false });
      },
    ),
    isOn: ({ activeTool }) => activeTool === 'paintBrush',
  },
  {
    ...{ id: 'keepMaterial', command: null, icon: BookmarkPlus },
    ...{ i18nKey: 'tool.keepMaterial', tutorialId: 'tool.keepMaterial' },
    ...{ level: 'basic', group: 'material', shortcut: { code: 'F3', ctrl: true } },
    run: keepMaterial,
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
