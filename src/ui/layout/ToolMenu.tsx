import { Content, Item, Portal, Root, Separator, Trigger } from '@radix-ui/react-dropdown-menu';
import { Fragment, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { translateDynamic } from '../i18n';
import { useUi } from '../state/store';
import { tools, visibleTools, type ToolContext, type ToolDefinition } from '../tools/registry';
import { runTool } from '../tools/runTool';
import { useEditState, useEditing } from '../tools/useEditing';
import { useShortcutText } from '../tools/useShortcutText';

interface ToolMenuProps {
  name: 'file' | 'edit' | 'help';
  /** Ids of tools; a line separates the groups. */
  groups: readonly (readonly string[])[];
  context: ToolContext | null;
  /** Entries that are no tools, at the end. */
  children?: ReactNode;
}

/** A menu whose entries are tools from the registry. */
export function ToolMenu({ name, groups, context, children }: ToolMenuProps) {
  const { t } = useTranslation();
  const level = useUi((state) => state.settings.level);
  const isEditing = useEditing(context?.session) !== null;
  const usable = visibleTools(tools, level, isEditing);
  const shown = groups
    .map((ids) => ids.flatMap((id) => usable.find((tool) => tool.id === id) ?? []))
    .filter((group) => group.length > 0);
  return (
    // Not modal: an entry such as "rename" moves the focus into a field, and must be allowed to.
    <Root modal={false}>
      <Trigger
        data-tutorial-id={`menu.${name}`}
        className="flex min-h-9 items-center rounded-lg px-3 text-body whitespace-nowrap hover:bg-raised data-[state=open]:bg-raised"
      >
        {t(`menu.${name}.name`)}
      </Trigger>
      <Portal>
        <Content
          align="start"
          sideOffset={4}
          collisionPadding={8}
          onCloseAutoFocus={(event) => {
            event.preventDefault();
          }}
          className="menu"
        >
          {shown.map((group, index) => (
            <Fragment key={group[0]?.id}>
              {index > 0 && <Separator className="my-1 h-px bg-line" />}
              {group.map((tool) => (
                <Entry key={tool.id} {...{ tool, context }} />
              ))}
            </Fragment>
          ))}
          {children}
        </Content>
      </Portal>
    </Root>
  );
}

function Entry({ tool, context }: { tool: ToolDefinition; context: ToolContext | null }) {
  const { t } = useTranslation();
  const edited = useEditState(context?.session);
  const isOn = useUi((state) => tool.isOn?.(state, edited));
  const shortcut = useShortcutText(tool);
  return (
    <Item
      data-tutorial-id={`menuItem.${tool.id}`}
      data-on={isOn}
      onSelect={() => {
        if (context) runTool(tool, context);
      }}
      className="menu-item"
    >
      <tool.icon size={18} aria-hidden />
      <span className="grow">{translateDynamic(t, `${tool.i18nKey}.name`, 'object.unnamed')}</span>
      {shortcut && <span className="pl-6 text-small text-soft">{shortcut}</span>}
    </Item>
  );
}
