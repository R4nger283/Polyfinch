import { useCallback, useSyncExternalStore } from 'react';
import type { CoreSession, EditInfo, ElementKind } from '../../session';
import type { ViewTool } from '../../viewport';
import { useUi } from '../state/store';

/** What clicks select while an object is being edited; null while whole objects are moved about. */
export const useEditing = (session: CoreSession | undefined): ElementKind | null =>
  useEditInfo(session)?.kind ?? null;

export function useEditInfo(session: CoreSession | undefined): EditInfo | null {
  const subscribe = useCallback(
    (onChange: () => void) => session?.subscribe(onChange) ?? (() => undefined),
    [session],
  );
  return useSyncExternalStore(subscribe, () => session?.editInfo() ?? null);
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

export const usableTool = (tool: ViewTool | null, isEditing: boolean): ViewTool | null =>
  !isEditing && forParts.has(tool) ? 'move' : tool;
