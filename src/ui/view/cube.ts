import type { CameraState, ViewSide } from '../../viewport';

type Angles = Pick<CameraState, 'yaw' | 'pitch'>;

/**
 * CSS space has x right, y down and z towards the reader. The cube is built so that at yaw 0 the
 * front (-Y in the scene) faces the reader: scene X = CSS x, scene Z = CSS -y, scene Y = CSS -z.
 */
const rotations: Record<ViewSide, string> = {
  front: 'rotateY(0deg)',
  right: 'rotateY(90deg)',
  back: 'rotateY(180deg)',
  left: 'rotateY(-90deg)',
  top: 'rotateX(90deg)',
  bottom: 'rotateX(-90deg)',
};

export const viewSides = Object.keys(rotations) as ViewSide[];

/** The camera goes around the model, so the cube turns the opposite way. */
export function cubeTurn({ yaw, pitch }: Angles): string {
  return `rotateX(${-pitch}rad) rotateY(${-yaw}rad)`;
}

/** Each face carries the whole transform (theme.css sets --cube-turn), so faces are independent. */
export function faceTransform(side: ViewSide): string {
  return `perspective(28rem) var(--cube-turn) ${rotations[side]} translateZ(calc(var(--cube-size) / 2))`;
}

/** Below this a face is too narrow to press: 0.45 of the 72 px cube is the 32 px minimum target. */
const minFacing = 0.45;

/** 1 when the side faces the camera, 0 when it is seen edge-on, negative when it is turned away. */
export function facing(side: ViewSide, { yaw, pitch }: Angles): number {
  switch (side) {
    case 'front':
      return Math.cos(yaw) * Math.cos(pitch);
    case 'back':
      return -Math.cos(yaw) * Math.cos(pitch);
    case 'right':
      return Math.sin(yaw) * Math.cos(pitch);
    case 'left':
      return -Math.sin(yaw) * Math.cos(pitch);
    case 'top':
      return Math.sin(pitch);
    case 'bottom':
      return -Math.sin(pitch);
  }
}

/**
 * Sides that cannot be pressed on the cube now. They wait in rows under it: looking straight at
 * the front hides the other five, and without this one would have to turn the view first.
 */
export function hiddenSides(camera: Angles): ViewSide[] {
  return viewSides.filter((side) => facing(side, camera) < minFacing);
}
