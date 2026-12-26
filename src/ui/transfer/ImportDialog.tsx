import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { FormatInfo, ImportOptions, ImportWarning } from '../../session';
import { Choices } from '../components/Choices';
import { Dialog } from '../components/Dialog';
import { translateDynamic } from '../i18n';
import { useSessionValue } from '../scene/useSessionValue';
import { useUi } from '../state/store';
import { selectedIds, type ToolContext } from '../tools/registry';
import { importAgain } from './importing';
import { units } from './units';

/** What the last import brought, for as long as its window is open. */
export interface ImportReview {
  /** Its name. */
  file: string;
  bytes: Uint8Array;
  options: Required<ImportOptions>;
  format: FormatInfo;
  warnings: readonly ImportWarning[];
}

/**
 * Shown right after an import: is the size right, does the model stand upright, what was left
 * out? The model is already in the scene, so every choice can be seen there at once.
 */
export function ImportDialog({ context, review }: { context: ToolContext; review: ImportReview }) {
  const { session, viewport } = context;
  const { format, warnings } = review;
  const { t } = useTranslation();
  const openDialog = useUi((state) => state.openDialog);
  const [options, setOptions] = useState(review.options);
  const size = useSessionValue(session, measureSelected);

  async function change(next: Partial<ImportOptions>) {
    const changed = { ...options, ...next };
    // At once: a choice that only shows after the work looks as if it had not been taken.
    setOptions(changed);
    if (await importAgain(session, review, changed)) viewport.showSelected();
    else setOptions(options);
  }

  return (
    <Dialog
      aside
      tutorialId="dialog.import"
      title={t('import.title', { name: options.name })}
      onClose={() => {
        openDialog(null);
      }}
      actions={
        <>
          <button
            type="button"
            data-tutorial-id="import.undo"
            onClick={() => {
              session.undo();
              openDialog(null);
            }}
            className="button"
          >
            {t('import.undo')}
          </button>
          <button
            type="button"
            autoFocus
            data-tutorial-id="import.keep"
            onClick={() => {
              openDialog(null);
            }}
            className="button button-main"
          >
            {t('import.keep')}
          </button>
        </>
      }
    >
      {size && <p data-tutorial-id="import.size">{t('transfer.size', { ...size })}</p>}
      <div className="flex flex-col divide-y divide-line">
        {format.options.includes('unit') && (
          <Choices
            tutorialId="import.unit"
            label={t('import.unit.label')}
            note={t('import.unit.note')}
            value={options.unit}
            choices={units.map((value) => ({ value, text: t(`transfer.unit.${value}`) }))}
            onChange={(unit) => {
              void change({ unit });
            }}
          />
        )}
        {format.options.includes('up') && (
          <Choices
            tutorialId="import.up"
            label={t('import.up.label')}
            value={options.up}
            choices={(['z', 'y'] as const).map((value) => ({
              value,
              text: t(value === format.up ? 'import.up.keep' : 'import.up.turn'),
            }))}
            onChange={(up) => {
              void change({ up });
            }}
          />
        )}
      </div>
      {warnings.length > 0 && (
        <ul data-tutorial-id="import.warnings" className="mt-2 flex flex-col gap-1.5 text-small">
          {warnings.map(({ messageKey, count }) => (
            <li key={messageKey}>
              {translateDynamic(t, messageKey, 'warning.import.unknownExtensions', { count })}
            </li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}

function measureSelected(session: ToolContext['session']) {
  const objects = selectedIds(session);
  return objects.length > 0 ? session.exportMeasures(objects) : null;
}
