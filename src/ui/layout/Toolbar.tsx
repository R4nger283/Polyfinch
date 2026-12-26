import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { useUi } from '../state/store';
import { tools, visibleTools, type ToolContext, type ToolDefinition } from '../tools/registry';
import { ToolButton } from '../tools/ToolButton';
import { ToolChoices } from '../tools/ToolChoices';
import { useEditing } from '../tools/useEditing';

const row = { side: 'right', iconSize: 20, className: 'tool-row' } as const;

export function Toolbar({ context }: { context: ToolContext | null }) {
  const { t } = useTranslation();
  const level = useUi((state) => state.settings.level);
  const isEditing = useEditing(context?.session) !== null;
  const shown = visibleTools(tools, level, isEditing);
  const of = (group: ToolDefinition['group']) =>
    shown.filter((tool) => tool.group === group && tool.isInToolbar !== false);
  const tiles = (group: ToolDefinition['group']) =>
    of(group).map((tool) => (
      <ToolButton key={tool.id} {...{ tool, context }} side="right" className="tool-tile" />
    ));
  const rows = (group: ToolDefinition['group']) =>
    of(group).map((tool) => <ToolButton key={tool.id} {...{ tool, context }} {...row} />);
  return (
    <nav
      aria-label={t('toolbar.label')}
      data-tutorial-id="toolbar"
      className={`flex shrink-0 scrollbar-thin flex-col overflow-y-auto rounded-xl bg-panel py-2 ${
        // Many tools: side by side, so that all of them fit into the smallest window. A narrower
        // bar breaks more names into two lines and gets too tall; a wider one pushes the switches
        // above the 3D view into a second row, where they cover the model.
        isEditing ? 'dense-tiles w-46 gap-2 px-1' : 'snug-bar w-36 px-2'
      }`}
    >
      {isEditing ? (
        <>
          <Group name={t('toolbar.kinds')}>
            <div className="grid grid-cols-3 gap-0.5">{tiles('kind')}</div>
          </Group>
          <Group name={t('toolbar.modes')}>
            <div className="grid grid-cols-2 gap-0.5">{tiles('mode')}</div>
          </Group>
          <Group name={t('toolbar.parts')}>
            <div className="grid grid-cols-2 gap-0.5">
              {tiles('shaping')}
              {tiles('parts')}
              {tiles('object')}
            </div>
          </Group>
        </>
      ) : (
        <>
          <Group name={t('toolbar.modes')}>{rows('mode')}</Group>
          <Group
            name={t('toolbar.shapes')}
            more={of('shapeMenu').map((tool) => (
              <ToolChoices
                key={tool.id}
                {...{ tool, context }}
                side="right"
                iconSize={14}
                className="heading-button"
                text={t('toolbar.more')}
              />
            ))}
          >
            <div className="grid grid-cols-2 gap-0.5">{tiles('shape')}</div>
          </Group>
          <Group name={t('toolbar.object')}>{rows('object')}</Group>
        </>
      )}
    </nav>
  );
}

function Group({ name, more, children }: { name: string; more?: ReactNode; children: ReactNode }) {
  return (
    <section aria-label={name} className="flex flex-col gap-1">
      <div className="flex items-center justify-between">
        <h2 aria-hidden className="px-1 text-small font-semibold whitespace-nowrap text-soft">
          {name}
        </h2>
        {more}
      </div>
      {children}
    </section>
  );
}
