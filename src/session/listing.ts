import type { ObjectInfo } from './generated/ObjectInfo';
import type { ObjectUpdate } from './generated/ObjectUpdate';

/**
 * The list of objects with what is different now. All others stay the same values: building
 * thousands of them again for each step of a drag leaves hundreds of megabytes to clear away.
 */
export function updated(
  objects: readonly ObjectInfo[],
  { changed, gone }: ObjectUpdate,
): readonly ObjectInfo[] {
  const left = new Set(gone);
  const now = new Map(changed.map((object) => [object.id, object]));
  const next: ObjectInfo[] = [];
  for (const object of objects) {
    if (left.has(object.id)) continue;
    next.push(now.get(object.id) ?? object);
    now.delete(object.id);
  }
  if (now.size === 0) return next;
  // Undo brings some back to where they were, in between.
  return [...next, ...now.values()].sort((a, b) => a.id - b.id);
}
