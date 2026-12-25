import { useUi } from '../state/store';
import type { ToolDefinition } from './registry';
import { formatShortcut, shortcutOf } from './shortcuts';
import { useKeyLabels } from './useKeyLabels';

/** The keys of a tool as printed on the user's keyboard, with the user's own choice. */
export function useShortcutText(tool: ToolDefinition): string | undefined {
  const { language, shortcuts } = useUi((state) => state.settings);
  const labels = useKeyLabels();
  const shortcut = shortcutOf(tool, shortcuts);
  return shortcut ? formatShortcut(shortcut, labels, language) : undefined;
}
