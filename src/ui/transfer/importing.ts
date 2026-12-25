import i18next from 'i18next';
import { platform, type FileFilter, type FileRef, type OpenedFile } from '../../platform';
import { CoreError, type CoreSession, type FormatInfo, type ImportOptions } from '../../session';
import { showProblem } from '../errors/showProblem';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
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
    const opened = await platform.openFile([all]);
    if (opened) addFile(context, opened);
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
  for (const file of files) {
    try {
      if (isPicture(file)) {
        await addDroppedPicture(context, file);
        continue;
      }
      // Before reading: somebody may drop a film of several gigabytes.
      if (!formatOf(context.session.formats(), file.name)) throw unknownFormat();
      addFile(context, await platform.readFile(file));
    } catch (error) {
      showProblem(error);
      return;
    }
  }
}

function addFile({ session, viewport }: ToolContext, { file, bytes }: OpenedFile): void {
  const format = formatOf(session.formats(), file.name);
  if (!format) throw unknownFormat();
  const name = file.name.replace(/\.[^.]+$/, '');
  const options = { format: format.id, name, unit: format.unit, up: format.up };
  const wasEditing = session.editInfo() !== null;
  const { warnings } = session.importFile(bytes, options);
  viewport.showSelected();
  const { notify } = useUi.getState();
  if (wasEditing) notify({ kind: 'editingEnded', name });
  if (format.options.length > 0 || warnings.length > 0) {
    useUi.setState({ dialog: 'import', imported: { bytes, options, format, warnings } });
  } else if (!wasEditing) notify({ kind: 'imported', name });
}

/** Repeats the last import with another unit or axis; it stays one step. */
export function importAgain(
  session: CoreSession,
  bytes: Uint8Array,
  options: ImportOptions,
): boolean {
  session.undo();
  try {
    session.importFile(bytes, options);
    return true;
  } catch (error) {
    session.redo();
    showProblem(error);
    return false;
  }
}

const unknownFormat = () => new CoreError('format.unknown', 'error.format.unknown');
