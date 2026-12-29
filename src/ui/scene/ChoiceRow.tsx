import { useTranslation } from 'react-i18next';
import { Select } from '../components/Select';
import type { TextKey } from '../i18n';

interface ChoiceRowProps {
  choice: {
    label: TextKey;
    value: string;
    choices: readonly { value: string; text: TextKey }[];
  };
  tutorialId: string;
  onChange: (value: string) => void;
}

/** One way of several in which an effect or the last operation works. */
export function ChoiceRow({ choice, tutorialId, onChange }: ChoiceRowProps) {
  const { t } = useTranslation();
  const { label, value, choices } = choice;
  const chosen = choices.find((it) => it.value === value);
  return (
    <div className="flex items-center justify-between gap-3">
      <span aria-hidden className="text-soft">
        {t(label)}
      </span>
      <Select
        {...{ tutorialId, value, onChange }}
        label={t(label)}
        text={chosen ? t(chosen.text) : ''}
        choices={() => choices.map((it) => ({ value: it.value, text: t(it.text) }))}
        className="w-36 shrink-0"
      />
    </div>
  );
}
