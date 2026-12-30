/** "My Shapes": what the user keeps to add it to any project. */
import i18next from 'i18next';
import { create } from 'zustand';
import { platform } from '../../platform';
import type { CoreSession, ObjectId } from '../../session';
import { showProblem } from '../errors/showProblem';
import { createKeptFiles, type Kept } from '../kept/keptFiles';
import { objectName } from '../scene/objectName';
import { sceneTree, selectedGroup } from '../scene/tree';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import { refusePictures, requireSelection } from '../tools/selected';
import { addFromFile } from './addFromFile';
import { readyParts, type PartSection } from './library';

export const savedShapes = createKeptFiles('savedShapes');
export const useSavedShapes = savedShapes.useKept;

/** What the window can show below the tools; `mine` are the shapes that the user keeps. */
export type ShapeSection = PartSection | 'mine';
export const shapeSections: readonly ShapeSection[] = [
  ...(Object.keys(readyParts) as PartSection[]),
  'mine',
];
/** The one that is shown; the window opens again where it was left. */
export const useShapeSection = create<{ section: ShapeSection }>()(() => ({ section: 'home' }));

/** Opens the window with the shapes, where the user can go on typing the name of one of them. */
export function openShapes(naming: string | null = null): void {
  useSavedShapes.setState({ naming });
  if (naming !== null) useShapeSection.setState({ section: 'mine' });
  useUi.getState().openPopover('shapes');
}

/** Keeps what is selected and lets the user type a name for it. */
export function keepSelected({ session, viewport }: ToolContext): void {
  refusePictures(session);
  const objects = requireSelection(session);
  const name = nameOf(session, objects);
  const keep = async () => {
    // Without a picture it is of use as well.
    const picture = await viewport.portrait(objects).catch(() => null);
    const bytes = session.savedShape(objects, picture ?? undefined);
    const shape = await savedShapes.add(session, name, bytes, picture);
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

export function addShape(context: ToolContext, shape: Kept): Promise<void> {
  const { file, name } = shape;
  const read = async () => (await platform.readFile(file)).bytes;
  return addFromFile(context, name, read, (error) => {
    if (!savedShapes.isDamaged(shape, error)) return false;
    useUi.getState().notify({ kind: 'shapeDamaged', name });
    return true;
  });
}
