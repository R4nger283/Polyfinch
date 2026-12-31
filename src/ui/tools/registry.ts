import {
  BookmarkPlus,
  CircleDot,
  Bug,
  ChevronDown,
  ClipboardPaste,
  Copy,
  Download,
  FilePlus,
  FolderOpen,
  Group,
  ImagePlus,
  Keyboard,
  Link2,
  Link2Off,
  MouseRight,
  PanelRight,
  Repeat,
  Save,
  SaveAll,
  Scissors,
  Search,
  Settings,
  Ungroup,
  Upload,
  DoorOpen,
  GraduationCap,
  Info,
} from 'lucide-react';
import type { ComponentType } from 'react';
import {
  CoreError,
  type CommandName,
  type CoreSession,
  type ObjectId,
  type Shape,
} from '../../session';
import {
  isAreaTool,
  type AreaTool,
  type Shading,
  type ViewTool,
  type Viewport,
} from '../../viewport';
import * as icons from '../icons';
import { beginPrint } from '../printing/newPrint';
import type { Project } from '../project/project';
import type { Level } from '../state/settings';
import { sceneTree, selectedGroup } from '../scene/tree';
import { keepSelected, openShapes } from '../shapes/savedShapes';
import { useUi, type DialogId, type UiState } from '../state/store';
import { importChosenFile } from '../transfer/importing';
import { copyObjects } from '../transfer/pasting';
import { addChosenPicture } from '../transfer/pictures';
import { situationOf } from '../view/menuDirections';
import { editTools } from './editTools';
import { effectTools } from './effectTools';
import { formTools } from './formTools';
import { finderTools } from './finderTools';
import { groupSelected, holeTool } from './holeTool';
import { colorTools } from '../color/colorTools';
import { unwrapTools } from '../unwrap/unwrapTools';
import { goToProperty } from './goToProperty';
import { watchLinks } from './links';
import { addNew, resized, scaleForNew } from './newShapes';
import { partTools } from './partTools';
import {
  changeSomething,
  idsWhere,
  requireSelection,
  sayNothingChanges,
  selectedIds,
} from './selected';
import type { Shortcut } from './shortcuts';
import { sketchTool } from './sketchTool';
import { textTool } from './textTool';
import { turnTools } from './turnTools';
import { usableTool, type EditState } from './useEditing';

export { selectedIds };

/** What a tool may work with. */
export interface ToolContext {
  session: CoreSession;
  project: Project;
  viewport: Viewport;
}

export interface ToolDefinition {
  /** Never shown and never renamed; lessons and settings refer to it. */
  id: string;
  /** The core command this tool runs; null when it does not change the document itself. */
  command: CommandName | null;
  icon: ComponentType<{ size?: number; 'aria-hidden'?: boolean }>;
  shortcut: Shortcut | null;
  /** Work as well but are not shown. */
  otherShortcuts?: readonly Shortcut[];
  /** Prefix of its texts: `<i18nKey>.name` and `<i18nKey>.description` must exist in TR and EN. */
  i18nKey: string;
  /** Value of `data-tutorial-id`; changing it breaks lessons. */
  tutorialId: string;
  /** The same of other buttons that do the same. */
  alsoAt?: readonly string[];
  /** `basic` only when a beginner needs it in the first week. */
  level: Level;
  /** Where its button stands. */
  group:
    | 'file'
    | 'history'
    /** Only in the Edit menu. */
    | 'edit'
    | 'mode'
    | 'shape'
    /** Above the shapes, and in the menu there: those that are needed less often. */
    | 'shapeMenu'
    | 'moreShapes'
    | 'object'
    | 'scene'
    | 'aid'
    | 'view'
    /** In the 3D view while something is being selected. */
    | 'selectWay'
    | 'hidden'
    | 'camera'
    /** At the end of the bar at the top. */
    | 'window'
    | 'app'
    /** Points, edges or faces. */
    | 'kind'
    /** Give them a new shape by dragging. */
    | 'shaping'
    /** For the selected ones. */
    | 'parts'
    /** In the properties. */
    | 'selecting'
    /** In the menu of a tool there, see `menu`. */
    | 'trait'
    | 'similar'
    /** In the properties of objects, and in the menu there. */
    | 'effects'
    | 'effect'
    | 'color'
    | 'material'
    | 'picture'
    /** With a reference picture. */
    | 'card'
    | 'surface'
    /** Below the flat surface. */
    | 'unwrap'
    | 'cleanup'
    | 'form'
    | 'origin'
    | 'transform'
    | 'sharing'
    | 'together';
  /** Whole objects, or the parts of one. Missing for tools that work with both. */
  mode?: 'object' | 'edit';
  /** Its button, and its shortcut as well, opens a menu with the tools of this group. */
  menu?: ToolDefinition['group'];
  /** False for tools of a toolbar group that have their button somewhere else. */
  isInToolbar?: boolean;
  /**
   * For tools that stay on until another one is chosen or they are switched off. `edited` is null
   * while no object is being edited.
   */
  isOn?(ui: UiState, edited: EditState | null): boolean;
  /** What it adds, for tools whose button can be pulled into the 3D view. */
  shape?: (context: ToolContext) => Shape;
  /** May throw a `CoreError`; `runTool` turns it into a message. */
  run(context: ToolContext): void;
}

