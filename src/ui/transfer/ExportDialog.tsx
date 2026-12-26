import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { platform } from '../../platform';
import { CoreError, type ExportOptions, type FormatInfo, type ObjectId } from '../../session';
import { Choices } from '../components/Choices';
import { Dialog } from '../components/Dialog';
import { showProblem } from '../errors/showProblem';
import { translateDynamic } from '../i18n';
import { objectName } from '../scene/objectName';
import { useUi } from '../state/store';
import { selectedIds, type ToolContext } from '../tools/registry';
import { exportTo } from './exporting';
import { units } from './units';

/** The format for 3D printers. */
const PRINTING = 'stl';

/** Writes the scene for another program or a 3D printer, and says beforehand how large it is. */
export function ExportDialog({ context }: { context: ToolContext }) {
  const { session } = context;
  const { t } = useTranslation();
  const project = useUi((state) => state.project);
  const advanced = useUi((state) => state.settings.level) === 'advanced';
  const openDialog = useUi((state) => state.openDialog);
  const [formats] = useState(() => session.formats().filter(({ canExport }) => canExport));
  const [selected] = useState(() => selectedIds(session));
  const [scope, setScope] = useState<'all' | 'selected'>('all');
  // Whoever looks whether the model can be printed is about to print it.
  const isPrinting = useUi((state) => state.isCheckingPrint);
  const [chosen, setChosen] = useState(
    () => formats.find(({ id }) => isPrinting && id === PRINTING) ?? formats[0],
  );
  /** Kept per format: what suits a printer does not suit another program. */
  const [settings, setSettings] = useState<Partial<Record<string, Partial<FormatInfo>>>>({});
  if (!chosen) return null;

  const { unit, up } = { ...chosen, ...settings[chosen.id] };
  const change = (next: Partial<FormatInfo>) => {
    setSettings({ ...settings, [chosen.id]: { ...settings[chosen.id], ...next } });
  };
  const objects = scope === 'selected' ? selected : undefined;
  const size = measure(context, objects);
  const hasPictures = session
    .objects()
    .some(({ id, image, visible }) => image && (objects ? objects.includes(id) : visible));

  async function write({ id: format, extensions }: FormatInfo) {
    const label = t(`export.format.${format as 'gltf'}.name`);
    const names = Object.fromEntries(
      session.objects().map(({ id, name }) => [id, objectName(t, name)]),
    );
    const options: ExportOptions = { format, names, unit, up, ...(objects && { objects }) };
    try {
      const file = await platform.chooseSavePlace({
        filters: [{ label, extensions: extensions.slice(0, 1) }],
        suggestedName: project.name,
        ...(project.file && { near: project.file }),
      });
      if (!file) return; // Back to the choices.
      openDialog(null);
      await exportTo(file, session, options);
    } catch (error) {
      openDialog(null);
      showProblem(error);
    }
  }

  return (
    <Dialog
      tutorialId="dialog.export"
      title={t('tool.exportFile.name')}
      description={t('export.description')}
      onClose={() => {
        openDialog(null);
      }}
      actions={
        <button
          type="button"
          disabled={!size}
          data-tutorial-id="export.write"
          onClick={() => void write(chosen)}
          className="button button-main"
        >
          {t('export.write')}
        </button>
      }
    >
      <div role="radiogroup" aria-label={t('export.formats')} className="flex flex-col gap-2">
        {formats.map((format) => (
          <label key={format.id} className="choice-card" data-chosen={format === chosen}>
            <input
              type="radio"
              name="export.format"
              checked={format === chosen}
              data-tutorial-id={`export.format.${format.id}`}
              onChange={() => {
                setChosen(format);
              }}
              className="sr-only"
            />
            <span className="font-semibold">
              {translateDynamic(t, `export.format.${format.id}.name`, 'export.formats')}
            </span>
            <span className="text-small text-soft">
              {translateDynamic(t, `export.format.${format.id}.use`, 'export.formats')}
            </span>
          </label>
        ))}
      </div>
      <div className="mt-2 flex flex-col divide-y divide-line">
        {selected.length > 0 && (
          <Choices
            tutorialId="export.scope"
            label={t('export.scope.label')}
            value={scope}
            choices={(['all', 'selected'] as const).map((value) => ({
              value,
              text: t(`export.scope.${value}`, { count: selected.length }),
            }))}
            onChange={setScope}
          />
        )}
        {chosen.options.includes('unit') && (
          <Choices
            tutorialId="export.unit"
            label={t('export.unit.label')}
            note={t('export.unit.note')}
            value={unit}
            choices={units.map((value) => ({ value, text: t(`transfer.unit.${value}`) }))}
            onChange={(next) => {
              change({ unit: next });
            }}
          />
        )}
        {advanced && chosen.options.includes('up') && (
          <Choices
            tutorialId="export.up"
            label={t('export.up')}
            value={up}
            choices={(['y', 'z'] as const).map((value) => ({ value, text: value.toUpperCase() }))}
            onChange={(next) => {
              change({ up: next });
            }}
          />
        )}
      </div>
      <p data-tutorial-id="export.size" className="mt-3 rounded-lg bg-bench px-3 py-2">
        {size
          ? t('transfer.size', { ...size })
          : t(hasPictures ? 'export.onlyPictures' : 'error.export.empty')}
      </p>
      {size && chosen.id === PRINTING && !isPrinting && (
        <button
          type="button"
          data-tutorial-id="export.checkPrint"
          onClick={() => {
            openDialog(null);
            useUi.getState().checkPrint(true);
          }}
          className="button mt-2 w-full"
        >
          {t('tool.printCheck.name')}
        </button>
      )}
      {size && hasPictures && (
        <p data-tutorial-id="export.withoutPictures" className="mt-2 text-small text-soft">
          {t('export.withoutPictures')}
        </p>
      )}
    </Dialog>
  );
}

/** Null when nothing would be in the file. */
function measure({ session }: ToolContext, objects: ObjectId[] | undefined) {
  try {
    return session.exportMeasures(objects ?? null);
  } catch (error) {
    if (error instanceof CoreError && error.code === 'export.empty') return null;
    throw error;
  }
}
