/** Takes the colour of a place on the model, and paints with it what is selected. */
import { CoreError, type CoreSession, type Paint, type PaintHit } from '../session';
import { rayThrough, type ScreenSize } from './camera';
import type { Drag } from './gestures';
import type { CameraState, ScreenPoint } from './types';

interface ColorTakerOptions {
  session: Pick<CoreSession, 'editInfo' | 'execute' | 'objects' | 'paintQuery'>;
  camera: () => CameraState;
  /** Always up to date; read again at every use. */
  size: ScreenSize;
  onTaken: () => void;
  onProblem: (error: CoreError) => void;
}

export interface ColorTaker {
  /** Nothing happens where there is no model. */
  take(point: ScreenPoint): void;
  /** For a hand that moves while the button is down: the place where it is let go counts. */
  start(point: ScreenPoint): Drag;
}

/** Paint from the brush is only a colour. Whatever gets it stays as shiny as it is. */
function paintOf({ material, painted }: PaintHit): Paint {
  if (painted !== null) return { change: { color: painted } };
  return material === null ? 'plain' : { material };
}

export function createColorTaker(options: ColorTakerOptions): ColorTaker {
  const { session, camera, size, onTaken, onProblem } = options;

  function take(point: ScreenPoint) {
    const hit = session.paintQuery(rayThrough(camera(), point, size));
    if (!hit) return;
    const paint = paintOf(hit);
    try {
      if (session.editInfo()) session.execute({ name: 'mesh.setMaterial', params: { paint } });
      else {
        const painted = session.objects().filter(({ selected, image }) => selected && !image);
        const params = { objects: painted.map(({ id }) => id), paint };
        session.execute({ name: 'object.setMaterial', params });
      }
    } catch (error) {
      if (!(error instanceof CoreError) || error.code === 'core.crashed') throw error;
      onProblem(error);
      return;
    }
    onTaken();
  }

  return {
    take,
    start(point) {
      let last = point;
      return {
        move(next) {
          last = next;
        },
        finish() {
          take(last);
        },
        cancel: () => undefined,
      };
    },
  };
}