/** The one of last time, unless it makes no sense for something of this size. */
function fittingReach(radius: number, size: number): number {
  const fits = radius <= size && radius >= size / 50;
  // Not less than what can be set and is remembered.
  return fits || size <= 0 ? radius : Math.max(Number((size / 4).toPrecision(1)), 0.001);
}

/** Before a soft selection is used on another object, which may be much smaller than the last. */
export function fitReach(session: CoreSession) {
  const edited = session.editInfo()?.object;
  const object = session.objects().find(({ id }) => id === edited);
  const { settings, changeSettings } = useUi.getState();
  const softRadius = fittingReach(settings.softRadius, Math.max(...(object?.size ?? [1])));
  if (softRadius !== settings.softRadius) changeSettings({ softRadius });
}

function shapeTool(
  name: string,
  digit: number,
  icon: ToolDefinition['icon'],
  usual: Shape,
  level: Level = 'basic',
  group: ToolDefinition['group'] = 'shape',
): ToolDefinition {
  const shape = ({ viewport }: ToolContext) => resized(usual, scaleForNew(viewport));
  return {
    id: `add${name}`,
    command: 'object.add',
    icon,
    shortcut: { code: `Digit${digit}`, shift: true },
    i18nKey: `tool.add${name}`,
    tutorialId: `tool.add${name}`,
    level,
    group,
    mode: 'object',
    shape,
    run(context) {
      addNew(context, shape(context));
    },
  };
}

/** Decides what the next drag in the 3D view does. */
function modeTool(
  id: string,
  mode: ViewTool | null,
  command: CommandName | null,
  keys: string | Shortcut,
  icon: ToolDefinition['icon'],
  works?: ToolDefinition['mode'],
  level: Level = 'basic',
): ToolDefinition {
  return {
    id,
    command,
    icon,
    shortcut: typeof keys === 'string' ? { code: keys } : keys,
    i18nKey: `tool.${id}`,
    tutorialId: `tool.${id}`,
    level,
    group: works === 'edit' ? 'shaping' : 'mode',
    mode: works,
    isOn({ activeTool }, edited) {
      const usable = usableTool(activeTool, edited !== null);
      // The outline and the brush are ways to select.
      return (isAreaTool(usable) ? null : usable) === mode;
    },
    run() {
      useUi.getState().activateTool(mode);
    },
  };
}

/** Another way to select than with a box. Chosen again it goes back to that. */
function selectWay(id: AreaTool, shortcut: Shortcut, icon: ToolDefinition['icon']): ToolDefinition {
  return {
    ...{ id, command: 'selection.set', icon, shortcut },
    ...{ i18nKey: `tool.${id}`, tutorialId: `tool.${id}`, level: 'advanced', group: 'selectWay' },
    isOn: ({ activeTool }) => activeTool === id,
    run() {
      const { activeTool, activateTool } = useUi.getState();
      activateTool(activeTool === id ? null : id);
    },
  };
}

