import { useEffect } from 'react';
import { holdsUpWindow } from '../jobs/withJob';
import { useUi } from '../state/store';
import { addPastedPictures, isFollowedByPaste, picturesIn } from '../transfer/pasting';
import { tools, visibleTools, type ToolContext } from './registry';
import { runTool } from './runTool';
import { findByShortcut, isMeantForElement } from './shortcuts';

/** The only listener for keys and for pasting. It ignores tools that the current level hides. */
export function useToolShortcuts(context: ToolContext | null): void {
  useEffect(() => {
    if (!context) return;
    const isBusy = () => {
      const { fatal, dialog, unsavedQuestion, jobs } = useUi.getState();
      return Boolean(fatal ?? dialog ?? unsavedQuestion) || jobs.some(holdsUpWindow);
    };
    function onKeyDown(event: KeyboardEvent) {
      if (!context || isMeantForElement(event.target, event.code) || isBusy()) return;
      const { settings } = useUi.getState();
      const usable = visibleTools(tools, settings.level);
      const tool = findByShortcut(usable, event, settings.shortcuts);
      if (!tool) return;
      if (tool.id === 'paste' && isFollowedByPaste(event) && !event.repeat) return;
      event.preventDefault();
      // Holding the keys steps back through the history; nothing else should happen in a burst.
      if (event.repeat && tool.group !== 'history') return;
      runTool(tool, context);
    }
    function onPaste(event: ClipboardEvent) {
      // Its target is not always what has the focus.
      if (!context || isMeantForElement(document.activeElement, 'KeyV') || isBusy()) return;
      event.preventDefault();
      const pictures = picturesIn(event.clipboardData);
      const paste = tools.find(({ id }) => id === 'paste');
      // While an object is edited nothing can be pasted, and `runTool` says so.
      const isEditing = Boolean(context.session.editInfo());
      if (pictures.length > 0 && !isEditing) void addPastedPictures(context, pictures);
      else if (paste) runTool(paste, context);
    }
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('paste', onPaste);
    return () => {
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('paste', onPaste);
    };
  }, [context]);
}
