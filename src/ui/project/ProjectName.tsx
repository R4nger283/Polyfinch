import { useTranslation } from 'react-i18next';
import { useUi } from '../state/store';

/** Which document is open, and whether something is not saved yet. */
export function ProjectName() {
  const { t } = useTranslation();
  const { name, modified } = useUi((state) => state.project);
  return (
    <p data-tutorial-id="project.name" className="min-w-0 truncate text-soft">
      <span className="font-medium text-ink">{name}</span>
      {modified && <span className="ml-2 text-small">{t('project.unsaved')}</span>}
    </p>
  );
}