/** Chosen again it goes back to the solid view. */
function shadingTool(
  mode: Exclude<Shading, 'solid'>,
  code: string,
  icon: ToolDefinition['icon'],
): ToolDefinition {
  return {
    ...{ id: mode, command: null, icon, shortcut: { code } },
    ...{ i18nKey: `tool.${mode}`, tutorialId: `tool.${mode}`, level: 'basic', group: 'view' },
    isOn: ({ shading }) => shading === mode,
    run() {
      const { shading, changeView } = useUi.getState();
      changeView({ shading: shading === mode ? 'solid' : mode });
    },
  };
}

function fileTool(
  id: string,
  shortcut: Shortcut,
  icon: ToolDefinition['icon'],
  action: (context: ToolContext) => Promise<unknown>,
  command: CommandName | null = null,
): ToolDefinition {
  return {
    ...{ id, command, icon, shortcut },
    ...{ i18nKey: `tool.${id}`, tutorialId: `tool.${id}`, level: 'basic', group: 'file' },
    run(context) {
      // It never rejects; the action shows its problems itself.
      void action(context);
    },
  };
}

function dialogTool(
  id: string,
  dialog: DialogId,
  code: string,
  icon: ToolDefinition['icon'],
): ToolDefinition {
  return {
    ...{ id, command: null, icon, shortcut: { code } },
    ...{ i18nKey: `tool.${id}`, tutorialId: `tool.${id}`, level: 'basic', group: 'app' },
    run() {
      useUi.getState().openDialog(dialog);
    },
  };
}

/** Something that the core does with all selected objects. */
function selectionTool(
  id: string,
  command: CommandName,
  shortcut: Shortcut,
  icon: ToolDefinition['icon'],
  group: ToolDefinition['group'],
  run: (session: CoreSession, objects: ObjectId[]) => void,
  level: Level = 'basic',
): ToolDefinition {
  return {
    ...{ id, command, icon, shortcut, level, group },
    ...{ i18nKey: `tool.${id}`, tutorialId: `tool.${id}`, mode: 'object' },
    run({ session }) {
      run(session, selectedIds(session));
    },
  };
}

/** So far out the handles for lining up stand beside the objects, in CSS pixels. */
const ROOM_FOR_HANDLES = 64;

