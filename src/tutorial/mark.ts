import type { CoreSession, ObjectInfo } from '../session';

/** How the scene was at one moment, for going back to it with the history alone. */
export interface Mark {
  /** How many steps had been made. */
  done: number;
  scene: string;
  selected: number[];
  edit: { object: number; kind: 'points' | 'edges' | 'faces'; points: number[] } | null;
}

/** Without the selection, which the history does not keep exactly. */
const sceneOf = (objects: readonly ObjectInfo[]) =>
  JSON.stringify(objects.map((object) => ({ ...object, selected: false })));

const readPoints = (session: CoreSession) =>
  session.withEditBuffers(({ markedPoints }) =>
    Array.from(markedPoints).flatMap((mark, point) => (mark ? [point] : [])),
  );

function read(session: CoreSession): Mark {
  const objects = session.objects();
  const edit = session.editInfo();
  return {
    done: session.steps().done.length,
    scene: sceneOf(objects),
    selected: objects.flatMap(({ id, selected }) => (selected ? [id] : [])),
    edit: edit && { object: edit.object, kind: edit.kind, points: readPoints(session) },
  };
}
export const createMark = read;

/**
 * False, and nothing has changed, when the history no longer leads there: the user has undone
 * more than the step and then gone another way.
 */
export function goBackTo(mark: Mark, session: CoreSession): boolean {
  const start = session.steps().done.length;
  if (mark.done !== start) session.walk(mark.done - start);
  const now = read(session);
  if (now.scene !== mark.scene || now.edit?.object !== mark.edit?.object) {
    // It may have stopped half way.
    if (now.done !== start) session.walk(start - now.done);
    return false;
  }
  // Clicks one after another are a single step in the history, so the choice may be another one.
  if (JSON.stringify(now.selected) !== JSON.stringify(mark.selected)) {
    session.execute({ name: 'selection.set', params: { objects: mark.selected } });
  }
  if (mark.edit && JSON.stringify(now.edit) !== JSON.stringify(mark.edit)) {
    const { kind, points } = mark.edit;
    session.execute({ name: 'edit.select', params: { elements: { points } } });
    session.execute({ name: 'edit.selectKind', params: { kind } });
  }
  return true;
}
