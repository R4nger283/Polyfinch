/** How the user looks at the scene, in the words of the core's queries. */
import type { ScreenView, Sight } from '../session';
import { cameraBasis, eyePosition, metresPerPixel, rayThrough, type ScreenSize } from './camera';
import type { CameraState } from './types';

/** `through`: surfaces can be seen through, so that what lies behind them counts too. */
export function sightOf(camera: CameraState, through: boolean): Sight {
  const { back } = cameraBasis(camera);
  return {
    eye: camera.flat ? null : eyePosition(camera),
    direction: [-back[0], -back[1], -back[2]],
    through,
  };
}

/** The whole view, for looking at things where they appear on the screen, in CSS pixels. */
export function screenViewOf(camera: CameraState, size: ScreenSize, through: boolean): ScreenView {
  const { width, height } = size;
  const corner = (x: number, y: number) => rayThrough(camera, { x, y }, size);
  return {
    corners: [corner(0, 0), corner(width, 0), corner(width, height), corner(0, height)],
    size: [width, height],
    sight: sightOf(camera, through),
  };
}

/** CSS pixels as the core measures them: metres, or in perspective metres at a distance of one. */
export const reachOf = ({ flat, distance }: CameraState, size: ScreenSize, pixels: number) =>
  pixels * metresPerPixel(flat ? distance : 1, size);
