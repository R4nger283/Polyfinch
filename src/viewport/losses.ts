import type { CoreSession, ObjectInfo } from '../session';
import type { Loss } from './types';

/** With fewer triangles than this, the memory of the graphics card is not the reason. */
const LARGE = 500_000;
/** What was sent so long ago is there, and not to blame for what happens now. */
const RECENT_MS = 10_000;
/** Twice in such a time is no coincidence. */
const AGAIN_MS = 60_000;
/** The browser needs about one second to bring the graphics card back, if it does. */
const PATIENCE_MS = 3000;

/**
 * When the graphics card loses everything, the browser brings it back most of the time, and all is
 * drawn anew. But if its memory was not enough, the same would happen over and over. Then effects
 * have to make less, and what is too large without them is not drawn any more.
 */
export function createLosses(session: CoreSession, onChange: (loss: Loss | null) => void) {
  let known: Loss | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let lastTime = -Infinity;
  /** So many triangles are too many. */
  let limit = Infinity;

  function tell(loss: Loss | null) {
    if (loss === known) return;
    known = loss;
    onChange(loss);
  }

  return {
    /** `sentAt`: when a whole shape last needed room, as of `performance.now()`. */
    lost(sentAt: number) {
      clearTimeout(timer);
      timer = setTimeout(() => {
        tell('gone');
      }, PATIENCE_MS);
      const now = performance.now();
      const triangles = countTriangles(session.objects());
      if (triangles < LARGE || now - sentAt > RECENT_MS || session.showLess()) return;
      if (now - lastTime < AGAIN_MS) limit = Math.min(limit, triangles);
      lastTime = now;
    },
    restored() {
      clearTimeout(timer);
      tell(null);
    },
    /** Whether everything can be drawn, as far as anybody knows. Not to be asked while lost. */
    isThereRoom(): boolean {
      const isRoom = limit === Infinity || countTriangles(session.objects()) < limit;
      tell(isRoom ? null : 'tooLarge');
      return isRoom;
    },
    dispose() {
      clearTimeout(timer);
    },
  };
}

/** Equal shapes are there once. */
function countTriangles(objects: readonly ObjectInfo[]): number {
  const shapes = new Map(objects.map(({ shapeId, triangleCount }) => [shapeId, triangleCount]));
  return [...shapes.values()].reduce((sum, count) => sum + count, 0);
}