/** The toolbar, the shortcuts and (later) command search and lessons all read this one list. */
export const tools: readonly ToolDefinition[] = [
  fileTool('newFile', { code: 'KeyN', ctrl: true }, FilePlus, ({ project }) => project.begin()),
  fileTool('newPrint', { code: 'KeyN', ctrl: true, shift: true }, icons.PlateIcon, beginPrint),
  fileTool('openFile', { code: 'KeyO', ctrl: true }, FolderOpen, ({ project }) => project.open()),
  fileTool('save', { code: 'KeyS', ctrl: true }, Save, ({ project }) => project.save()),
  fileTool('saveAs', { code: 'KeyS', ctrl: true, shift: true }, SaveAll, ({ project }) =>
    project.saveAs(),
  ),
  fileTool('importFile', { code: 'KeyI', ctrl: true }, Download, importChosenFile, 'object.import'),
  fileTool(
    'addPicture',
    { code: 'KeyY', ctrl: true, shift: true },
    ImagePlus,
    addChosenPicture,
    'image.add',
  ),
  {
    id: 'printCheck',
    command: null,
    icon: icons.PrintCheckIcon,
    shortcut: { code: 'F3' },
    i18nKey: 'tool.printCheck',
    tutorialId: 'tool.printCheck',
    alsoAt: ['export.checkPrint'],
    level: 'basic',
    group: 'file',
    isOn: ({ isCheckingPrint }) => isCheckingPrint,
    run() {
      const { isCheckingPrint, checkPrint } = useUi.getState();
      checkPrint(!isCheckingPrint);
    },
  },
  {
    ...dialogTool('exportFile', 'export', 'KeyE', Upload),
    shortcut: { code: 'KeyE', ctrl: true },
    group: 'file',
  },

  {
    id: 'undo',
    command: null,
    icon: icons.UndoIcon,
    shortcut: { code: 'KeyZ', ctrl: true },
    i18nKey: 'edit.undo',
    tutorialId: 'edit.undo',
    level: 'basic',
    group: 'history',
    run({ session, viewport }) {
      // While a line is being drawn, its last place is what was done last.
      if (viewport.stepBack()) return;
      if (!session.undo()) useUi.getState().notify({ kind: 'nothingToUndo' });
    },
  },
  {
    id: 'redo',
    command: null,
    icon: icons.RedoIcon,
    shortcut: { code: 'KeyY', ctrl: true },
    otherShortcuts: [{ code: 'KeyZ', ctrl: true, shift: true }],
    i18nKey: 'edit.redo',
    tutorialId: 'edit.redo',
    level: 'basic',
    group: 'history',
    run({ session, viewport }) {
      // What was taken back of a line does not come again, and nobody means another step then.
      if (viewport.isLineOpen() || !session.redo())
        useUi.getState().notify({ kind: 'nothingToRedo' });
    },
  },

  {
    id: 'repeatLast',
    command: null,
    icon: Repeat,
    shortcut: { code: 'KeyR', shift: true },
    i18nKey: 'tool.repeatLast',
    tutorialId: 'tool.repeatLast',
    level: 'basic',
    group: 'edit',
    run({ session }) {
      watchLinks(session, () => session.repeatLast());
    },
  },
  {
    ...selectionTool(
      'copy',
      'object.paste',
      { code: 'KeyC', ctrl: true },
      Copy,
      'edit',
      (session, objects) => {
        copyObjects(session, objects);
        useUi.getState().notify({ kind: 'copied', count: objects.length });
      },
    ),
    command: null,
  },
  selectionTool(
    'cut',
    'object.delete',
    { code: 'KeyX', ctrl: true },
    Scissors,
    'edit',
    (session, objects) => {
      copyObjects(session, objects);
      session.execute({ name: 'object.delete', params: { objects } });
    },
  ),
  selectionTool(
    'paste',
    'object.paste',
    { code: 'KeyV', ctrl: true },
    ClipboardPaste,
    'edit',
    (session) => {
      if (!session.paste()) useUi.getState().notify({ kind: 'nothingToPaste' });
    },
  ),

  modeTool('select', null, 'selection.set', 'KeyQ', icons.SelectIcon),
  selectWay('lassoSelect', { code: 'KeyZ' }, icons.LassoSelectIcon),
  selectWay('brushSelect', { code: 'KeyZ', shift: true }, icons.BrushSelectIcon),
  modeTool('move', 'move', 'object.move', 'KeyW', icons.MoveIcon),
  modeTool('rotate', 'rotate', 'object.rotate', 'KeyE', icons.RotateIcon),
  modeTool('resize', 'resize', 'object.resize', 'KeyR', icons.ResizeIcon),
  modeTool('extrude', 'extrude', 'mesh.extrude', 'KeyD', icons.ExtrudeIcon, 'edit'),
  modeTool('inset', 'inset', 'mesh.inset', 'KeyN', icons.InsetIcon, 'edit'),
  modeTool('bevel', 'bevel', 'mesh.bevel', 'KeyU', icons.BevelIcon, 'edit'),
  modeTool('cutLoop', 'cutLoop', 'mesh.cutLoop', 'KeyV', icons.CutLoopIcon, 'edit'),
  modeTool('knife', 'knife', 'mesh.knife', 'KeyK', icons.KnifeIcon, 'edit'),
  modeTool('slide', 'slide', 'mesh.slide', 'KeyY', icons.SlideIcon, 'edit'),
  {
    ...modeTool('bisect', 'bisect', 'mesh.bisect', 'KeyU', icons.BisectIcon, 'edit'),
    shortcut: { code: 'KeyU', shift: true },
  },
  modeTool(
    ...(['weld', 'weld', 'mesh.weld', { code: 'KeyM', ctrl: true, shift: true }] as const),
    ...([icons.WeldIcon, 'edit', 'advanced'] as const),
  ),
  modeTool(
    ...(['rip', 'rip', 'mesh.rip', { code: 'KeyB', ctrl: true, shift: true }] as const),
    ...([icons.RipIcon, 'edit', 'advanced'] as const),
  ),
  modeTool('measure', 'measure', null, 'KeyM', icons.MeasureIcon),
  {
    id: 'snap',
    command: null,
    icon: icons.SnapIcon,
    shortcut: { code: 'KeyS' },
    i18nKey: 'tool.snap',
    tutorialId: 'tool.snap',
    level: 'basic',
    group: 'aid',
    isOn: ({ settings }) => settings.snapping,
    run() {
      const { settings, changeSettings } = useUi.getState();
      changeSettings({ snapping: !settings.snapping });
    },
  },
  {
    id: 'soft',
    command: null,
    icon: icons.SoftIcon,
    shortcut: { code: 'KeyS', shift: true },
    i18nKey: 'tool.soft',
    tutorialId: 'tool.soft',
    level: 'basic',
    group: 'aid',
    mode: 'edit',
    isOn: ({ settings }) => settings.soft,
    run({ session }) {
      fitReach(session);
      const { settings, changeSettings } = useUi.getState();
      changeSettings({ soft: !settings.soft });
    },
  },
  {
    id: 'mirrorEditing',
    command: 'edit.setMirror',
    icon: icons.MirrorIcon,
    shortcut: { code: 'KeyA' },
    i18nKey: 'tool.mirrorEditing',
    tutorialId: 'tool.mirrorEditing',
    level: 'basic',
    group: 'aid',
    mode: 'edit',
    isOn: (_, edited) => edited?.mirror ?? false,
    run({ session }) {
      const on = !session.editInfo()?.mirror;
      session.execute({ name: 'edit.setMirror', params: { on } });
    },
  },
  shadingTool('wireframe', 'KeyT', icons.WireframeIcon),
  shadingTool('xray', 'KeyX', icons.XrayIcon),
  shadingTool('material', 'Digit4', icons.MaterialIcon),
  {
    id: 'viewSettings',
    command: null,
    icon: icons.ViewSettingsIcon,
    shortcut: { code: 'F7' },
    i18nKey: 'tool.viewSettings',
    tutorialId: 'tool.viewSettings',
    level: 'advanced',
    group: 'view',
    run() {
      const { popover, openPopover } = useUi.getState();
      openPopover(popover === 'view' ? null : 'view');
    },
  },

  {
    id: 'showAll',
    command: null,
    icon: icons.ShowAllIcon,
    shortcut: { code: 'Home' },
    i18nKey: 'nav.showAll',
    tutorialId: 'nav.showAll',
    level: 'basic',
    group: 'camera',
    run({ viewport }) {
      viewport.showAll();
    },
  },
  {
    id: 'focus',
    command: null,
    icon: icons.FocusIcon,
    shortcut: { code: 'KeyF' },
    i18nKey: 'nav.focus',
    tutorialId: 'nav.focus',
    level: 'basic',
    group: 'camera',
    run({ session, viewport }) {
      requireSelection(session);
      viewport.showSelected();
    },
  },
  {
    id: 'flatView',
    command: null,
    icon: icons.FlatViewIcon,
    shortcut: { code: 'KeyP' },
    i18nKey: 'nav.flat',
    tutorialId: 'nav.flat',
    level: 'basic',
    group: 'camera',
    isOn: ({ flatView }) => flatView,
    run({ viewport }) {
      const { flatView, changeView, notify } = useUi.getState();
      if (viewport.isCutOpen()) notify({ kind: 'viewHeld' });
      else changeView({ flatView: !flatView });
    },
  },

  {
    id: 'sidePanels',
    command: null,
    icon: PanelRight,
    shortcut: { code: 'F7', shift: true },
    i18nKey: 'tool.sidePanels',
    tutorialId: 'tool.sidePanels',
    level: 'basic',
    group: 'window',
    isOn: ({ sideIsOpen }) => sideIsOpen,
    run() {
      const { sideIsOpen, openSide } = useUi.getState();
      openSide(!sideIsOpen);
    },
  },

  shapeTool('Cube', 1, icons.CubeIcon, { kind: 'cube', size: 1 }),
  shapeTool('Sphere', 2, icons.SphereIcon, {
    kind: 'sphere',
    radius: 0.5,
    segments: 32,
    rings: 16,
  }),
  shapeTool('Cylinder', 3, icons.CylinderIcon, {
    kind: 'cylinder',
    radius: 0.5,
    height: 1,
    segments: 32,
  }),
  shapeTool('Cone', 4, icons.ConeIcon, {
    kind: 'cone',
    radius: 0.5,
    height: 1,
    segments: 32,
  }),
  shapeTool('Plane', 5, icons.PlaneIcon, { kind: 'plane', size: 1, segments: 1 }),
  shapeTool('Torus', 6, icons.TorusIcon, {
    kind: 'torus',
    radius: 0.375,
    tubeRadius: 0.125,
    segments: 48,
    tubeSegments: 16,
  }),
  ...partTools,
  shapeTool(
    'Icosphere',
    7,
    icons.IcosphereIcon,
    { kind: 'icosphere', radius: 0.5, subdivisions: 3 },
    'advanced',
    'moreShapes',
  ),
  textTool,
  sketchTool,
  {
    id: 'moreShapes',
    command: 'object.add',
    icon: ChevronDown,
    shortcut: { code: 'Digit0', shift: true },
    i18nKey: 'tool.moreShapes',
    tutorialId: 'tool.moreShapes',
    level: 'basic',
    group: 'shapeMenu',
    menu: 'moreShapes',
    mode: 'object',
    run() {
      const { popover, openPopover } = useUi.getState();
      if (popover === 'shapes') openPopover(null);
      else openShapes();
    },
  },
  {
    id: 'keepShape',
    command: null,
    icon: BookmarkPlus,
    shortcut: { code: 'Digit0', ctrl: true },
    i18nKey: 'tool.keepShape',
    tutorialId: 'tool.keepShape',
    alsoAt: ['myShapes.keep'],
    level: 'basic',
    group: 'edit',
    mode: 'object',
    run: keepSelected,
  },

  {
    id: 'duplicate',
    command: 'object.duplicate',
    icon: icons.DuplicateIcon,
    shortcut: { code: 'KeyD', ctrl: true },
    i18nKey: 'tool.duplicate',
    tutorialId: 'tool.duplicate',
    level: 'basic',
    group: 'object',
    mode: 'object',
    run({ session }) {
      const objects = selectedIds(session);
      const offset = session.offsetForCopies(objects);
      session.execute({ name: 'object.duplicate', params: { objects, offset, linked: false } });
    },
  },
  selectionTool(
    'duplicateLinked',
    'object.duplicate',
    { code: 'KeyD', ctrl: true, shift: true },
    icons.DuplicateLinkedIcon,
    'sharing',
    (session, objects) => {
      const offset = session.offsetForCopies(objects);
      session.execute({ name: 'object.duplicate', params: { objects, offset, linked: true } });
    },
    'advanced',
  ),
  holeTool,
  {
    id: 'dropToGround',
    command: 'object.dropToGround',
    icon: icons.DropToGroundIcon,
    shortcut: { code: 'KeyG' },
    i18nKey: 'tool.dropToGround',
    tutorialId: 'tool.dropToGround',
    level: 'basic',
    group: 'object',
    mode: 'object',
    run({ session }) {
      const objects = selectedIds(session);
      changeSomething(session, { name: 'object.dropToGround', params: { objects } });
    },
  },
  {
    ...modeTool('place', 'place', 'object.placeOn', 'KeyU', icons.PlaceToolIcon, 'object'),
    shortcut: { code: 'KeyU', ctrl: true },
    group: 'object',
  },
  {
    id: 'align',
    command: 'object.align',
    icon: icons.AlignToolIcon,
    shortcut: { code: 'KeyL' },
    i18nKey: 'tool.align',
    tutorialId: 'tool.align',
    level: 'basic',
    group: 'object',
    mode: 'object',
    isOn: ({ activeTool }, edited) => edited === null && activeTool === 'align',
    run({ session, viewport }) {
      const { activeTool, activateTool } = useUi.getState();
      if (activeTool === 'align') {
        activateTool('move');
        return;
      }
      const needed = 2;
      if (requireSelection(session).length < needed) {
        throw new CoreError('selection.tooFew', 'error.selection.tooFew', { needed });
      }
      activateTool('align');
      // Its handles stand around all of them.
      viewport.bringIntoView(ROOM_FOR_HANDLES);
      goToProperty('align.x.min');
    },
  },
  {
    id: 'delete',
    command: 'object.delete',
    icon: icons.DeleteIcon,
    shortcut: { code: 'Delete' },
    i18nKey: 'tool.delete',
    tutorialId: 'tool.delete',
    level: 'basic',
    group: 'object',
    run({ session }) {
      // Either way it stands for what is selected right now.
      if (session.editInfo()) session.execute({ name: 'mesh.delete', params: {} });
      else session.execute({ name: 'object.delete', params: { objects: selectedIds(session) } });
    },
  },

  {
    id: 'selectAll',
    command: 'selection.set',
    icon: icons.SelectAllIcon,
    shortcut: { code: 'KeyA', ctrl: true },
    i18nKey: 'tool.selectAll',
    tutorialId: 'tool.selectAll',
    level: 'basic',
    group: 'scene',
    run({ session }) {
      if (session.editInfo()) {
        session.execute({ name: 'edit.selectBy', params: { by: 'all' } });
        return;
      }
      // A locked picture is safe from everything but its row in the scene list.
      const objects = idsWhere(session, ({ visible, image }) => visible && !image?.look.locked);
      session.execute({ name: 'selection.set', params: { objects } });
    },
  },
  {
    id: 'rename',
    command: 'object.rename',
    icon: icons.RenameIcon,
    shortcut: { code: 'F2' },
    i18nKey: 'tool.rename',
    tutorialId: 'tool.rename',
    level: 'basic',
    group: 'scene',
    run({ session }) {
      const chosen = requireSelection(session);
      const tree = sceneTree(session.objects(), session.groups());
      const id = selectedGroup(tree, chosen.length)?.group.id ?? chosen[0];
      if (id !== undefined) useUi.getState().rename(id);
    },
  },
  selectionTool(
    'group',
    'group.create',
    { code: 'KeyG', ctrl: true },
    Group,
    'scene',
    groupSelected,
  ),
  selectionTool(
    'ungroup',
    'group.dissolve',
    { code: 'KeyG', ctrl: true, shift: true },
    Ungroup,
    'scene',
    (session, objects) => {
      session.execute({ name: 'group.dissolve', params: { objects } });
    },
  ),
  selectionTool(
    'attach',
    'object.attach',
    { code: 'KeyP', ctrl: true },
    Link2,
    'edit',
    (session) => {
      requireSelection(session);
      useUi.getState().startAttaching();
      goToProperty('object.follows');
    },
    'advanced',
  ),
  selectionTool(
    'detach',
    'object.detach',
    { code: 'KeyP', ctrl: true, shift: true },
    Link2Off,
    'edit',
    (session, objects) => {
      session.execute({ name: 'object.detach', params: { objects } });
    },
    'advanced',
  ),
  {
    id: 'hide',
    command: 'object.setVisible',
    icon: icons.HideIcon,
    shortcut: { code: 'KeyH' },
    i18nKey: 'tool.hide',
    tutorialId: 'tool.hide',
    level: 'basic',
    group: 'scene',
    mode: 'object',
    run({ session }) {
      const params = { objects: selectedIds(session), visible: false };
      session.execute({ name: 'object.setVisible', params });
    },
  },
  {
    id: 'showOnly',
    command: 'object.setVisible',
    icon: icons.ShowOnlyIcon,
    shortcut: { code: 'KeyI' },
    i18nKey: 'tool.showOnly',
    tutorialId: 'tool.showOnly',
    level: 'basic',
    group: 'scene',
    mode: 'object',
    run({ session }) {
      requireSelection(session);
      const seen = idsWhere(session, ({ selected, visible }) => !selected && visible);
      const hidden = idsWhere(session, ({ visible }) => !visible);
      // Pressed again, when nothing else is left to hide, it brings everything back.
      const params =
        seen.length > 0 ? { objects: seen, visible: false } : { objects: hidden, visible: true };
      if (params.objects.length === 0) sayNothingChanges();
      session.execute({ name: 'object.setVisible', params });
    },
  },
  {
    id: 'showHidden',
    command: 'object.setVisible',
    icon: icons.ShowIcon,
    shortcut: { code: 'KeyH', shift: true },
    i18nKey: 'tool.showHidden',
    tutorialId: 'tool.showHidden',
    level: 'basic',
    group: 'hidden',
    run({ session }) {
      const objects = idsWhere(session, ({ visible }) => !visible);
      if (objects.length === 0) sayNothingChanges();
      session.execute({ name: 'object.setVisible', params: { objects, visible: true } });
    },
  },

  ...editTools,
  ...formTools,
  ...turnTools,
  ...finderTools,
  ...effectTools,
  ...colorTools,
  ...unwrapTools,

  dialogTool('commandSearch', 'commands', 'Space', Search),
  {
    id: 'roundMenu',
    command: null,
    icon: MouseRight,
    shortcut: { code: 'F10', shift: true },
    // The key between Alt Gr and Ctrl, which many small keyboards do not have.
    otherShortcuts: [{ code: 'ContextMenu' }],
    i18nKey: 'tool.roundMenu',
    tutorialId: 'tool.roundMenu',
    level: 'basic',
    group: 'app',
    run({ session, viewport }) {
      // About what is selected, wherever the pointer happens to rest: that one belongs to the mouse.
      const situation = situationOf(session, selectedIds(session).length > 0);
      useUi.getState().showRoundMenu({ at: viewport.getPointer(), situation, aimed: null });
    },
  },
  dialogTool('settings', 'settings', 'F9', Settings),
  dialogTool('welcome', 'welcome', 'F4', DoorOpen),
  {
    ...dialogTool('lessons', 'lessons', 'F1', GraduationCap),
    shortcut: { code: 'F1', shift: true },
  },
  {
    ...{ id: 'recordLesson', command: null, icon: CircleDot, shortcut: { code: 'F8' } },
    ...{ i18nKey: 'tool.recordLesson', tutorialId: 'tool.recordLesson' },
    ...{ level: 'advanced', group: 'app' },
    isOn: ({ isRecording }) => isRecording,
    run() {
      const { isRecording, record } = useUi.getState();
      // The lessons listen to this; `src/tutorial` does the rest.
      record(!isRecording);
    },
  },
  dialogTool('shortcuts', 'shortcuts', 'F1', Keyboard),
  { ...dialogTool('about', 'about', 'F1', Info), shortcut: { code: 'F1', ctrl: true } },
  { ...dialogTool('report', 'report', 'F2', Bug), shortcut: { code: 'F2', ctrl: true } },
];

/** `isEditing` leaves out what does not work in that mode; without it both are meant. */
export function visibleTools(
  all: readonly ToolDefinition[],
  level: Level,
  isEditing?: boolean,
): ToolDefinition[] {
  return all.filter(
    (tool) =>
      (level === 'advanced' || tool.level === 'basic') &&
      (isEditing === undefined || tool.mode !== (isEditing ? 'object' : 'edit')),
  );
}
