/** How the surface of the edited object lies in its picture. Their buttons are in the panel. */
import type { Command, ObjectId } from '../../session';
import * as icons from '../icons';
import { useUi } from '../state/store';
import { defineTool } from '../tools/editTools';
import type { ToolDefinition } from '../tools/registry';
import type { Shortcut } from '../tools/shortcuts';
import { layOut } from './layOut';

function layOutTool(
  id: string,
  shortcut: Shortcut,
  icon: ToolDefinition['icon'],
  command: 'object.unwrap' | 'object.packPlaces',
  build: (objects: ObjectId[]) => Command,
): ToolDefinition {
  return defineTool(
    { id, command, icon, shortcut, group: 'unwrap', mode: 'edit', level: 'advanced' },
    (session) => {
      layOut(session, build);
    },
  );
}

export const unwrapTools: readonly ToolDefinition[] = [
  {
    ...defineTool(
      {
        ...{ id: 'unwrapPanel', command: null, icon: icons.UnwrapIcon, group: 'surface' },
        ...{ shortcut: { code: 'F10', ctrl: true }, mode: 'edit', level: 'advanced' },
      },
      () => {
        const { unwrapIsOpen, openUnwrap } = useUi.getState();
        openUnwrap(!unwrapIsOpen);
      },
    ),
    isOn: ({ unwrapIsOpen }) => unwrapIsOpen,
  },
  layOutTool(
    'layOutSquare',
    { code: 'F6', ctrl: true },
    icons.LayOutSquareIcon,
    'object.unwrap',
    (objects) => ({ name: 'object.unwrap', params: { objects, layout: 'square' } }),
  ),
  layOutTool(
    'packPlaces',
    { code: 'F7', ctrl: true },
    icons.PackPlacesIcon,
    'object.packPlaces',
    (objects) => ({ name: 'object.packPlaces', params: { objects } }),
  ),
  layOutTool(
    'layOutPieces',
    { code: 'F8', ctrl: true },
    icons.LayOutPiecesIcon,
    'object.unwrap',
    (objects) => ({ name: 'object.unwrap', params: { objects, layout: 'pieces' } }),
  ),
];
