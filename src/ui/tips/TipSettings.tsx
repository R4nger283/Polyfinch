import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import { useUi } from '../state/store';
import { tipIds } from './ids';

/** All tips in the settings: each can be switched off for good, and on again. */
export function TipSettings() {
  const { t } = useTranslation();
  const quiet = useUi((state) => state.settings.quietTips);
  const changeSettings = useUi((state) => state.changeSettings);
  const id = useId();
  const isAnyOn = quiet.length < tipIds.length;
  return (
    <div role="group" aria-labelledby={id} className="py-3">
      <div className="flex items-center justify-between gap-4">
        <span id={id} className="font-medium">
          {t('tip.title')}
        </span>
        <button
          type="button"
          data-tutorial-id="settings.tips.all"
          onClick={() => {
            changeSettings({ quietTips: isAnyOn ? [...tipIds] : [] });
          }}
          className="min-h-8 rounded-lg px-2 text-small text-soft hover:bg-raised hover:text-ink"
        >
          {t(isAnyOn ? 'tip.allOff' : 'tip.allOn')}
        </button>
      </div>
      <p className="text-small text-soft">{t('tip.description')}</p>
      <div className="mt-1.5 grid grid-cols-2 gap-x-4">
        {tipIds.map((tip) => (
          <label key={tip} className="flex min-h-8 cursor-pointer items-center gap-2 text-small">
            <input
              type="checkbox"
              checked={!quiet.includes(tip)}
              data-tutorial-id={`settings.tips.${tip}`}
              onChange={({ currentTarget }) => {
                const others = quiet.filter((other) => other !== tip);
                changeSettings({ quietTips: currentTarget.checked ? others : [...others, tip] });
              }}
              className="size-4 shrink-0 accent-accent"
            />
            {t(`tip.when.${tip}`)}
          </label>
        ))}
      </div>
    </div>
  );
}
