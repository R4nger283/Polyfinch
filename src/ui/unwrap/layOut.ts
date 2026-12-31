import i18next from 'i18next';
import type { Command, CoreSession, Layout, ObjectId } from '../../session';
import { prepared } from '../color/putPicture';
import { showProblem } from '../errors/showProblem';
import { objectName } from '../scene/objectName';
import { useUi } from '../state/store';
import { attempt } from '../tools/runTool';
import { changeSomething } from '../tools/selected';

/** Cuts the surface at its seams as they are now, also if the object is no longer edited. */
export function layOutAnew(session: CoreSession, object: ObjectId, layout: Layout): void {
  carryOut(session, object, { name: 'object.unwrap', params: { objects: [object], layout } });
}

/**
 * Lays the surface of the edited object out in another way and shows it. For a large one it happens
 * beside the window.
 */
export function layOut(session: CoreSession, build: (objects: ObjectId[]) => Command): void {
  const edited = session.editInfo()?.object;
  if (edited === undefined) return;
  useUi.getState().openUnwrap(true);
  carryOut(session, edited, build([edited]));
}

function carryOut(session: CoreSession, id: ObjectId, command: Command): void {
  const object = session.objects().find((it) => it.id === id);
  const name = object ? objectName(i18next.t, object.name) : '';
  void prepared(session, command, name).then(() => {
    attempt(() => {
      changeSomething(session, command);
    });
  }, showProblem);
}
