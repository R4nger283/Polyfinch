import i18next from 'i18next';
import { platform, type FileFilter, type FileRef, type OpenedFile } from '../../platform';
import { CoreError, type CoreSession, type FormatInfo, type ImportOptions } from '../../session';
import { showProblem } from '../errors/showProblem';
import { withJob } from '../jobs/withJob';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import type { ImportReview } from './ImportDialog';
import { addDroppedPicture, isPicture } from './pictures';

const extensionOf = (name: string) => /\.([^.]+)$/.exec(name)?.[1]?.toLowerCase() ?? '';

export const formatOf = (formats: readonly FormatInfo[], fileName: string) =>
  formats.find((format) => format.canImport && format.extensions.includes(extensionOf(fileName)));

/** Lets the user choose a model of another program and adds it to the scene. */
export async function importChosenFile(context: ToolContext): Promise<void> {
  try {
    const formats = context.session.formats().filter(({ canImport }) => canImport);
    const all: FileFilter = {
      label: i18next.t('import.fileKind'),
      extensions: formats.flatMap(({ extensions }) => extensions),
    };
    const opened = await platform.openFile({
      title: i18next.t('tool.importFile.name'),
      filters: [all],
    });
    if (opened) await addFile(context, opened);
  } catch (error) {
    showProblem(error);
  }
}

/** Files that were dropped on the window: a Polyfinch file is opened, everything else is added. */
export async function takeDroppedFiles(
  context: ToolContext,
  files: readonly FileRef[],
): Promise<void> {
  const project = files.find(({ name }) => extensionOf(name) === 'polyfinch');
  if (project) {
    await context.project.openFile(project);
    return;
  }
  // Dropped together with its model, which finds it by itself.
  const models = files.filter(({ name }) => extensionOf(name) !== 'mtl');
  for (const file of models.length > 0 ? models : files) {
    try {
      if (isPicture(file)) {
        await addDroppedPicture(context, file);
        continue;
      }
      // Before reading: somebody may drop a film of several gigabytes.
      if (!formatOf(context.session.formats(), file.name)) throw unknownFormat();
      await addFile(context, await platform.readFile(file));
    } catch (error) {
      showProblem(error);
      return;
    }
  }
}

async function addFile(
  { session, viewport }: ToolContext,
  { file, bytes }: OpenedFile,
): Promise<void> {
  const format = formatOf(session.formats(), file.name);
  if (!format) throw unknownFormat();
  const name = file.name.replace(/\.[^.]+$/, '');
  const companions = await readCompanions(session, format.id, file, bytes);
  const options = { format: format.id, name, unit: format.unit, up: format.up, companions };
  const parcel = await read(session, file.name, bytes, options);
  const wasEditing = session.editInfo() !== null;
  const { warnings } = session.addParcel(parcel);
  viewport.showSelected();
  const { notify } = useUi.getState();
  if (wasEditing) notify({ kind: 'editingEnded', name });
  if (format.options.length > 0 || warnings.length > 0) {
    useUi.setState({
      dialog: 'import',
      imported: { file: file.name, bytes, options, format, warnings },
    });
  } else if (!wasEditing) notify({ kind: 'imported', name });
}

/** The model is worth having without its materials too; then the core says that they are missing. */
async function readCompanions(
  session: CoreSession,
  format: string,
  file: FileRef,
  bytes: Uint8Array,
): Promise<string[]> {
  const texts: string[] = [];
  for (const name of session.companionsOf(bytes, format)) {
    try {
      const found = await platform.readBeside(file, name);
      if (found) texts.push(new TextDecoder().decode(found));
    } catch (error) {
      platform.log('warn', `The materials of a model could not be read: ${String(error)}`);
    }
  }
  return texts;
}

const read = (session: CoreSession, name: string, bytes: Uint8Array, options: ImportOptions) =>
  withJob('importing', name, (control) => session.jobs.readFile(bytes, options, control));

/** Repeats the last import with another unit or axis; it stays one step. */
export async function importAgain(
  session: CoreSession,
  { file, bytes }: Pick<ImportReview, 'file' | 'bytes'>,
  options: ImportOptions,
): Promise<boolean> {
  try {
    // Read first: if that fails or is called off, the model stays as it is.
    const parcel = await read(session, file, bytes, options);
    session.undo();
    session.addParcel(parcel);
    return true;
  } catch (error) {
    showProblem(error);
    return false;
  }
}

const unknownFormat = () => new CoreError('format.unknown', 'error.format.unknown');
