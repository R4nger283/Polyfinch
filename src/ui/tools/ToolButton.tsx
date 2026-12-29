import { Trigger } from '@radix-ui/react-dropdown-menu';
import { memo, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { Hint } from '../components/Hint';
import { useUi } from '../state/store';
import type { ToolContext, ToolDefinition } from './registry';
import { runTool } from './runTool';
import { blenderName, taughtAs, toolText } from './toolText';
import { useEditState } from './useEditing';
import { usePull } from './usePull';
import { useShortcutText } from './useShortcutText';

interface ToolButtonProps {
  tool: ToolDefinition;
  /** Null for the moment before the 3D view exists. */
  context: ToolContext | null;
  className: string;
  iconSize?: number;
  side?: 'left' | 'right' | 'bottom' | 'top';
  /** Extra line in the hint, e.g. what exactly will be undone. */
  note?: string;
  /** Instead of the name, e.g. with a number in it. The hint still shows the name. */
  text?: string;
  /** Leaves the name out where there is not enough room for all of them. */
  namedWithRoom?: boolean;
  /** Only the picture; the name is in the hint, and screen readers say it. */
  nameless?: boolean;
  /** Looks quiet but still answers, so that it can say why nothing happens. */
  idle?: boolean;
}

/** There are dozens of them, and what is around them may be drawn again with each step of a drag. */
export const ToolButton = memo(function ToolButton({
  tool,
  context,
  className,
  iconSize,
  side,
  note,
  text,
  namedWithRoom,
  nameless,
  idle,
}: ToolButtonProps) {
  const { t } = useTranslation();
  const element = useRef<HTMLButtonElement>(null);
  const wasPulled = usePull(element, tool, context);
  const level = useUi((state) => state.settings.level);
  const edited = useEditState(context?.session);
  const isOn = useUi((state) => tool.isOn?.(state, edited));
  const shortcut = useShortcutText(tool);
  const name = toolText(t, tool, 'name');
  // For people who follow lessons made for Blender.
  const blender = level === 'advanced' ? blenderName(t, tool) : '';
  const button = (
    <button
      ref={element}
      type="button"
      aria-label={namedWithRoom || nameless ? name : undefined}
      aria-disabled={idle}
      aria-pressed={isOn}
      data-tutorial-id={tool.tutorialId}
      onClick={(event) => {
        // The menu opens by itself, see `ToolChoices`.
        if (context && !tool.menu && !wasPulled(event)) runTool(tool, context);
      }}
      className={className}
    >
      <tool.icon size={iconSize} aria-hidden />
      {nameless ? null : namedWithRoom ? (
        <span className="only-with-room">{text ?? name}</span>
      ) : (
        (text ?? name)
      )}
    </button>
  );
  return (
    <Hint
      side={side}
      title={blender && blender !== name ? `${name} (${blender})` : name}
      description={toolText(t, tool, 'description')}
      note={note}
      shortcut={shortcut}
      taught={taughtAs(tool)}
    >
      {tool.menu ? <Trigger asChild>{button}</Trigger> : button}
    </Hint>
  );
});
