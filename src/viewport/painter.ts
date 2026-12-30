/** Paint on its way onto the model, from a button outside of the 3D view. */
import {
  CoreError,
  type Command,
  type CoreSession,
  type JobControl,
  type SavedPaint,
  type Surfaces,
} from '../session';
import { rayThrough, type ScreenSize } from './camera';
import type { Brought } from './pull';
import { sightOf } from './sight';
import type { CameraState, CarryOut, Coat, ScreenPoint } from './types';

interface SurfaceOptions {
  session: Pick<CoreSession, 'editInfo' | 'elementQuery' | 'paintQuery'>;
  camera: () => CameraState;
  /** Always up to date; read again at every use. */
  size: ScreenSize;
  /** Whether one sees through everything, so that faces behind others can be meant as well. */
  isThrough: () => boolean;
}

interface PainterOptions extends SurfaceOptions {
  session: SurfaceOptions['session'] &
    Pick<CoreSession, 'cancel' | 'commit' | 'prepare' | 'preview'>;
  onProblem: (error: CoreError) => void;
}

/** Paint that waits for its surface to be laid out flat. */
interface Waiting {
  command: Command | SavedPaint;
  job: AbortController;
  ready: Promise<void>;
  /** How far it is, and who wants to know. */
  part: number | null;
  onProgress?: JobControl['onProgress'];
}

/**
 * What somebody means who points at this place to paint it: a whole object, or in the middle of
 * editing a face. One of the selected faces stands for them all.
 */
export function surfaceUnder(options: SurfaceOptions, point: ScreenPoint): Surfaces | null {
  const { session, camera, size, isThrough } = options;
  const ray = rayThrough(camera(), point, size);
  if (!session.editInfo()) {
    const hit = session.paintQuery(ray);
    return hit && { objects: [hit.object] };
  }
  const hit = session.elementQuery(ray, 'faces', 0, sightOf(camera(), isThrough()));
  if (!hit || !('faces' in hit.elements)) return null;
  return { faces: hit.selected ? null : hit.elements.faces };
}

/**
 * What is under the pointer shows the paint already, and keeps it when the button is let go. A
 * large surface has to be laid out flat for a picture first; it follows as soon as that is done.
 */
export function bringPaint(options: PainterOptions, coat: Coat, carryOut: CarryOut): Brought {
  const { session, onProblem } = options;
  /** What has the paint now; the same place again needs no work. */
  let shown: string | null = null;
  let hasBegun = false;
  let stands = false;
  let awaited: Waiting | null = null;
  /** Said once is enough. */
  let refused = false;

  function commandFor(on: Surfaces): Command | SavedPaint {
    if (typeof coat === 'object' && 'saved' in coat) return { ...coat, on };
    const paint = coat;
    if ('objects' in on) return { name: 'object.setMaterial', params: { ...on, paint } };
    const { faces } = on;
    return { name: 'mesh.setMaterial', params: faces ? { paint, faces } : { paint } };
  }
  function leave() {
    if (hasBegun) session.cancel();
    awaited?.job.abort();
    [shown, hasBegun, stands, awaited] = [null, false, false, null];
  }
  function report(error: unknown) {
    if (!(error instanceof CoreError) || error.code === 'core.crashed') throw error;
    // It looks like that already: letting go there is fine, and changes nothing.
    if (error.code === 'edit.nothingChanges' || refused) return;
    refused = true;
    onProblem(error);
  }
  function show(command: Command | SavedPaint) {
    hasBegun = true;
    try {
      session.preview(command);
    } catch (error) {
      report(error);
      return;
    }
    stands = true;
  }
  /** Shows it at once, or as soon as its surface is ready. */
  function begin(command: Command | SavedPaint) {
    const job = new AbortController();
    let mine: Waiting | null = null;
    const ready = session.prepare(command, {
      signal: job.signal,
      onProgress(part) {
        if (!mine) return;
        mine.part = part;
        mine.onProgress?.(part);
      },
    });
    if (!ready) {
      show(command);
      return;
    }
    const waiting: Waiting = { command, job, ready, part: null };
    mine = awaited = waiting;
    ready.then(
      () => {
        if (awaited !== waiting) return;
        awaited = null;
        show(command);
      },
      (error: unknown) => {
        // Whoever goes on with it says so, and what was left does not matter any more.
        if (awaited !== waiting) return;
        awaited = null;
        report(error);
      },
    );
  }
  function handOver(waiting: Waiting) {
    carryOut(waiting.command, ({ signal, onProgress }) => {
      signal?.addEventListener('abort', () => {
        waiting.job.abort();
      });
      waiting.onProgress = onProgress;
      onProgress?.(waiting.part);
      return waiting.ready;
    });
  }

  return {
    move(point) {
      const on = surfaceUnder(options, point);
      const next = on && JSON.stringify(on);
      if (next === shown) return;
      leave();
      shown = next;
      if (!on) return;
      try {
        begin(commandFor(on));
      } catch (error) {
        report(error);
      }
    },
    // Without a last update: the hand often twitches while letting go of the button.
    finish() {
      const waiting = awaited;
      awaited = null;
      if (waiting) handOver(waiting);
      else if (stands) session.commit();
      else leave();
    },
    cancel: leave,
    leave,
    stands: () => stands || awaited !== null,
  };
}
