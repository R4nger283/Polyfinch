import i18next from 'i18next';
import { platform, type FileFilter, type FileRef, type OpenedFile } from '../../platform';
import { CoreError, type CoreSession, type FormatInfo, type ImportOptions } from '../../session';
import type { ScreenPoint } from '../../viewport';
import { showProblem } from '../errors/showProblem';
import { withJob } from '../jobs/withJob';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import type { ImportReview } from './ImportDialog';
import { addDroppedPicture, isPicture } from './pictures';

const extensionOf = (name: string) => /\.([^.]+)$/.exec(name)?.[1]?.toLowerCase() ?? '';

export const formatOf = (formats: readonly FormatInfo[], fileName: string) =>
  formats.find((format) => format.canImport && format.extensions.includes(extensionOf(fileName)));

/** Our own files, which every other way opens as a project of its own. */
const PROJECT = 'polyfinch';

/** Lets the user choose a model of another program or of another project and adds it to the scene. */
export async function importChosenFile(context: ToolContext): Promise<void> {
  try {
    const formats = context.session.formats().filter(({ canImport }) => canImport);
    const all: FileFilter = {
      label: i18next.t('import.fileKind'),
      extensions: [...formats.flatMap(({ extensions }) => extensions), PROJECT],
    };
    const opened = await platform.openFile({
      title: i18next.t('tool.importFile.name'),
      filters: [all],
    });
    if (!opened) return;
    await (extensionOf(opened.file.name) === PROJECT ? addProject : addFile)(context, opened);
  } catch (error) {
    showProblem(error);
  }
}

/** Files that were dropped on the window: a Polyfinch file is opened, everything else is added. */
export async function takeDroppedFiles(
  context: ToolContext,
  files: readonly FileRef[],
  place: ScreenPoint,
): Promise<void> {
  const project = files.find(({ name }) => extensionOf(name) === PROJECT);
  if (project) {
    await context.project.openFile(project);
    return;
  }
  // Dropped together with its model, which finds it by itself.
  const models = files.filter(({ name }) => extensionOf(name) !== 'mtl');
  for (const file of models.length > 0 ? models : files) {
    try {
      if (isPicture(file)) {
        await addDroppedPicture(context, file, place);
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

/** Everything that is seen in another project, beside what is here. */
async function addProject(
  { session, viewport }: ToolContext,
  { file, bytes: packed }: OpenedFile,
): Promise<void> {
  const name = nameWithoutKind(file);
  const bytes = await withJob('importing', file.name, (control) =>
    session.jobs.loosen(packed, control),
  );
  const wasEditing = session.editInfo() !== null;
  const [x, y] = viewport.getCamera().target;
  session.addSaved(bytes, name, [x, y]);
  viewport.showSelected();
  useUi.getState().notify({ kind: wasEditing ? 'editingEnded' : 'imported', name });
}

const nameWithoutKind = ({ name }: FileRef) => name.replace(/\.[^.]+$/, '');

async function addFile(
  { session, viewport }: ToolContext,
  { file, bytes }: OpenedFile,
): Promise<void> {
  const format = formatOf(session.formats(), file.name);
  if (!format) throw unknownFormat();
  const name = nameWithoutKind(file);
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
