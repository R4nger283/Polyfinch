import i18next from 'i18next';
import type { Command, CoreSession } from '../../session';
import { prepared } from '../color/putPicture';
import { showProblem } from '../errors/showProblem';
import { objectName } from '../scene/objectName';
import { useUi } from '../state/store';
import { attempt } from './runTool';
import { changeSomething } from './selected';

/**
 * Makes the selected edges seams, or takes the marks away. A surface that has been laid out for a
 * picture is laid out anew by that; for a large one it happens beside the window. Pieces that
 * somebody has put where they are stay there, and it says so.
 */
export function sew(session: CoreSession, isSeam: boolean): void {
  const command: Command = { name: 'mesh.setSeam', params: { isSeam } };
  const edited = session.editInfo()?.object;
  const object = session.objects().find(({ id }) => id === edited);
  const name = object ? objectName(i18next.t, object.name) : '';
  void prepared(session, command, name).then(() => {
    attempt(() => {
      changeSomething(session, command);
      const now = session.editInfo();
      if (!now?.laid?.byHand) return;
      const { object, laid } = now;
      useUi.getState().notify({ kind: 'seamsWait', object, layout: laid.layout });
    });
  }, showProblem);
}
