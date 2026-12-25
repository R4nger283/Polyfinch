import type { CameraState } from '../../viewport';
import type { FaceSide, Value } from '../types';
import { defineCheck, distance, type Check, type CheckContext } from './check.ts';

/** Compares the camera with how it was when the step began. */
const ofCamera =
  <T extends Record<string, Value>>(
    measure: (camera: CameraState, old: CameraState, context: CheckContext) => T | null,
  ) =>
  (context: CheckContext) => {
    const { camera } = context.now;
    return camera && measure(camera, context.before.camera ?? camera, context);
  };

/** Between two directions in radians, the short way round. */
function angleBetween(a: number, b: number): number {
  const turn = Math.abs(a - b) % (2 * Math.PI);
  return Math.min(turn, 2 * Math.PI - turn);
}

const STRAIGHT = 0.03;
const walls: readonly [FaceSide, yaw: number][] = [
  ['front', 0],
  ['right', Math.PI / 2],
  ['back', Math.PI],
  ['left', -Math.PI / 2],
];

/** From which side the camera looks straight at the model; null when it looks at an angle. */
function sideOf({ yaw, pitch }: CameraState): FaceSide | null {
  if (Math.abs(pitch) > Math.PI / 2 - STRAIGHT) return pitch > 0 ? 'top' : 'bottom';
  if (Math.abs(pitch) > STRAIGHT) return null;
  return walls.find(([, angle]) => angleBetween(yaw, angle) <= STRAIGHT)?.[0] ?? null;
}

export const cameraChecks = {
  /** Radians since the step began, in whichever direction. */
  'camera.turn': defineCheck(
    'nothing',
    ['angle'],
    ofCamera((camera, old) => ({
      angle: Math.max(angleBetween(camera.yaw, old.yaw), Math.abs(camera.pitch - old.pitch)),
    })),
  ),
  /** 2 is twice as near or twice as far as when the step began. */
  'camera.zoom': defineCheck(
    'nothing',
    ['times'],
    ofCamera((camera, old) => ({
      times: Math.max(camera.distance / old.distance, old.distance / camera.distance),
    })),
  ),
  /** How far the view has slid since the step began, as a share of the distance to the model. */
  'camera.slide': defineCheck(
    'nothing',
    ['share'],
    ofCamera((camera, old) => ({ share: distance(camera.target, old.target) / camera.distance })),
  ),
  'camera.side': defineCheck(
    'nothing',
    ['side'],
    ofCamera((camera) => ({ side: sideOf(camera) })),
  ),
  /** How far the view has slid from where Show All takes it, as a share of the distance to it. */
  'camera.framing': defineCheck(
    'nothing',
    ['off'],
    ofCamera((camera, _, { now: { overview } }) => {
      return overview && { off: distance(camera.target, overview.target) / camera.distance };
    }),
  ),
} satisfies Record<string, Check>;
