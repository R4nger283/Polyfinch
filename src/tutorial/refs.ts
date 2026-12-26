/** Turns what lessons write instead of numbers into objects, points and faces of the scene. */
import type { CoreSession, ObjectId, ObjectInfo } from '../session';
import { asEdited } from '../viewport';
import { carriersOf } from './checks/scene.ts';
import type { Aliases, FaceOf, FaceSide, Place, PlaceIn } from './types';

type Vec3 = [number, number, number];

/** Null when the object was never named or is gone. */
export function findObject(
  ref: string | undefined,
  aliases: Aliases,
  objects: readonly ObjectInfo[],
): ObjectInfo | null {
  if (ref === undefined) return null;
  if (ref.startsWith('@')) {
    const id = aliases[ref.slice(1)];
    return objects.find((object) => object.id === id) ?? null;
  }
  const name = ref.slice('name:'.length);
  return objects.find((object) => object.name.custom === name) ?? null;
}

const isRef = (value: unknown): value is string =>
  typeof value === 'string' && /^(@|name:)/.test(value);

/** How far from the edge a leg stands, as a share of the length. */
const NEAR_EDGE = 0.07;

/**
 * Is it on the right, is it at the back? Around the object, the left one at the back last: a copy
 * appears beside the one it was made of, and there it would be hidden behind the object.
 */
const cornersInOrder = [
  [false, false],
  [true, false],
  [true, true],
  [false, true],
] as const;

/** The object that a place belongs to. */
export const ownerOf = (place: Place): string => ('in' in place ? place.in : place.freeCornerOf);

/** Null when all four corners are taken. */
export function pointOf(
  place: Place,
  owner: ObjectInfo,
  objects: readonly ObjectInfo[],
): Vec3 | null {
  if ('in' in place) return pointIn(place, owner);
  const taken = new Set(carriersOf(owner, objects).map(String));
  const free = cornersInOrder.find((corner) => !taken.has(String(corner)));
  if (!free) return null;
  const [x, y] = free.map((isFar) => (isFar ? 1 - NEAR_EDGE : NEAR_EDGE));
  return pointIn({ at: [x ?? 0, y ?? 0] }, owner);
}

function pointIn({ at }: Pick<PlaceIn, 'at'>, { boundsMin, boundsMax }: ObjectInfo): Vec3 {
  const along = (axis: 0 | 1 | 2, share: number) =>
    boundsMin[axis] + share * (boundsMax[axis] - boundsMin[axis]);
  const [x, y, z] = at;
  return [along(0, x), along(1, y), z === undefined ? 0 : along(2, z)];
}

/** From the middle of the object to where the eye is. */
const eyes: Record<FaceSide, Vec3> = {
  top: [0, 0, 1],
  bottom: [0, 0, -1],
  front: [0, -1, 0],
  back: [0, 1, 0],
  left: [-1, 0, 0],
  right: [1, 0, 0],
};

/**
 * The number of the face, which only counts until the shape of the object changes. While the object
 * is being edited it is one of those that can be selected, not of what its effects make of them.
 */
export function faceOf(
  session: CoreSession,
  { face, at = [0.5, 0.5, 0.5] }: Omit<FaceOf, 'of'>,
  object: ObjectInfo,
): number | null {
  const isEdited = session.editInfo()?.object === object.id;
  const eye = eyes[face];
  const place = pointIn({ at }, object);
  // Its effects may have made it smaller.
  const { boundsMin, boundsMax } = isEdited ? asEdited(object) : object;
  const size = Math.max(...boundsMax.map((high, axis) => high - (boundsMin[axis] ?? 0)));
  const from = (axis: 0 | 1 | 2) => {
    if (eye[axis] === 0) return place[axis];
    // Just outside the box, so that nothing that stands around it is in the way.
    return (eye[axis] > 0 ? boundsMax : boundsMin)[axis] + eye[axis] * size * 1e-3;
  };
  const origin: Vec3 = [from(0), from(1), from(2)];
  const direction: Vec3 = [-eye[0], -eye[1], -eye[2]];
  if (isEdited) {
    const sight = { eye: null, direction, through: false };
    const found = session.elementQuery({ origin, direction }, 'faces', 0, sight)?.elements;
    return found && 'faces' in found ? (found.faces[0] ?? null) : null;
  }
  const hit = session.rayQuery({ origin, direction });
  return hit?.object === object.id ? hit.face : null;
}

/** Something that a lesson speaks of is not there (any more). */
export class MissingObject extends Error {
  constructor(readonly ref: string) {
    super(`The lesson speaks of ${ref}, which is not in the scene`);
    this.name = 'MissingObject';
  }
}

/** Goes through the parameters of a command and fills in everything that is described. */
export function resolveParams(value: unknown, session: CoreSession, aliases: Aliases): unknown {
  const objects = session.objects();
  function find(ref: string): ObjectInfo {
    const object = findObject(ref, aliases, objects);
    if (!object) throw new MissingObject(ref);
    return object;
  }
  function resolve(part: unknown): unknown {
    if (isRef(part)) return find(part).id;
    if (Array.isArray(part)) return part.map(resolve);
    if (typeof part !== 'object' || part === null) return part;
    if ('in' in part || 'freeCornerOf' in part) {
      const owner = ownerOf(part as Place);
      const point = pointOf(part as Place, find(owner), objects);
      if (!point) throw new MissingObject(`a free corner of ${owner}`);
      return point;
    }
    if ('face' in part) {
      const { of, ...where } = part as FaceOf;
      const found = faceOf(session, where, find(of));
      if (found === null) throw new MissingObject(`${of} (${where.face})`);
      return found;
    }
    return Object.fromEntries(Object.entries(part).map(([key, inner]) => [key, resolve(inner)]));
  }
  return resolve(value);
}

/** For tests in a `where` of a command: ids instead of names, everything else as it is. */
export function resolveValue<T>(
  value: T,
  aliases: Aliases,
  objects: readonly ObjectInfo[],
): T | ObjectId | null {
  return isRef(value) ? (findObject(value, aliases, objects)?.id ?? null) : value;
}
