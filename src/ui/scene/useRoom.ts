import { useEffect, useState } from 'react';
import type { CoreSession, ObjectInfo } from '../../session';

type Room = ObjectInfo['size'];

/** So many points are looked at in a millisecond or two, also while something is dragged. */
const FEW_POINTS = 200_000;
/** With more of them it waits until nothing has changed for so long. */
const WAIT_MS = 150;

/** The box around a turned box is larger than the object in it. Quarter turns change nothing. */
const isTurned = ({ degrees }: ObjectInfo) => degrees.some((angle) => Math.abs(angle % 90) > 1e-3);

/** From the box of each object. */
function roomOfBoxes(objects: readonly ObjectInfo[]): Room {
  // Holes and partners are no part of the model.
  const solid = objects.filter(({ role }) => role === 'solid');
  const measured = solid.length > 0 ? solid : objects;
  const side = (axis: 0 | 1 | 2) =>
    Math.max(...measured.map(({ boundsMax }) => boundsMax[axis])) -
    Math.min(...measured.map(({ boundsMin }) => boundsMin[axis]));
  return [side(0), side(1), side(2)];
}

/** How much room these objects take together. */
export function useRoom(session: CoreSession, objects: readonly ObjectInfo[]): Room {
  const [later, setLater] = useState<{ objects: readonly ObjectInfo[]; room: Room } | null>(null);
  const isExact = !objects.some(isTurned);
  const points = objects.reduce((sum, { pointCount }) => sum + pointCount, 0);
  const isLater = !isExact && points > FEW_POINTS;
  useEffect(() => {
    if (!isLater) return;
    const timer = setTimeout(() => {
      setLater({ objects, room: session.roomOf(objects.map(({ id }) => id)) });
    }, WAIT_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [session, objects, isLater]);
  if (isExact) return roomOfBoxes(objects);
  if (!isLater) return session.roomOf(objects.map(({ id }) => id));
  return later?.objects === objects ? later.room : roomOfBoxes(objects);
}
