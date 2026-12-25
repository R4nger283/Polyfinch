/** Holes: objects that are cut out of what is solid in their group. */
import type { CoreSession, ObjectId } from '../../session';
import * as icons from '../icons';
import { useUi } from '../state/store';
import { defineTool } from './editTools';
import type { ToolDefinition } from './registry';
import { refusePictures, selectedIds } from './selected';

const chosenShapes = (session: CoreSession) =>
  session.objects().filter(({ selected, image }) => selected && !image);

/** Chosen again it makes them solid again. */
export const holeTool: ToolDefinition = defineTool(
  {
    ...{ id: 'makeHole', icon: icons.HoleIcon, command: 'object.setHole', level: 'basic' },
    ...{ shortcut: { code: 'KeyH', ctrl: true }, group: 'object', mode: 'object' },
  },
  (session) => {
    refusePictures(session);
    const hole = !chosenShapes(session).every((object) => object.hole);
    session.execute({ name: 'object.setHole', params: { objects: selectedIds(session), hole } });
    // In a group with something solid it is seen what has become of it.
    if (chosenShapes(session).some(({ role }) => role === 'hole')) {
      useUi.getState().notify({ kind: 'holeMade' });
    }
  },
);

/** With holes among them, a group that looks as before would be a riddle. */
export function groupSelected(session: CoreSession, objects: ObjectId[]): void {
  session.execute({ name: 'group.create', params: { objects, text: '' } });
  const chosen = chosenShapes(session);
  if (!chosen.some(({ hole }) => hole)) return;
  const solid = chosen.filter(({ hole }) => !hole);
  if (solid.length === 0) useUi.getState().notify({ kind: 'holeNeedsSolid' });
  else if (solid.every(({ uncut }) => uncut === 'notTouching')) {
    useUi.getState().notify({ kind: 'holeMisses' });
  }
}
