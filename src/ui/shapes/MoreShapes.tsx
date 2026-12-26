import { Portal, Root, Trigger } from '@radix-ui/react-dialog';
import { useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { Hint } from '../components/Hint';
import { PopoverWindow, useClosedWithButton } from '../components/Popover';
import { useUi } from '../state/store';
import { tools, visibleTools, type ToolContext, type ToolDefinition } from '../tools/registry';
import { runTool } from '../tools/runTool';
import { ToolSentence } from '../tools/ToolChoices';
import { taughtAs, toolText } from '../tools/toolText';
import { useShortcutText } from '../tools/useShortcutText';
import { MyShapes } from './MyShapes';
import { openShapes } from './savedShapes';

interface MoreShapesProps {
  tool: ToolDefinition;
  context: ToolContext | null;
}

/** Beside the heading of the shapes: those that are needed less often, and the user's own. */
export function MoreShapes({ tool, context }: MoreShapesProps) {
  const { t } = useTranslation();
  const isOpen = useUi((state) => state.popover === 'shapes');
  const openPopover = useUi((state) => state.openPopover);
  const level = useUi((state) => state.settings.level);
  const shortcut = useShortcutText(tool);
  const button = useRef<HTMLButtonElement>(null);
  useClosedWithButton('shapes');
  const choices = visibleTools(tools, level, false).filter(({ group }) => group === tool.menu);
  const name = toolText(t, tool, 'name');
  return (
    <Root
      modal={false}
      open={isOpen}
      onOpenChange={(open) => {
        if (open) openShapes();
        else openPopover(null);
      }}
    >
      <Hint
        side="right"
        title={name}
        description={toolText(t, tool, 'description')}
        shortcut={shortcut}
        taught={taughtAs(tool)}
        isQuiet={isOpen}
      >
        <Trigger ref={button} data-tutorial-id={tool.tutorialId} className="heading-button">
          <tool.icon size={14} aria-hidden />
          {t('toolbar.more')}
        </Trigger>
      </Hint>
      <Portal>
        <div
          ref={(place) => {
            const top = button.current?.getBoundingClientRect().top ?? 0;
            place?.style.setProperty('--button-top', `${String(top)}px`);
          }}
          className="beside-toolbar"
        >
          <PopoverWindow id="shapes" title={name}>
            {choices.length > 0 && (
              <div className="mt-1.5 -mx-1.5">
                {choices.map((choice) => (
                  <button
                    key={choice.id}
                    type="button"
                    data-tutorial-id={`menuItem.${choice.id}`}
                    onClick={() => {
                      openPopover(null);
                      if (context) runTool(choice, context);
                    }}
                    className="menu-item w-full py-1.5 text-left whitespace-normal"
                  >
                    <ToolSentence tool={choice} />
                  </button>
                ))}
              </div>
            )}
            {context && <MyShapes context={context} />}
          </PopoverWindow>
        </div>
      </Portal>
    </Root>
  );
}
