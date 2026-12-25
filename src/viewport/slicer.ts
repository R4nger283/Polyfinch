/** Cuts with a plane: a line across the view, and the model as it will be while it is drawn. */
import { CoreError, type CoreSession } from '../session';
import { cameraBasis, rayThrough, type ScreenSize } from './camera';
import type { Drag } from './gestures';
import { ANGLE_STEP } from './transform-drag';
import type { CameraState, DragInfo, ScreenPoint } from './types';
import { cross, dot, moved, normalized, subtract, type Vec3 } from './vectors';

/** A line with fewer CSS pixels has no direction to speak of. */
const SHORTEST = 8;

export interface SlicerOptions {
  session: Pick<CoreSession, 'editInfo' | 'objects' | 'preview' | 'commit' | 'cancel'>;
  camera: () => CameraState;
  /** Always up to date; read again at every use. */
  size: ScreenSize;
  onDrag: (info: DragInfo | null) => void;
  onProblem: (error: CoreError) => void;
}

export interface Slicer {
  /** Lines in steps of 15 degrees; Ctrl does the opposite for as long as it is held. */
  setSnapping(snapping: boolean): void;
  start(from: ScreenPoint): Drag | null;
}

export function createSlicer(options: SlicerOptions): Slicer {
  const { session, camera, size, onDrag, onProblem } = options;
  let snapping = false;

  function start(from: ScreenPoint): Drag | null {
    const edited = session.editInfo();
    const object = session.objects().find(({ id }) => id === edited?.object);
    if (!edited || !object) return null;
    const { kind, selected, faces } = edited;
    const onlyFaces = kind === 'faces' && selected > 0 && selected < faces;
    const { boundsMin, boundsMax } = object;
    const middle = boundsMin.map((min, axis) => (min + (boundsMax[axis] ?? min)) / 2) as Vec3;
    let previewed = false;
    /** Why the line as it is now cuts nothing. Told only if it is left like that. */
    let problem: CoreError | null = null;
    const goBack = () => {
      if (previewed) session.cancel();
      previewed = false;
    };

    return {
      // A click still selects: which faces to cut, or beside the model none of them.
      mayBeClick: true,
      move(point, { ctrlKey }) {
        const to = snapping !== ctrlKey ? inSteps(from, point) : point;
        const [across, down] = [to.x - from.x, to.y - from.y];
        const steepness = Math.atan2(Math.abs(down), Math.abs(across));
        const nothing = { typed: null, dock: null, reach: null };
        onDrag({ ...nothing, ...to, kind: 'bisect', from, steepness, onlyFaces });
        problem = null;
        if (Math.hypot(across, down) < SHORTEST) {
          goBack();
          return;
        }
        const plane = planeThrough(camera(), size, from, to, middle);
        // A piece comes off, and the rest is a whole body again. Single faces only get a line:
        // without a part of them there would be a hole.
        const params = onlyFaces ? plane : { ...plane, keep: 'front' as const, close: true };
        try {
          session.preview({ name: 'mesh.bisect', params });
          previewed = true;
        } catch (error) {
          if (!(error instanceof CoreError) || error.code === 'core.crashed') throw error;
          goBack();
          const isMissed = error.code === 'edit.nothingChanges';
          problem = isMissed ? new CoreError('edit.cutMissed', 'error.edit.cutMissed') : error;
        }
      },
      finish() {
        onDrag(null);
        if (previewed) session.commit();
        else if (problem) onProblem(problem);
      },
      cancel() {
        onDrag(null);
        goBack();
      },
    };
  }

  return {
    start,
    setSnapping(next) {
      snapping = next;
    },
  };
}

/**
 * The plane that is seen as this line, because it runs along the line of sight. Its front is the
 * side of `middle`: whoever cuts something off means the smaller part.
 */
export function planeThrough(
  camera: CameraState,
  size: ScreenSize,
  from: ScreenPoint,
  to: ScreenPoint,
  middle: Vec3,
): { place: Vec3; direction: Vec3 } {
  const { origin, direction: sight } = rayThrough(camera, from, size);
  const { right, up } = cameraBasis(camera);
  const line = moved(moved([0, 0, 0], right, to.x - from.x), up, from.y - to.y);
  const direction = normalized(cross(sight, line));
  const height = dot(subtract(middle, origin), direction);
  return {
    // Not the origin: in the flat view that is too far away for the numbers of the core.
    place: moved(middle, direction, -height),
    direction: height < 0 ? [-direction[0], -direction[1], -direction[2]] : direction,
  };
}

/** The nearest place in one of the directions that are a multiple of 15 degrees. */
function inSteps(from: ScreenPoint, to: ScreenPoint): ScreenPoint {
  const [across, down] = [to.x - from.x, to.y - from.y];
  const angle = Math.atan2(down, across);
  const rounded = Math.round(angle / ANGLE_STEP) * ANGLE_STEP;
  const length = Math.hypot(across, down) * Math.cos(angle - rounded);
  return { x: from.x + Math.cos(rounded) * length, y: from.y + Math.sin(rounded) * length };
}
