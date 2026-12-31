import type { CoreSession, FlatInfo } from '../../session';
import { signedArea } from './flat';

/** The surface of the edited object in its picture, ready to be drawn. */
export interface FlatShapes {
  info: FlatInfo;
  /** Around the pieces, and between the faces of a piece. */
  outlines: Path2D;
  lines: Path2D;
  /** The selected faces. */
  marked: Path2D;
}

const known = new WeakMap<CoreSession, { revision: number; shapes: FlatShapes | null }>();

/** Null while nothing is being edited. Calculated once for each step, whoever asks. */
export function flatShapes(session: CoreSession): FlatShapes | null {
  const { revision } = session;
  const last = known.get(session);
  if (last?.revision === revision) return last.shapes;
  const shapes = session.editInfo() ? readShapes(session) : null;
  known.set(session, { revision, shapes });
  return shapes;
}

const readShapes = (session: CoreSession): FlatShapes =>
  session.withFlatView((view, info) => ({
    info,
    outlines: linesOf(view.outlines),
    lines: linesOf(view.lines),
    marked: facesOf(view.markedCorners, view.markedCounts),
  }));

function linesOf(ends: Float32Array): Path2D {
  const path = new Path2D();
  for (let at = 0; at < ends.length; at += 4) {
    path.moveTo(ends[at] ?? 0, ends[at + 1] ?? 0);
    path.lineTo(ends[at + 2] ?? 0, ends[at + 3] ?? 0);
  }
  return path;
}

/**
 * All of them the same way around: where two lie on each other in opposite ways, as on both halves
 * of a mirrored shape, the canvas would count that as outside.
 */
function facesOf(corners: Float32Array, counts: Uint32Array): Path2D {
  const path = new Path2D();
  let first = 0;
  for (const count of counts) {
    const isTurnedOver = signedArea(corners, first, count) < 0;
    // Back to the first one with a line: `closePath` looks at the whole path every time.
    for (let corner = 0; corner <= count; corner += 1) {
      const place = corner % count;
      const at = 2 * (first + (isTurnedOver ? count - 1 - place : place));
      const [x, y] = [corners[at] ?? 0, corners[at + 1] ?? 0];
      if (corner === 0) path.moveTo(x, y);
      else path.lineTo(x, y);
    }
    first += count;
  }
  return path;
}
