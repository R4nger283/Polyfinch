import { Box, Moon, PencilRuler, Sun, type LucideIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { CoreSession } from '../../session';
import { ChoiceSwitch } from '../components/ChoiceSwitch';
import { Hint } from '../components/Hint';
import { languages } from '../i18n/language';
import { useUi } from '../state/store';
import { FileMenu } from '../project/FileMenu';
import { ProjectName } from '../project/ProjectName';
import { startEditing, stopEditing } from '../tools/editTools';
import type { ToolContext } from '../tools/registry';
import { attempt } from '../tools/runTool';
import { useEditing } from '../tools/useEditing';
import { HistoryButtons } from './HistoryButtons';
import { ToolMenu } from './ToolMenu';

const editMenu = [
  ['undo', 'redo', 'repeatLast'],
  ['cut', 'copy', 'paste', 'duplicate', 'duplicateLinked', 'keepShape', 'delete'],
  ['selectAll', 'selectLinked', 'selectInvert', 'selectMore', 'selectLess', 'rename'],
  // Without their heading in the properties, the tools for the centre point would say nothing.
  ['join', 'applyTransform', 'separate'],
  ['group', 'ungroup', 'attach', 'detach'],
  ['hide', 'showOnly', 'showHidden'],
  ['editMode', 'settings'],
];
const helpMenu = [
  ['lessons', 'welcome'],
  ['commandSearch', 'roundMenu', 'shortcuts'],
  ['recordLesson'],
  ['report', 'about'],
];

export function TopBar({
  session,
  context,
}: {
  session: CoreSession;
  context: ToolContext | null;
}) {
  const { t } = useTranslation();
  const { language, theme, level } = useUi((state) => state.settings);
  const changeSettings = useUi((state) => state.changeSettings);
  const advanced = level === 'advanced';
  return (
    <header className="flex shrink-0 items-center gap-5">
      <nav aria-label={t('menu.label')} className="flex gap-1">
        <FileMenu context={context} />
        <ToolMenu name="edit" groups={editMenu} context={context} />
        <ToolMenu name="help" groups={helpMenu} context={context} />
      </nav>

      <div role="group" aria-label={t('mode.label')} className="flex gap-1">
        <ModeButton mode="object" icon={Box} session={session} />
        <ModeButton mode="edit" icon={PencilRuler} session={session} />
      </div>

      <HistoryButtons session={session} context={context} />
      <ProjectName />

      <div className="ml-auto flex shrink-0 gap-2">
        <ChoiceSwitch
          tutorialId="level.switch"
          label={t('level.label')}
          description={t('level.description')}
          off={{ label: t('level.basic') }}
          on={{ label: t('level.advanced') }}
          checked={advanced}
          onChange={(checked) => {
            changeSettings({ level: checked ? 'advanced' : 'basic' });
          }}
        />
        <div role="group" aria-label={t('language.label')} className="segments">
          {languages.map((code) => (
            <Hint key={code} title={t(`language.${code}`)}>
              <button
                type="button"
                lang={code}
                aria-pressed={code === language}
                aria-label={`${code.toUpperCase()}, ${t(`language.${code}`)}`}
                data-tutorial-id={`language.${code}`}
                data-chosen={code === language}
                onClick={() => {
                  changeSettings({ language: code });
                }}
                className="segment"
              >
                {code.toUpperCase()}
              </button>
            </Hint>
          ))}
        </div>
        <ChoiceSwitch
          tutorialId="theme.switch"
          label={t('theme.label')}
          description={t('theme.description')}
          off={{ label: t('theme.dark'), icon: <Moon size={16} aria-hidden /> }}
          on={{ label: t('theme.light'), icon: <Sun size={16} aria-hidden /> }}
          checked={theme === 'light'}
          onChange={(checked) => {
            changeSettings({ theme: checked ? 'light' : 'dark' });
          }}
        />
      </div>
    </header>
  );
}

interface ModeButtonProps {
  mode: 'object' | 'edit';
  icon: LucideIcon;
  session: CoreSession;
}

/** The big switch between whole objects and the parts of one. */
function ModeButton({ mode, icon: Icon, session }: ModeButtonProps) {
  const { t } = useTranslation();
  const level = useUi((state) => state.settings.level);
  const isEditing = useEditing(session) !== null;
  const name = t(`mode.${mode}.name`);
  return (
    <Hint
      title={level === 'advanced' ? `${name} (${t(`mode.${mode}.blender`)})` : name}
      description={t(`mode.${mode}.description`)}
      taught={[`mode.${mode}`]}
    >
      <button
        type="button"
        aria-pressed={isEditing === (mode === 'edit')}
        data-tutorial-id={`mode.${mode}`}
        onClick={() => {
          attempt(() => {
            if (mode === 'object') stopEditing(session);
            else if (!isEditing) startEditing(session, useUi.getState().elementKind);
          });
        }}
        className="mode-button"
      >
        <Icon size={20} aria-hidden />
        {name}
      </button>
    </Hint>
  );
}
