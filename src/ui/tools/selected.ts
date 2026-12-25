/** What the tools ask about the selection. */
import {
  CoreError,
  type Command,
  type CoreSession,
  type ObjectId,
  type ObjectInfo,
} from '../../session';

export function selectedIds(session: CoreSession): ObjectId[] {
  return idsWhere(session, ({ selected }) => selected);
}

export function idsWhere(
  session: CoreSession,
  wanted: (object: ObjectInfo) => boolean,
): ObjectId[] {
  return session.objects().flatMap((object) => (wanted(object) ? [object.id] : []));
}

/** The error that the core gives as well; for tools that need a selection but no command. */
export function requireSelection(session: CoreSession): ObjectId[] {
  const chosen = selectedIds(session);
  if (chosen.length === 0) throw new CoreError('selection.empty', 'error.selection.empty');
  return chosen;
}

/** For buttons: one that changes nothing says so, as the core does by itself for most of them. */
export function changeSomething(session: CoreSession, command: Command): void {
  if (session.execute(command).changedObjects.length > 0) return;
  if (session.editInfo()?.selected !== 0) sayNothingChanges();
  throw new CoreError('edit.nothingSelected', 'error.edit.nothingSelected');
}

export function sayNothingChanges(): never {
  throw new CoreError('edit.nothingChanges', 'error.edit.nothingChanges');
}
