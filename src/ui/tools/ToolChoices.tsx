import { Content, Item, Portal, Root } from '@radix-ui/react-dropdown-menu';
import type { ComponentProps } from 'react';
import { useTranslation } from 'react-i18next';
import { useUi } from '../state/store';
import { tools, visibleTools, type ToolContext, type ToolDefinition } from './registry';
import { runTool } from './runTool';
import { ToolButton } from './ToolButton';
import { blenderName, toolText } from './toolText';
import { useEditing } from './useEditing';

/** The button of a tool with a `menu`: it opens the ways to do it, each with a sentence. */
export function ToolChoices(props: ComponentProps<typeof ToolButton>) {
  const { tool, context } = props;
  const isOpen = useUi((state) => state.toolMenu === tool.id);
  const isEditing = useEditing(context?.session) !== null;
  const level = useUi((state) => state.settings.level);
  const choices = visibleTools(tools, level, isEditing).filter(({ group }) => group === tool.menu);
  return (
    <Root
      modal={false}
      open={isOpen}
      onOpenChange={(open) => {
        useUi.getState().openToolMenu(open ? tool.id : null);
      }}
    >
      <ToolButton {...props} />
      <Portal>
        <Content
          side="left"
          align="start"
          sideOffset={4}
          collisionPadding={8}
          onCloseAutoFocus={(event) => {
            event.preventDefault();
          }}
          className={widthFor(choices.length)}
        >
          {choices.map((choice) => (
            <Choice key={choice.id} {...{ context }} tool={choice} />
          ))}
        </Content>
      </Portal>
    </Root>
  );
}

/** Side by side, they still fit into the smallest window with their sentences. */
function widthFor(count: number): string {
  if (count > 12) return 'menu grid max-w-4xl grid-cols-3';
  return count > 4 ? 'menu grid max-w-3xl grid-cols-2' : 'menu max-w-md';
}

function Choice({ tool, context }: { tool: ToolDefinition; context: ToolContext | null }) {
  return (
    <Item
      data-tutorial-id={`menuItem.${tool.id}`}
      onSelect={() => {
        if (context) runTool(tool, context);
      }}
      className="menu-item py-1.5 whitespace-normal"
    >
      <ToolSentence tool={tool} />
    </Item>
  );
}

/** A way to do something, with its names and a sentence about it. */
export function ToolSentence({ tool }: { tool: ToolDefinition }) {
  const { t } = useTranslation();
  return (
    <>
      <tool.icon size={20} aria-hidden />
      <span>
        {toolText(t, tool, 'name')}{' '}
        <span className="text-small text-soft">({blenderName(t, tool)})</span>
        <span className="block text-small text-soft">{toolText(t, tool, 'description')}</span>
      </span>
    </>
  );
}
