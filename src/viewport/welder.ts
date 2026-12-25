/** Pulls a point onto another one, so that they become one as soon as the button is let go. */
import { CoreError, type CoreSession } from '../session';
import { cameraBasis, project, rayThrough, type ScreenSize } from './camera';
import type { Drag } from './gestures';
import { reachOf, sightOf } from './sight';
import type { CameraState, DragInfo, ScreenPoint } from './types';
import { dot, moved, subtract, type Vec3 } from './vectors';

/** How far beside a point it is taken, and how near another one has to be, in CSS pixels. */
const REACH = 14;

interface WelderOptions {
  session: Pick<CoreSession, 'editInfo' | 'elementQuery' | 'execute'>;
  camera: () => CameraState;
  /** Always up to date; read again at every use. */
  size: ScreenSize;
  /** Whether the surfaces can be seen through, so that points behind them count too. */
  isThrough: () => boolean;
  requestDraw: () => void;
  onDrag: (info: DragInfo | null) => void;
  onProblem: (error: CoreError) => void;
}

export interface Welder {
  /** Null when there is no point. */
  start(point: ScreenPoint): Drag | null;
  /** From the point that was taken to where it would go; empty while nothing is dragged. */
  guide(): readonly Vec3[];
}

export function createWelder(options: WelderOptions): Welder {
  const { session, camera, size, isThrough, requestDraw, onDrag, onProblem } = options;
  let guide: readonly Vec3[] = [];

  function pointAt(place: ScreenPoint) {
    const ray = rayThrough(camera(), place, size);
    const reach = reachOf(camera(), size, REACH);
    const hit = session.elementQuery(ray, 'points', reach, sightOf(camera(), isThrough()));
    const point = hit && 'points' in hit.elements ? hit.elements.points[0] : undefined;
    return hit && point !== undefined ? { ...hit, point } : null;
  }

  /** Under the pointer, as far away as the point that was taken. */
  function beside(pointer: ScreenPoint, from: Vec3): Vec3 {
    const { origin, direction } = rayThrough(camera(), pointer, size);
    const { back } = cameraBasis(camera());
    const distance = dot(subtract(from, origin), back) / dot(direction, back);
    return moved(origin, direction, distance);
  }

  return {
    guide: () => guide,
    start(pointer) {
      const taken = pointAt(pointer);
      if (!taken) return null;
      // Only this one goes to the target, whatever else is selected.
      const edited = session.editInfo();
      if (!taken.leads || edited?.kind !== 'points' || edited.selected !== 1) {
        const params = { elements: taken.elements, how: 'replace' } as const;
        session.execute({ name: 'edit.select', params });
      }
      const from = taken.place;
      let to: number | null = null;
      const end = () => {
        guide = [];
        onDrag(null);
        requestDraw();
      };
      return {
        move(at) {
          const found = pointAt(at);
          const target = found && found.point !== taken.point ? found : null;
          to = target?.point ?? null;
          guide = [from, target?.place ?? beside(at, from)];
          const dock = target && project(camera(), size, target.place);
          onDrag({ kind: 'weld', ...at, dock, reach: null, typed: null });
          requestDraw();
        },
        finish() {
          end();
          if (to === null) return; // Let go beside every point: nothing was meant.
          try {
            session.execute({ name: 'mesh.weld', params: { to } });
          } catch (error) {
            if (!(error instanceof CoreError) || error.code === 'core.crashed') throw error;
            onProblem(error);
          }
        },
        cancel: end,
      };
    },
  };
}
