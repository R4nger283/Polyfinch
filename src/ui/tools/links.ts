import type { CoreSession, ObjectInfo } from '../../session';
import { useUi } from '../state/store';

/** Whether objects that had one shape in common before have different ones now. */
export function cutsLinks(before: readonly ObjectInfo[], after: readonly ObjectInfo[]): boolean {
  const old = new Map(before.map(({ id, meshId }) => [id, meshId]));
  const became = new Map<number, number>();
  return after.some(({ id, meshId }) => {
    const shared = old.get(id);
    if (shared === undefined) return false;
    const other = became.get(shared) ?? meshId;
    became.set(shared, other);
    return other !== meshId;
  });
}

/**
 * For everything that may fix the transform of objects, also once more or with other values: says
 * so if linked copies have gone separate ways because of it. The user did not ask for that.
 */
export function watchLinks(session: CoreSession, action: () => void): void {
  const before = session.objects();
  action();
  if (session.history().undo?.name !== 'object.applyTransform') return;
  if (cutsLinks(before, session.objects())) useUi.getState().notify({ kind: 'linksCut' });
}
