import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { platform, type RecoveryEntry } from '../../platform';
import { Dialog } from '../components/Dialog';
import { formatMoment } from '../i18n/moments';
import { useUi } from '../state/store';
import type { Project } from './project';

/** Shown at the start when the program ended with unsaved work. Closing it decides nothing. */
export function RecoveryDialog({ project }: { project: Project }) {
  const { t } = useTranslation();
  const entries = useUi((state) => state.recoverable);
  const setRecoverable = useUi((state) => state.setRecoverable);
  const openDialog = useUi((state) => state.openDialog);

  function forget(entry: RecoveryEntry) {
    const others = entries.filter(({ id }) => id !== entry.id);
    setRecoverable(others);
    if (others.length === 0) openDialog(null);
  }
  async function bringBack(entry: RecoveryEntry) {
    // The document may be asked about first, and there is only room for one window.
    openDialog(null);
    if (await project.recover(entry)) forget(entry);
  }
  async function remove(entry: RecoveryEntry) {
    forget(entry);
    await platform.recovery.remove(entry).catch((error: unknown) => {
      platform.log('warn', `Recovery data stays: ${String(error)}`);
    });
  }

  return (
    <Dialog
      tutorialId="dialog.recovery"
      title={t('recovery.title')}
      description={t('recovery.description')}
      onClose={() => {
        openDialog(null);
      }}
    >
      <ul className="flex flex-col divide-y divide-line">
        {entries.map((entry) => (
          <Entry
            key={entry.id}
            entry={entry}
            onRecover={() => void bringBack(entry)}
            onRemove={() => void remove(entry)}
          />
        ))}
      </ul>
      <p className="mt-3 text-small text-soft">{t('recovery.later')}</p>
    </Dialog>
  );
}

interface EntryProps {
  entry: RecoveryEntry;
  onRecover: () => void;
  onRemove: () => void;
}

function Entry({ entry, onRecover, onRemove }: EntryProps) {
  const { t } = useTranslation();
  const language = useUi((state) => state.settings.language);
  // Deleting cannot be undone, so it takes a second click on a button that says so.
  const [isSure, setIsSure] = useState(false);
  return (
    <li className="flex items-center gap-2 py-3">
      <div className="min-w-0 grow">
        <p className="truncate font-medium">{entry.name}</p>
        <p className="text-small text-soft">{formatMoment(entry.savedAt, language)}</p>
      </div>
      <button
        type="button"
        data-tutorial-id="recovery.remove"
        onClick={() => {
          if (isSure) onRemove();
          else setIsSure(true);
        }}
        className="button"
      >
        {t(isSure ? 'recovery.reallyRemove' : 'recovery.remove')}
      </button>
      <button
        type="button"
        data-tutorial-id="recovery.recover"
        onClick={onRecover}
        className="button button-main"
      >
        {t('recovery.recover')}
      </button>
    </li>
  );
}
