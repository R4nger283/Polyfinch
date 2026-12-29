import { useId, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Dialog } from '../components/Dialog';
import { languages } from '../i18n/language';
import type { Settings } from '../state/settings';
import { useUi } from '../state/store';
import { TipSettings } from '../tips/TipSettings';

/** Every setting in one place; each change is visible at once and saved by itself. */
export function SettingsDialog() {
  const { t } = useTranslation();
  const settings = useUi((state) => state.settings);
  const updatesByHand = useUi((state) => state.updatesByHand);
  const openDialog = useUi((state) => state.openDialog);
  return (
    <Dialog
      tutorialId="dialog.settings"
      title={t('tool.settings.name')}
      description={t('settings.description')}
      onClose={() => {
        openDialog(null);
      }}
    >
      <div className="flex flex-col divide-y divide-line">
        <Choices
          name="language"
          label={t('language.label')}
          choices={languages.map((value) => ({ value, text: t(`language.${value}`) }))}
        />
        <Choices
          name="theme"
          label={t('settings.theme')}
          choices={(['dark', 'light'] as const).map((value) => ({
            value,
            text: t(`theme.${value}`),
          }))}
        />
        <Choices
          name="level"
          label={t('mode.label')}
          note={t('level.description')}
          choices={(['basic', 'advanced'] as const).map((value) => ({
            value,
            text: t(`level.${value}`),
          }))}
        />
        <Choices
          name="navigation"
          label={t('nav.device.title')}
          note={t('nav.device.description')}
          choices={(['mouse', 'touchpad'] as const).map((value) => ({
            value,
            text: t(`nav.device.${value}`),
          }))}
        />
        <Choices
          name="lengthUnit"
          label={t('settings.unit.label')}
          note={t(settings.lengthUnit === 'auto' ? 'settings.unit.auto' : 'settings.unit.fixed')}
          choices={[
            { value: 'auto', text: t('settings.unit.choose') },
            ...(['mm', 'cm', 'm'] as const).map((value) => ({ value, text: value })),
          ]}
        />
        <Choices
          name="automaticUpdates"
          label={t('settings.updates.label')}
          note={t(updatesByHand ? 'settings.updates.byHand' : 'settings.updates.description')}
          choices={[true, false].map((value) => ({
            value,
            text: t(value ? 'settings.updates.on' : 'settings.updates.off'),
          }))}
        />
        <TipSettings />
      </div>
    </Dialog>
  );
}

interface ChoicesProps<K extends keyof Settings> {
  name: K;
  label: string;
  note?: string;
  choices: readonly { value: Settings[K]; text: ReactNode }[];
}

type ChoiceSetting =
  ('language' | 'theme' | 'level' | 'navigation' | 'lengthUnit') | 'automaticUpdates';

function Choices<K extends ChoiceSetting>(props: ChoicesProps<K>) {
  const { name, label, note, choices } = props;
  const current = useUi((state) => state.settings[name]);
  const changeSettings = useUi((state) => state.changeSettings);
  const id = useId();
  return (
    <div
      role="radiogroup"
      aria-labelledby={id}
      className="flex flex-wrap items-center gap-x-6 py-3"
    >
      <span id={id} className="grow font-medium">
        {label}
      </span>
      <div className="segments">
        {choices.map(({ value, text }) => (
          <label
            key={String(value)}
            className="segment cursor-pointer"
            data-chosen={value === current}
          >
            <input
              type="radio"
              name={id}
              checked={value === current}
              data-tutorial-id={`settings.${name}.${String(value)}`}
              onChange={() => {
                changeSettings({ [name]: value });
              }}
              className="sr-only"
            />
            {text}
          </label>
        ))}
      </div>
      {note && <p className="mt-1.5 basis-full text-small text-soft">{note}</p>}
    </div>
  );
}
