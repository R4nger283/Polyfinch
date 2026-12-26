import type { ObjectInfo } from '../../session';

export interface Sharing {
  /** How many of the selected objects have their shape in common with another one. */
  selected: number;
  /** How many have it in common with the only selected one; 0 if there are several. */
  others: number;
}

/** Null if every selected object has a shape of its own. */
export function sharingOf(
  selected: readonly ObjectInfo[],
  objects: readonly ObjectInfo[],
): Sharing | null {
  const users = new Map<number, number>();
  for (const { sourceId } of objects) users.set(sourceId, (users.get(sourceId) ?? 0) + 1);
  // Nobody can change the shape of a card, so it does not matter who else has it.
  const sharing = selected.filter((it) => !it.image && (users.get(it.sourceId) ?? 0) > 1);
  const [first] = sharing;
  if (!first) return null;
  const others = selected.length === 1 ? (users.get(first.sourceId) ?? 1) - 1 : 0;
  return { selected: sharing.length, others };
}
