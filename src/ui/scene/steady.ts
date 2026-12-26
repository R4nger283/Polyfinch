import type { CoreSession, ObjectInfo } from '../../session';

/**
 * Reads like `read`, but gives the last value again as long as the new one says the same. Every
 * step of a drag changes the document, and whatever gets a new value then is drawn again.
 */
export function steady<T>(
  read: (session: CoreSession) => T,
  isSame: (last: T, now: T) => boolean,
): (session: CoreSession) => T {
  const known = new WeakMap<CoreSession, { seen: T; value: T }>();
  return (session) => {
    const now = read(session);
    const last = known.get(session);
    if (last && (last.seen === now || isSame(last.value, now))) {
      last.seen = now;
      return last.value;
    }
    known.set(session, { seen: now, value: now });
    return now;
  };
}

/** Everything that the scene list shows of an object, or needs in order to know its place. */
const listed = ({ id, name, group, follows, image, hole, role, ...object }: ObjectInfo) => [
  ...[id, name.key, name.custom, name.number, object.visible, object.selected],
  ...[group, follows, hole, role, image?.look.locked],
];

function looksTheSame(last: ObjectInfo | undefined, now: ObjectInfo): boolean {
  if (last === now) return true;
  const before = last && listed(last);
  return listed(now).every((trait, index) => trait === before?.[index]);
}

/**
 * The objects for the scene list: the same array until the list looks different. Where they are
 * and how large may be out of date.
 */
export const listedObjects = steady<readonly ObjectInfo[]>(
  (session) => session.objects(),
  (last, now) =>
    last.length === now.length && now.every((object, index) => looksTheSame(last[index], object)),
);
