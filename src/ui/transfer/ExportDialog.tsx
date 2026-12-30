import { AppWindow, Gamepad2 } from 'lucide-react';
import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { platform } from '../../platform';
import {
  CoreError,
  type CoreSession,
  type ExportOptions,
  type FormatInfo,
  type ObjectId,
} from '../../session';
import { Choices } from '../components/Choices';
import { Dialog } from '../components/Dialog';
import { showProblem } from '../errors/showProblem';
import { PrintCheckIcon } from '../icons';
import { plateText } from '../printing/plate';
import { objectName } from '../scene/objectName';
import { useUi } from '../state/store';
import { selectedIds, type ToolContext } from '../tools/registry';
import { exportTo } from './exporting';
import { firstKind, kindsFor, partsOf, targets, type Target } from './targets';
import { units } from './units';

/** Writes the scene for another program or a 3D printer, and says beforehand how large it is. */
export function ExportDialog({ context }: { context: ToolContext }) {
  const { session } = context;
  const { t } = useTranslation();
  const project = useUi((state) => state.project);
  const settings = useUi((state) => state.settings);
  const openDialog = useUi((state) => state.openDialog);
  const isPrinting = useUi((state) => state.isCheckingPrint);
  const { level, printPlate } = settings;
  const [formats] = useState(() => session.formats());
  const [selected] = useState(() => selectedIds(session));
  const [scope, setScope] = useState<'all' | 'selected'>('all');
  const [parts, setParts] = useState<'one' | 'separate'>('one');
  const [kind, setKind] = useState(() => firstKind(settings.exportKind, level, isPrinting));
  /** Kept per format: what suits one program does not suit another one. */
  const [changes, setChanges] = useState<Partial<Record<string, Partial<FormatInfo>>>>({});

  const [target, id] = partsOf(kind);
  const format = formats.find((candidate) => candidate.id === id);
  if (!format) return null;
  const { unit, up } = { ...format, ...changes[id] };
  const change = (next: Partial<FormatInfo>) => {
    setChanges({ ...changes, [id]: { ...changes[id], ...next } });
  };
  const allows = (option: FormatInfo['options'][number]) => format.options.includes(option);
  const objects = scope === 'selected' ? selected : undefined;
  const size = measure(context, objects);
  const canBeApart = allows('separate') && size !== null && size.objectCount > 1;
  const isTooLarge =
    target === 'print' &&
    size !== null &&
    !session.fitsPlate([size.width, size.depth, size.height], printPlate);
  const losesTextures =
    target !== 'print' && !format.pictures && size !== null && showsTextures(session, objects);
  const hasPictures = session
    .objects()
    .some(({ id, image, visible }) => image && (objects ? objects.includes(id) : visible));

  async function write({ extensions: [extension = id] }: FormatInfo) {
    const names = Object.fromEntries(
      session.objects().map(({ id, name }) => [id, objectName(t, name)]),
    );
    const separate = canBeApart && parts === 'separate';
    const plate: ExportOptions['plate'] = [...printPlate];
    const options = { format: id, names, unit, up, plate, separate, ...(objects && { objects }) };
    try {
      const file = await platform.chooseSavePlace({
        title: t('tool.exportFile.name'),
        filters: [
          { label: `${t(`export.format.${id}`)} (.${extension})`, extensions: [extension] },
        ],
        suggestedName: project.name,
        ...(project.file && { near: project.file }),
      });
      if (!file) return; // Back to the choices.
      openDialog(null);
      useUi.getState().changeSettings({ exportKind: kind });
      await exportTo(file, session, options);
    } catch (error) {
      openDialog(null);
      showProblem(error);
    }
  }

  return (
    <Dialog
      tutorialId="dialog.export"
      steady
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
          onClick={() => void write(format)}
          className="button button-main"
        >
          {t('export.write')}
        </button>
      }
    >
      <Targets
        target={target}
        onChange={(next) => {
          setKind(kindsFor(next, level)[0] ?? kind);
        }}
      />
      <div className="mt-2 flex flex-col divide-y divide-line">
        <Choices
          tutorialId="export.format"
          label={t('export.format.label')}
          note={t(`export.use.${kind}`)}
          value={id}
          choices={kindsFor(target, level).map((candidate) => {
            const [, value] = partsOf(candidate);
            return { value, text: t(`export.format.${value}`) };
          })}
          onChange={(value) => {
            const next = kindsFor(target, level).find((it) => partsOf(it)[1] === value);
            if (next) setKind(next);
          }}
        />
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
        {canBeApart && (
          <Choices
            tutorialId="export.parts"
            label={t('export.parts.label')}
            note={t(`export.parts.note.${parts}`)}
            value={parts}
            choices={(['one', 'separate'] as const).map((value) => ({
              value,
              text: t(`export.parts.${value}`),
            }))}
            onChange={setParts}
          />
        )}
        {level === 'advanced' && allows('unit') && (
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
        {level === 'advanced' && allows('up') && (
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
      <div className="mt-3 rounded-lg bg-bench px-3 py-2">
        <p data-tutorial-id="export.size">
          {size
            ? t('transfer.size', { ...size })
            : t(hasPictures ? 'export.onlyPictures' : 'error.export.empty')}
        </p>
        {isTooLarge && (
          <p role="status" data-tutorial-id="export.tooLarge" className="mt-1 text-mark">
            {t('export.tooLarge', { plate: plateText(settings) })}
          </p>
        )}
      </div>
      {size && target === 'print' && !isPrinting && (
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
      {losesTextures && (
        <p role="status" data-tutorial-id="export.withoutTextures" className="mt-2 text-mark">
          {t('export.withoutTextures')}
        </p>
      )}
      {size && hasPictures && (
        <p data-tutorial-id="export.withoutPictures" className="mt-2 text-small text-soft">
          {t('export.withoutPictures')}
        </p>
      )}
    </Dialog>
  );
}

const targetIcons = { print: PrintCheckIcon, game: Gamepad2, program: AppWindow };

interface TargetsProps {
  target: Target;
  onChange(target: Target): void;
}

/** Everybody knows what the file is for, but not what kind of file that takes. */
function Targets(props: TargetsProps) {
  const { t } = useTranslation();
  const question = useId();
  return (
    <div role="radiogroup" aria-labelledby={question}>
      <p id={question} className="mb-1.5 font-medium">
        {t('export.target.label')}
      </p>
      <div className="grid grid-cols-3 gap-2">
        {targets.map((target) => {
          const Icon = targetIcons[target];
          return (
            <label
              key={target}
              className="choice-card items-center gap-1 text-center"
              data-chosen={target === props.target}
            >
              <input
                type="radio"
                name="export.target"
                checked={target === props.target}
                data-tutorial-id={`export.target.${target}`}
                onChange={() => {
                  props.onChange(target);
                }}
                className="sr-only"
              />
              <Icon size={24} aria-hidden className="text-soft" />
              <span className="font-medium">{t(`export.target.${target}`)}</span>
            </label>
          );
        })}
      </div>
    </div>
  );
}

/** Whether there is a picture on something that would be in the file. */
function showsTextures(session: CoreSession, objects: readonly ObjectId[] | undefined) {
  const materials = session.materials().filter(({ look }) => look.texture);
  const withPicture = new Set(materials.map(({ id }) => id));
  return session
    .objects()
    .filter(({ id, visible }) => (objects ? objects.includes(id) : visible))
    .some(({ materials: palette }) => palette.some((id) => id !== null && withPicture.has(id)));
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
