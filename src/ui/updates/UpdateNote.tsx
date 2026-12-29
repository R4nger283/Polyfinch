import type { TFunction } from 'i18next';
import { useTranslation } from 'react-i18next';
import { platform } from '../../platform';
import { showProblem } from '../errors/showProblem';
import { useUi, type UiState } from '../state/store';
import { searchUpdate } from './updates';

/** Whether there is a newer version, and the button that belongs to the answer. */
export function UpdateNote() {
  const { t } = useTranslation();
  const update = useUi((state) => state.update);
  const isReady = update?.kind === 'ready';
  return (
    <div className="flex flex-col items-start gap-2">
      {/* Always there: screen readers only announce changes inside an existing status region. */}
      <p role="status" data-tutorial-id="about.update" className="empty:hidden">
        {update && updateText(t, update)}
      </p>
      {update?.kind !== 'searching' && update?.kind !== 'notInstalled' && (
        <button
          type="button"
          data-tutorial-id={isReady ? 'about.restart' : 'about.search'}
          onClick={() => {
            if (isReady) platform.updates.restart().catch(showProblem);
            else void searchUpdate();
          }}
          className="button"
        >
          {t(isReady ? 'update.restart' : 'update.search')}
        </button>
      )}
    </div>
  );
}

function updateText(t: TFunction, update: NonNullable<UiState['update']>): string {
  switch (update.kind) {
    case 'ready':
      return t(update.byHand ? 'update.readyByHand' : 'update.ready', { version: update.version });
    case 'missed':
      return t(update.noPassword ? 'update.noPassword' : 'update.missed', {
        version: update.version,
      });
    default:
      return t(`update.${update.kind}`);
  }
}
