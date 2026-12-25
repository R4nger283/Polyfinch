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
  const choices = visibleTools(tools, 'advanced', isEditing).filter(
    ({ group }) => group === tool.menu,
  );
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
          className="menu max-w-md"
        >
          {choices.map((choice) => (
            <Choice key={choice.id} {...{ context }} tool={choice} />
          ))}
        </Content>
      </Portal>
    </Root>
  );
}

function Choice({ tool, context }: { tool: ToolDefinition; context: ToolContext | null }) {
  const { t } = useTranslation();
  return (
    <Item
      data-tutorial-id={`menuItem.${tool.id}`}
      onSelect={() => {
        if (context) runTool(tool, context);
      }}
      className="menu-item py-1.5 whitespace-normal"
    >
      <tool.icon size={20} aria-hidden />
      <span>
        {toolText(t, tool, 'name')}{' '}
        <span className="text-small text-soft">({blenderName(t, tool)})</span>
        <span className="block text-small text-soft">{toolText(t, tool, 'description')}</span>
      </span>
    </Item>
  );
}
