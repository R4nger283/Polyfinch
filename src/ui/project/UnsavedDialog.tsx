import { useTranslation } from 'react-i18next';
import { Dialog } from '../components/Dialog';
import { useUi } from '../state/store';
import type { UnsavedAnswer } from './project';

/** Asked before a document with unsaved changes makes room for another one or for the desktop. */
export function UnsavedDialog() {
  const { t } = useTranslation();
  const question = useUi((state) => state.unsavedQuestion);
  const name = useUi((state) => state.project.name);
  if (!question) return null;
  const answer = (choice: UnsavedAnswer) => () => {
    question(choice);
  };
  return (
    <Dialog
      tutorialId="dialog.unsaved"
      title={t('project.ask.title', { name })}
      onClose={answer('cancel')}
      actions={
        <>
          <button
            type="button"
            data-tutorial-id="unsaved.cancel"
            onClick={answer('cancel')}
            className="button"
          >
            {t('project.ask.cancel')}
          </button>
          <button
            type="button"
            data-tutorial-id="unsaved.discard"
            onClick={answer('discard')}
            className="button"
          >
            {t('project.ask.discard')}
          </button>
          <button
            type="button"
            autoFocus
            data-tutorial-id="unsaved.save"
            onClick={answer('save')}
            className="button button-main"
          >
            {t('project.ask.save')}
          </button>
        </>
      }
    >
      <p>{t('project.ask.text')}</p>
    </Dialog>
  );
}
