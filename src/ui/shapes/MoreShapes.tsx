import { Portal, Root, Trigger } from '@radix-ui/react-dialog';
import { useId, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { Segments } from '../components/Choices';
import { Hint } from '../components/Hint';
import { PopoverWindow, useClosedWithButton } from '../components/Popover';
import { useUi } from '../state/store';
import { tools, visibleTools, type ToolContext, type ToolDefinition } from '../tools/registry';
import { ToolButton } from '../tools/ToolButton';
import { taughtAs, toolText } from '../tools/toolText';
import { useShortcutText } from '../tools/useShortcutText';
import { MyShapes } from './MyShapes';
import { ReadyParts } from './ReadyParts';
import { openShapes, shapeSections, useShapeSection } from './savedShapes';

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
            <div className="-mx-1 mt-2 grid grid-cols-[repeat(auto-fit,minmax(4rem,1fr))] gap-1">
              {choices.map((choice) => (
                <ToolButton
                  key={choice.id}
                  tool={choice}
                  context={context}
                  className="tool-tile"
                  side="bottom"
                />
              ))}
            </div>
            {context && <Sections context={context} />}
          </PopoverWindow>
        </div>
      </Portal>
    </Root>
  );
}

function Sections({ context }: { context: ToolContext }) {
  const { t } = useTranslation();
  const section = useShapeSection((state) => state.section);
  const heading = useId();
  return (
    <>
      <h3 id={heading} className="mt-3 font-semibold">
        {t('shapeSections.title')}
      </h3>
      <div role="radiogroup" aria-labelledby={heading} className="mt-1.5 flex">
        <Segments
          tutorialId="shapeSections"
          value={section}
          choices={shapeSections.map((value) => ({ value, text: t(`shapeSections.${value}`) }))}
          onChange={(value) => {
            useShapeSection.setState({ section: value });
          }}
        />
      </div>
      {section === 'mine' ? (
        <MyShapes context={context} />
      ) : (
        <ReadyParts context={context} section={section} />
      )}
    </>
  );
}
