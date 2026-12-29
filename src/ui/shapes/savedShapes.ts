import i18next from 'i18next';
import { create } from 'zustand';
import { platform, PlatformError, type FileRef } from '../../platform';
import { CoreError, type CoreSession, type ObjectId } from '../../session';
import { isCoreCrash } from '../errors/classify';
import { showProblem } from '../errors/showProblem';
import { compressed } from '../jobs/compressed';
import { withJob } from '../jobs/withJob';
import { documentName } from '../project/project';
import { objectName } from '../scene/objectName';
import { sceneTree, selectedGroup } from '../scene/tree';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import { refusePictures, requireSelection } from '../tools/selected';
import { addFromFile } from './addFromFile';
import { readyParts, type PartSection } from './library';

/** What the user keeps to add it to any project. */
export interface SavedShape {
  readonly file: FileRef;
  /** What the user calls it. */
  readonly name: string;
  /** The address of its picture; null without one, missing until its file was read. */
  readonly picture?: string | null;
  /** Its file is damaged, or from a newer version. */
  readonly isUnreadable?: boolean;
}

/** What the window can show below the tools; `mine` are the shapes that the user keeps. */
export type ShapeSection = PartSection | 'mine';
export const shapeSections: readonly ShapeSection[] = [
  ...(Object.keys(readyParts) as PartSection[]),
  'mine',
];

interface SavedShapes {
  /** In no particular order. Null until the folder was read for the first time. */
  shapes: readonly SavedShape[] | null;
  /** The ticket of the shape whose name is being typed. */
  naming: string | null;
  /** The one that is shown; the window opens again where it was left. */
  section: ShapeSection;
}

export const useSavedShapes = create<SavedShapes>()(() => ({
  shapes: null,
  naming: null,
  section: 'home',
}));

const known = () => useSavedShapes.getState().shapes ?? [];

/** Opens the window with the shapes, where the user can go on typing the name of one of them. */
export function openShapes(naming: string | null = null): void {
  useSavedShapes.setState(naming === null ? { naming } : { naming, section: 'mine' });
  useUi.getState().openPopover('shapes');
}

function change(id: string, next: Partial<SavedShape>) {
  const shapes = known().map((shape) => (shape.file.id === id ? { ...shape, ...next } : shape));
  useSavedShapes.setState({ shapes });
}

let lastTurn: Promise<unknown> = Promise.resolve();

/**
 * One after the other, together with what it changes here. A look into the folder while a shape gets
 * another name would find it twice.
 */
function inTurn<T>(work: () => Promise<T>): Promise<T> {
  const turn = lastTurn.then(work);
  lastTurn = turn.catch(() => undefined);
  return turn;
}

export const inOrder = (shapes: readonly SavedShape[], language: string): SavedShape[] => {
  const { compare } = new Intl.Collator(language, { numeric: true });
  return [...shapes].sort((a, b) => compare(a.name, b.name));
};

/**
 * Looks into the folder again: somebody may have put a file there. Then it reads the pictures that
 * are not known yet, one after another, until `signal` says that nobody is looking any more.
 */
export async function readShapes(session: CoreSession, signal: AbortSignal): Promise<void> {
  await inTurn(async () => {
    const files = await platform.savedShapes.list();
    // What could not be read may have been replaced by now.
    const old = new Map(known().flatMap((it) => (it.isUnreadable ? [] : [[it.file.id, it]])));
    const shapes = files.map((file) => old.get(file.id) ?? { file, name: documentName(file.name) });
    useSavedShapes.setState({ shapes });
  });
  while (!signal.aborted) {
    // Looked for each time: one of them may get another name in the meantime.
    const next = known().find(({ picture }) => picture === undefined);
    if (!next) return;
    change(next.file.id, await lookOf(session, next.file));
  }
}

async function lookOf(session: CoreSession, file: FileRef): Promise<Partial<SavedShape>> {
  try {
    const { bytes } = await platform.readFile(file);
    const png = session.thumbnailOf(bytes);
    return { picture: png && addressOf(png), isUnreadable: false };
  } catch (error) {
    if (!isRefusal(error)) throw error;
    platform.log('warn', `A kept shape cannot be read: ${String(error)}`);
    return { picture: null, isUnreadable: true };
  }
}

const isRefusal = (error: unknown) =>
  error instanceof PlatformError || (error instanceof CoreError && !isCoreCrash(error));

/** Keeps what is selected and lets the user type a name for it. */
export function keepSelected(context: ToolContext): void {
  const { session, viewport } = context;
  refusePictures(session);
  const objects = requireSelection(session);
  const name = nameOf(session, objects);
  const keep = async () => {
    // Without a picture it is of use as well.
    const picture = await viewport.portrait(objects).catch(() => null);
    const bytes = session.savedShape(objects, picture ?? undefined);
    const packed = await compressed({ session, platform, working: withJob }, name, bytes);
    const shape = await inTurn(async (): Promise<SavedShape> => {
      const file = await platform.savedShapes.add(name, packed);
      const added = {
        ...{ file, name: documentName(file.name), isUnreadable: false },
        picture: picture && addressOf(picture),
      };
      // Before the first look into the folder nobody knows what else is in it.
      const others = known().filter(({ file: { id } }) => id !== file.id);
      useSavedShapes.setState({ shapes: [...others, added] });
      return added;
    });
    openShapes(shape.file.id);
    useUi.getState().notify({ kind: 'shapeKept', name: shape.name });
  };
  keep().catch(showProblem);
}

function nameOf(session: CoreSession, objects: readonly ObjectId[]): string {
  const all = session.objects();
  const group = selectedGroup(sceneTree(all, session.groups()), objects.length)?.group;
  const only = objects.length === 1 ? all.find(({ id }) => id === objects[0]) : undefined;
  const name = (group ?? only)?.name;
  return name ? objectName(i18next.t, name) : i18next.t('myShapes.unnamed');
}

export function addShape(context: ToolContext, { file, name }: SavedShape): Promise<void> {
  const read = async () => (await platform.readFile(file)).bytes;
  return addFromFile(context, name, read, (error) => {
    const text = error instanceof CoreError ? error.messageKey : '';
    if (text.startsWith('error.file.')) change(file.id, { isUnreadable: true });
    if (!damaged.has(text)) return false;
    useUi.getState().notify({ kind: 'shapeDamaged', name });
    return true;
  });
}

/** Their texts speak of a backup and of choosing another file; here neither is possible. */
const damaged = new Set(['error.file.damaged', 'error.file.notPolyfinch']);

export async function renameShape({ file }: SavedShape, text: string): Promise<void> {
  const name = text.trim();
  if (!name) return;
  try {
    await inTurn(async () => {
      const renamed = await platform.savedShapes.rename(file, name);
      change(file.id, { file: renamed, name: documentName(renamed.name) });
    });
  } catch (error) {
    showProblem(error);
  }
}

export async function removeShape({ file }: SavedShape): Promise<void> {
  try {
    await inTurn(async () => {
      await platform.savedShapes.remove(file);
      useSavedShapes.setState({ shapes: known().filter((shape) => shape.file.id !== file.id) });
    });
  } catch (error) {
    showProblem(error);
  }
}

/** Other addresses of bytes are not allowed in the app, see `csp` in `tauri.conf.json`. */
function addressOf(png: Uint8Array): string {
  let text = '';
  for (let from = 0; from < png.length; from += 8192) {
    text += String.fromCharCode(...png.subarray(from, from + 8192));
  }
  return `data:image/png;base64,${btoa(text)}`;
}
