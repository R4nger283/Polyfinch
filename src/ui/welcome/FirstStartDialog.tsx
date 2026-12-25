import { Check, Mouse, Touchpad, type LucideIcon } from 'lucide-react';
import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Dialog } from '../components/Dialog';
import { languages } from '../i18n/language';
import { useUi } from '../state/store';
import { answersFrom, settingsFrom, type Experience } from './startScreen';

interface FirstStartDialogProps {
  /** Answered or skipped: the questions need not come again by themselves. */
  onDone(): void;
}

/** Three questions on one page. Each has an answer already, so one press is enough to go on. */
export function FirstStartDialog(props: FirstStartDialogProps) {
  const { t } = useTranslation();
  const settings = useUi((state) => state.settings);
  const changeSettings = useUi((state) => state.changeSettings);
  const [answers, setAnswers] = useState(() => answersFrom(settings));
  return (
    <Dialog
      tutorialId="dialog.firstStart"
      title={t('welcome.first.title')}
      description={t('welcome.first.description')}
      onClose={() => {
        props.onDone();
      }}
      actions={
        <>
          <button
            type="button"
            data-tutorial-id="firstStart.skip"
            onClick={() => {
              props.onDone();
            }}
            className="mr-auto min-h-9 rounded-lg px-3 text-soft hover:bg-raised hover:text-ink"
          >
            {t('welcome.first.skip')}
          </button>
          <button
            type="button"
            data-tutorial-id="firstStart.go"
            onClick={() => {
              changeSettings(settingsFrom(answers));
              props.onDone();
            }}
            className="button button-main"
          >
            {t('welcome.first.go')}
          </button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <Question
          tutorialId="firstStart.language"
          label={t('welcome.first.language')}
          value={settings.language}
          choices={languages.map((value) => ({
            ...{ value, name: t(`language.${value}`), lang: value },
          }))}
          onChange={(language) => {
            // At once: whoever cannot read this window has to find the way out first.
            changeSettings({ language });
          }}
        />
        <Question<Experience>
          tutorialId="firstStart.experience"
          label={t('welcome.first.experience.label')}
          value={answers.experience}
          choices={(['none', 'some'] as const).map((value) => ({
            value,
            name: t(`welcome.first.experience.${value}.name`),
            note: t(`welcome.first.experience.${value}.note`),
          }))}
          onChange={(experience) => {
            setAnswers({ ...answers, experience });
          }}
        />
        <Question
          tutorialId="firstStart.navigation"
          label={t('welcome.first.navigation.label')}
          value={answers.navigation}
          choices={(['mouse', 'touchpad'] as const).map((value) => ({
            value,
            icon: value === 'mouse' ? Mouse : Touchpad,
            name: t(`nav.device.${value}`),
            note: t(`welcome.first.navigation.${value}`),
          }))}
          onChange={(navigation) => {
            setAnswers({ ...answers, navigation });
          }}
        />
      </div>
    </Dialog>
  );
}

interface Choice<T extends string> {
  value: T;
  name: string;
  note?: string;
  icon?: LucideIcon;
  /** When the name is not in the language of the window. */
  lang?: string;
}

interface QuestionProps<T extends string> {
  /** `data-tutorial-id` of every answer is this and the value. */
  tutorialId: string;
  label: string;
  value: T;
  choices: readonly Choice<T>[];
  onChange(value: T): void;
}

function Question<T extends string>(props: QuestionProps<T>) {
  const id = useId();
  return (
    <div role="radiogroup" aria-labelledby={id}>
      <h3 id={id} className="mb-1.5 font-semibold">
        {props.label}
      </h3>
      <div className="grid grid-cols-2 gap-2">
        {props.choices.map(({ value, name, note, icon: Icon, lang }) => {
          const isChosen = value === props.value;
          return (
            <label
              key={value}
              className="choice-card min-h-10 flex-row items-center gap-2.5"
              data-chosen={isChosen}
            >
              <input
                type="radio"
                name={id}
                checked={isChosen}
                data-tutorial-id={`${props.tutorialId}.${value}`}
                onChange={() => {
                  props.onChange(value);
                }}
                className="sr-only"
              />
              {Icon && <Icon size={22} aria-hidden className="shrink-0 text-soft" />}
              <span className="flex min-w-0 grow flex-col">
                <span lang={lang} className="font-medium">
                  {name}
                </span>
                {note && <span className="text-small text-soft">{note}</span>}
              </span>
              <Check
                size={18}
                aria-hidden
                className={`shrink-0 text-accent ${isChosen ? '' : 'invisible'}`}
              />
            </label>
          );
        })}
      </div>
    </div>
  );
}
