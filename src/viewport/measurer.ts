/** The measuring tool: the real distance between two places on the model or on the ground. */
import type { CoreSession } from '../session';
import { project, rayThrough, type ScreenSize } from './camera';
import type { Drag } from './gestures';
import type { CameraState, Measurement, ScreenPoint } from './types';
import { subtract, type Vec3 } from './vectors';

/** CSS pixels within which a corner of the face under the pointer is taken instead. */
const CORNER_REACH = 12;

interface MeasurerOptions {
  session: Pick<CoreSession, 'rayQuery' | 'faceCorners'>;
  camera: () => CameraState;
  /** Always up to date; read again at every use. */
  size: ScreenSize;
  onChange: (measurement: Measurement | null) => void;
}

export interface Measurer {
  start(point: ScreenPoint): Drag | null;
  clear(): void;
  /** Tells the new place on the screen after the camera has moved. */
  refresh(): void;
}

export function createMeasurer({ session, camera, size, onChange }: MeasurerOptions): Measurer {
  let line: { from: Vec3; to: Vec3 } | null = null;

  function refresh() {
    if (!line) return;
    const [from, to] = [line.from, line.to].map((point) => project(camera(), size, point));
    if (from && to) onChange({ from, to, offset: subtract(line.to, line.from) });
    else onChange(null); // Behind the viewer; it comes back when the camera does.
  }
  function clear() {
    if (!line) return;
    line = null;
    onChange(null);
  }

  function placeAt(pointer: ScreenPoint): Vec3 | null {
    const ray = rayThrough(camera(), pointer, size);
    const hit = session.rayQuery(ray);
    if (!hit) return onGround(ray);
    let nearest: Vec3 = hit.point;
    let reach = CORNER_REACH;
    for (const corner of session.faceCorners(hit.object, hit.face)) {
      const place = project(camera(), size, corner);
      const away = place ? Math.hypot(place.x - pointer.x, place.y - pointer.y) : Infinity;
      if (away < reach) [nearest, reach] = [corner, away];
    }
    return nearest;
  }

  return {
    clear,
    refresh,
    start(pointer) {
      clear();
      const from = placeAt(pointer);
      if (!from) return null;
      return {
        move(point) {
          const to = placeAt(point);
          if (!to) return; // The sky has no distance; the last place stays.
          line = { from, to };
          refresh();
        },
        finish: () => undefined,
        cancel: clear,
      };
    },
  };
}

function onGround({ origin, direction }: ReturnType<typeof rayThrough>): Vec3 | null {
  const distance = -origin[2] / direction[2];
  if (!Number.isFinite(distance) || distance <= 0) return null;
  return [origin[0] + direction[0] * distance, origin[1] + direction[1] * distance, 0];
}
