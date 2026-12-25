/** For tests only: the real core, a 3D view without a screen, and a clock that stands still. */
import { readFileSync } from 'node:fs';
import { initSync } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { createSession, type CoreSession } from '../session';
import type { CameraState } from '../viewport';
import { createTutorial, type LessonCamera, type Tutorial } from './engine';
import type { Lesson } from './types';

/** Node cannot fetch file URLs, so the core gets its bytes by hand. Call it in `beforeAll`. */
export function loadCore(): void {
  const file = new URL('../../crates/core-wasm/pkg/polyfinch_core_bg.wasm', import.meta.url);
  initSync({ module: readFileSync(file) });
}

/** The start scene of a lesson, from the disk instead of the program. */
export const readScene = (folder: string, file: string): Uint8Array =>
  new Uint8Array(readFileSync(new URL(`../../lessons/${folder}/${file}`, import.meta.url)));

export function fakeCamera(session: CoreSession): LessonCamera {
  let camera: CameraState = { target: [0, 0, 0], distance: 6, yaw: 0.6, pitch: 0.5, flat: false };
  const listeners = new Set<(camera: CameraState) => void>();
  function setCamera(next: CameraState) {
    camera = next;
    listeners.forEach((listener) => {
      listener(camera);
    });
  }
  function whereAllIsSeen(): CameraState | null {
    const [first] = session.objects();
    if (!first) return null;
    const middle = (axis: 0 | 1 | 2) => (first.boundsMin[axis] + first.boundsMax[axis]) / 2;
    return { ...camera, target: [middle(0), middle(1), middle(2)] };
  }
  const straight = { front: 0, right: Math.PI / 2, back: Math.PI, left: -Math.PI / 2 };
  return {
    getCamera: () => camera,
    setCamera,
    subscribeCamera(listener) {
      listeners.add(listener);
      listener(camera);
      return () => listeners.delete(listener);
    },
    viewFrom(side) {
      const isWall = side !== 'top' && side !== 'bottom';
      const pitch = isWall ? 0 : side === 'top' ? Math.PI / 2 : -Math.PI / 2;
      setCamera({ ...camera, yaw: isWall ? straight[side] : 0, pitch });
    },
    showAll() {
      const next = whereAllIsSeen();
      if (next) setCamera(next);
    },
    whereAllIsSeen,
  };
}

export interface Bench {
  session: CoreSession;
  camera: LessonCamera;
  tutorial: Tutorial;
  /** Everything that was saved, the last one at the end. */
  saved: string[];
  clock: { time: number };
}

export async function createBench(
  lessons: readonly Lesson[],
  progress: string | null = null,
): Promise<Bench> {
  const session = await createSession();
  const camera = fakeCamera(session);
  const saved: string[] = [];
  const clock = { time: 0 };
  const tutorial = createTutorial({
    ...{ session, lessons, progress },
    saveProgress: (contents) => saved.push(contents),
    openScene: ({ id, startScene }) => {
      if (startScene === undefined) session.begin();
      else session.open(readScene(id, startScene));
      return Promise.resolve(true);
    },
    now: () => clock.time,
  });
  tutorial.attachCamera(camera);
  return { session, camera, tutorial, saved, clock };
}
