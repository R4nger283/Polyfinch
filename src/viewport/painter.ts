/** Paint on its way onto the model, from a button outside of the 3D view. */
import { CoreError, type Command, type CoreSession, type Paint } from '../session';
import { rayThrough, type ScreenSize } from './camera';
import type { Brought } from './pull';
import { sightOf } from './sight';
import type { CameraState, ScreenPoint } from './types';

interface PainterOptions {
  session: Pick<
    CoreSession,
    'cancel' | 'commit' | 'editInfo' | 'elementQuery' | 'paintQuery' | 'preview'
  >;
  camera: () => CameraState;
  /** Always up to date; read again at every use. */
  size: ScreenSize;
  /** Whether one sees through everything, so that faces behind others can be meant as well. */
  isThrough: () => boolean;
  onProblem: (error: CoreError) => void;
}

/**
 * What is under the pointer shows the paint already, and keeps it when the button is let go: a
 * whole object, or in the middle of editing a face. One of the selected faces stands for them all.
 */
export function bringPaint(options: PainterOptions, paint: Paint): Brought {
  const { session, camera, size, isThrough, onProblem } = options;
  /** What has the paint now; the same place again needs no work. */
  let shown: string | null = null;
  let hasBegun = false;
  let stands = false;
  /** Said once is enough. */
  let refused = false;

  function commandAt(point: ScreenPoint): Command | null {
    const ray = rayThrough(camera(), point, size);
    if (!session.editInfo()) {
      const hit = session.paintQuery(ray);
      const params = hit && { objects: [hit.object], paint };
      return params && { name: 'object.setMaterial', params };
    }
    const hit = session.elementQuery(ray, 'faces', 0, sightOf(camera(), isThrough()));
    if (!hit || !('faces' in hit.elements)) return null;
    const { faces } = hit.elements;
    return { name: 'mesh.setMaterial', params: hit.selected ? { paint } : { paint, faces } };
  }
  function leave() {
    if (hasBegun) session.cancel();
    [shown, hasBegun, stands] = [null, false, false];
  }

  return {
    move(point) {
      const command = commandAt(point);
      const next = command && JSON.stringify(command);
      if (next === shown) return;
      leave();
      shown = next;
      if (!command) return;
      hasBegun = true;
      try {
        session.preview(command);
      } catch (error) {
        if (!(error instanceof CoreError) || error.code === 'core.crashed') throw error;
        // It looks like that already: letting go there is fine, and changes nothing.
        if (error.code === 'edit.nothingChanges' || refused) return;
        refused = true;
        onProblem(error);
        return;
      }
      stands = true;
    },
    // Without a last update: the hand often twitches while letting go of the button.
    finish() {
      if (stands) session.commit();
      else leave();
    },
    cancel: leave,
    leave,
    stands: () => stands,
  };
}
