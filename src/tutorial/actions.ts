import type { Command, CoreSession } from '../session';
import type { LessonCamera, LessonPrint } from './engine';
import { resolveParams } from './refs';
import type { Aliases, AutoAction } from './types';

interface Stage {
  session: CoreSession;
  /** Null without a 3D view; then nothing happens to the view. */
  view: LessonCamera | null;
  print: LessonPrint;
  showMaterials: () => void;
}

/** Does one thing of an `auto` list. */
export function act(action: AutoAction, stage: Stage, aliases: Aliases): void {
  const { session, view, print } = stage;
  if ('name' in action) {
    const { name, params } = action;
    // Lessons are played on the real core in `lessons.test.ts`, which would refuse a wrong one.
    session.execute({ name, params: resolveParams(params, session, aliases) } as Command);
    return;
  }
  if (action.ui === 'history.undo') {
    session.undo();
    return;
  }
  if (action.ui === 'print.check') {
    print.open();
    return;
  }
  if (action.ui === 'view.materials') {
    stage.showMaterials();
    return;
  }
  if (!view) return;
  const camera = view.getCamera();
  switch (action.ui) {
    case 'camera.turn': {
      const { yaw, pitch } = action.params;
      view.setCamera({ ...camera, yaw: camera.yaw + yaw, pitch: camera.pitch + pitch });
      return;
    }
    case 'camera.zoom':
      view.setCamera({ ...camera, distance: camera.distance / action.params.times });
      return;
    case 'camera.slide': {
      const [x, y, z] = camera.target;
      const way = action.params.share * camera.distance;
      const { yaw } = camera;
      const target: typeof camera.target = [x + Math.cos(yaw) * way, y + Math.sin(yaw) * way, z];
      view.setCamera({ ...camera, target });
      return;
    }
    case 'camera.side':
      view.viewFrom(action.params.side);
      return;
    case 'camera.showAll':
      view.showAll();
  }
}
