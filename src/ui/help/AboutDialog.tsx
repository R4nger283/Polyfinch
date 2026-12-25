import { useTranslation } from 'react-i18next';
import icon from '../../../src-tauri/icons/icon.svg';
import { Dialog } from '../components/Dialog';
import { useUi } from '../state/store';
import { UpdateNote } from '../updates/UpdateNote';
import { programVersion } from './version';

/** What this program is, and the way to the licences of what it is made of. */
export function AboutDialog() {
  const { t } = useTranslation();
  const openDialog = useUi((state) => state.openDialog);
  return (
    <Dialog
      tutorialId="dialog.about"
      title={t('about.title')}
      onClose={() => {
        openDialog(null);
      }}
      actions={
        <button
          type="button"
          data-tutorial-id="about.licences"
          onClick={() => {
            openDialog('licences');
          }}
          className="button"
        >
          {t('about.licences')}
        </button>
      }
    >
      <div className="flex items-start gap-5">
        <img src={icon} alt="" width={72} height={72} className="shrink-0" />
        <div className="flex flex-col gap-3">
          <p className="font-medium select-text" data-tutorial-id="about.version">
            {t('about.version', { version: programVersion })}
          </p>
          <UpdateNote />
          <p>{t('about.what')}</p>
          <p className="text-soft">{t('about.private')}</p>
        </div>
      </div>
    </Dialog>
  );
}
