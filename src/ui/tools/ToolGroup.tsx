import { memo } from 'react';
import { useUi } from '../state/store';
import { tools, visibleTools, type ToolContext, type ToolDefinition } from './registry';
import { ToolButton } from './ToolButton';
import { ToolChoices } from './ToolChoices';
import { useEditing } from './useEditing';

interface ToolGroupProps {
  /** Null inside of a part that has one already. */
  title: string | null;
  group: ToolDefinition['group'];
  context: ToolContext | null;
}

/** A few tools with a heading, for panels: only those that work in the current mode. */
export const ToolGroup = memo(function ToolGroup({ title, group, context }: ToolGroupProps) {
  const level = useUi((state) => state.settings.level);
  const toolMenu = useUi((state) => state.toolMenu);
  const isEditing = useEditing(context?.session) !== null;
  const usable = visibleTools(tools, level, isEditing);
  // One whose menu was asked for by name is there as long as that is open, whatever the level is.
  const shown = tools.filter(
    (tool) => tool.group === group && (usable.includes(tool) || tool.id === toolMenu),
  );
  return (
    <section aria-label={title ?? undefined}>
      {title !== null && (
        <h4 aria-hidden className="text-small font-semibold text-soft">
          {title}
        </h4>
      )}
      {/* A single one gets the whole width, so that its name fits. */}
      <div className={`mt-1 grid gap-1 ${shown.length > 1 ? 'paired-rows grid-cols-2' : ''}`}>
        {shown.map((tool) => {
          const Button = tool.menu ? ToolChoices : ToolButton;
          return (
            <Button
              key={tool.id}
              {...{ tool, context }}
              side="left"
              iconSize={18}
              className="tool-row"
            />
          );
        })}
      </div>
    </section>
  );
});
