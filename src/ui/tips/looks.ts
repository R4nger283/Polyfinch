/** What a tip has to know about the model and cannot read from its numbers. Nothing changes here. */
import type { CoreSession, ObjectInfo } from '../../session';
import {
  eyePosition,
  project,
  rayThrough,
  type CameraState,
  type ScreenSize,
} from '../../viewport';

/** Smaller than this many CSS pixels nobody recognises anything. */
const SMALLEST = 4;

type Box = Pick<ObjectInfo, 'boundsMin' | 'boundsMax'>;

/** Whether any of it can be seen in the picture. In case of doubt it can. */
export function isInView(boxes: readonly Box[], camera: CameraState, size: ScreenSize): boolean {
  // Before the view has a size there is nothing to say about it.
  if (size.width <= 0 || size.height <= 0) return true;
  return boxes.some((box) => {
    if (isWithin(box, camera)) return true;
    const places = cornersOf(box).map((corner) => project(camera, size, corner));
    const seen = places.filter((place) => place !== null);
    if (seen.length === 0) return false;
    // It reaches from in front of the eye to behind it, and so past the picture on some side.
    if (seen.length < places.length) return true;
    const range = (key: 'x' | 'y') => {
      const values = seen.map((place) => place[key]);
      return [Math.min(...values), Math.max(...values)] as const;
    };
    const [[left, right], [top, bottom]] = [range('x'), range('y')];
    if (right < 0 || left > size.width || bottom < 0 || top > size.height) return false;
    return Math.max(right - left, bottom - top) >= SMALLEST;
  });
}

/** Whether the eye is there. In the flat view it is nowhere in particular. */
function isWithin({ boundsMin, boundsMax }: Box, camera: CameraState): boolean {
  if (camera.flat) return false;
  return eyePosition(camera).every(
    (value, axis) => value >= (boundsMin[axis] ?? 0) && value <= (boundsMax[axis] ?? 0),
  );
}

/** Whether the eye has got into a model, so that the middle of the view shows its inner side. */
export function isInsideModel(session: CoreSession, camera: CameraState, size: ScreenSize) {
  if (!session.objects().some((object) => object.visible && isWithin(object, camera))) return false;
  const ray = rayThrough(camera, { x: size.width / 2, y: size.height / 2 }, size);
  const hit = session.rayQuery(ray);
  const object = session.objects().find(({ id }) => id === hit?.object);
  if (!hit || !object || !isWithin(object, camera)) return false;
  const corners = session.faceCorners(hit.object, hit.face);
  // Twice the area, seen along the line of sight: more than nothing means from behind.
  const seen = corners.reduce((sum, [ax, ay, az], index) => {
    const [bx, by, bz] = corners[(index + 1) % corners.length] ?? [ax, ay, az];
    const [x, y, z] = ray.direction;
    return sum + x * (ay * bz - az * by) + y * (az * bx - ax * bz) + z * (ax * by - ay * bx);
  }, 0);
  return seen > 0;
}

function cornersOf({ boundsMin: min, boundsMax: max }: Box): [number, number, number][] {
  return [min[0], max[0]].flatMap((x) =>
    [min[1], max[1]].flatMap((y) =>
      [min[2], max[2]].map((z): [number, number, number] => [x, y, z]),
    ),
  );
}

/** Whether the faces of a closed body look inwards: what they enclose is then less than nothing. */
export function looksInwards(session: CoreSession, { meshId, localMin, localMax }: ObjectInfo) {
  const room = localMax.reduce((product, value, axis) => product * (value - localMin[axis]!), 1);
  const enclosed = session.withRenderBuffers(meshId, ({ positions, indices }) => {
    let sum = 0;
    // Counted from a corner of the box, so that a body far from its origin loses no digits.
    const at = (index: number, axis: 0 | 1 | 2) =>
      (positions[3 * (indices[index] ?? 0) + axis] ?? 0) - localMin[axis];
    for (let a = 0; a < indices.length; a += 3) {
      const [b, c] = [a + 1, a + 2];
      sum +=
        at(a, 0) * (at(b, 1) * at(c, 2) - at(b, 2) * at(c, 1)) +
        at(a, 1) * (at(b, 2) * at(c, 0) - at(b, 0) * at(c, 2)) +
        at(a, 2) * (at(b, 0) * at(c, 1) - at(b, 1) * at(c, 0));
    }
    return sum / 6;
  });
  return enclosed < -1e-6 * room;
}
