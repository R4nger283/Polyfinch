import { useTranslation } from 'react-i18next';
import { Option, Popover } from '../components/Popover';
import { ViewSettingsIcon } from '../icons';
import type { Settings } from '../state/settings';
import { useUi } from '../state/store';
import type { ToolDefinition } from '../tools/registry';
import { blenderName, toolText } from '../tools/toolText';
import { useShortcutText } from '../tools/useShortcutText';

const options = [
  { id: 'grid', setting: 'showGrid' },
  { id: 'axes', setting: 'showAxes' },
  { id: 'directions', setting: 'showDirections' },
  { id: 'statistics', setting: 'showStatistics' },
] as const;

/** Whether the view shows more or less than on the first day. */
export const hasOwnView = (settings: Settings): boolean =>
  !settings.showGrid || !settings.showAxes || settings.showDirections || settings.showStatistics;

/** What can be seen besides the model. */
export function ViewSettings({ tool }: { tool: ToolDefinition }) {
  const { t } = useTranslation();
  const settings = useUi((state) => state.settings);
  const changeSettings = useUi((state) => state.changeSettings);
  const shortcut = useShortcutText(tool);
  const name = toolText(t, tool, 'name');
  const blender = settings.level === 'advanced' ? blenderName(t, tool) : '';
  return (
    <Popover
      id="view"
      title={name}
      align="right"
      buttonId={tool.tutorialId}
      name={blender ? `${name} (${blender})` : name}
      description={toolText(t, tool, 'description')}
      shortcut={shortcut}
      button={
        <>
          <ViewSettingsIcon size={18} aria-hidden />
          <span className="only-with-room">{t('viewSettings.button')}</span>
        </>
      }
    >
      <div className="-mx-1 mt-1 flex flex-col">
        {options.map(({ id, setting }) => (
          <Option
            key={id}
            tutorialId={`viewSettings.${id}`}
            name={t(`viewSettings.${id}.name`)}
            note={t(`viewSettings.${id}.note`)}
            checked={settings[setting]}
            onChange={(checked) => {
              changeSettings({ [setting]: checked });
            }}
          />
        ))}
      </div>
    </Popover>
  );
}
