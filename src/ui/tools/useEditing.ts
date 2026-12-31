import { useCallback, useSyncExternalStore } from 'react';
import type { CoreSession, EditInfo, ElementKind } from '../../session';
import type { ViewTool } from '../../viewport';
import { steady } from '../scene/steady';
import { useUi } from '../state/store';

const lasting = [
  ...(['object', 'kind', 'mirror', 'points', 'edges', 'faces'] as const),
  ...(['openEdges', 'sharpEdges', 'seamEdges'] as const),
  ...(['selected', 'selectedPoints', 'selectedFaces'] as const),
];

/**
 * The object that is being edited, without the place of what is selected. A drag changes that with
 * every step, and all that asks for it is drawn again each time.
 */
export type EditState = Pick<EditInfo, (typeof lasting)[number]>;

/** The same object until something in it changes. */
export const editState = steady<EditState | null>(
  (session) => session.editInfo(),
  (last, now) => last !== null && lasting.every((key) => now?.[key] === last[key]),
);

export const useEditState = (session: CoreSession | undefined): EditState | null =>
  useEdited(session, editState);

/** What clicks select while an object is being edited; null while whole objects are moved about. */
export const useEditing = (session: CoreSession | undefined): ElementKind | null =>
  useEdited(session, (session) => session.editInfo()?.kind ?? null);

function useEdited<T>(
  session: CoreSession | undefined,
  read: (session: CoreSession) => T | null,
): T | null {
  const subscribe = useCallback(
    (onChange: () => void) => session?.subscribe(onChange) ?? (() => undefined),
    [session],
  );
  return useSyncExternalStore(subscribe, () => (session ? read(session) : null));
}

/** Tools for parts of an object have no use for whole ones, and wait until it is edited again. */
export function useActiveTool(session: CoreSession | undefined): ViewTool | null {
  const isEditing = useEditing(session) !== null;
  return useUi(({ activeTool }) => usableTool(activeTool, isEditing));
}

const partTools: ViewTool[] = [
  ...(['extrude', 'inset', 'bevel', 'cutLoop', 'slide', 'knife', 'bisect'] as const),
  ...(['weld', 'rip'] as const),
];
const forParts = new Set<ViewTool | null>(partTools);

/** These are about whole objects, and the pencil makes new ones. */
const forObjects = new Set<ViewTool | null>([
  ...(['sketch', 'place', 'align', 'paintBrush'] satisfies ViewTool[]),
]);

export const usableTool = (tool: ViewTool | null, isEditing: boolean): ViewTool | null =>
  (isEditing ? forObjects : forParts).has(tool) ? 'move' : tool;
