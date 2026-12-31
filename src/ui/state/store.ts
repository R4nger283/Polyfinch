import { create } from 'zustand';
import type { Command, CoreError, ElementKind, Layout, ObjectId, SceneId } from '../../session';
import type { FileErrorCode, MissedUpdate, RecoveryEntry, UpdateSearch } from '../../platform';
import type { DragInfo, Shading, SketchBody, Viewport, ViewTool } from '../../viewport';
import type { FatalProblem } from '../errors/classify';
import type { RunningJob } from '../jobs/withJob';
import type { ProjectState, UnsavedAnswer } from '../project/project';
import type { Tip } from '../tips/rules';
import type { ToolDefinition } from '../tools/registry';
import type { ImportReview } from '../transfer/ImportDialog';
import type { RoundMenuState } from '../view/menuDirections';
import { defaultSettings, type Settings } from './settings';

export type DialogId =
  | ('commands' | 'settings' | 'shortcuts' | 'recovery' | 'import' | 'export')
  | ('firstStart' | 'welcome' | 'lessons')
  | ('about' | 'licences' | 'report');
/** Small windows below a button; they do not cover the model. */
export type PopoverId = 'view' | 'soft' | 'shapes' | 'brushColor';
export type PanelId = 'scene' | 'properties' | 'lastOperation' | 'history';

export type Cleanup = 'closeHoles' | 'mergeNear' | 'dissolveFlat' | 'deleteLoose';
/** Tools that select by a rule. */
export type Finder =
  | ('findOpenEdges' | 'findCrowdedEdges' | 'findInterior' | 'findLoose' | 'findManySided')
  | ('findTriangles' | 'findSharp' | 'similarSize' | 'similarDirection' | 'similarCount')
  | 'selectEvery';

/** What the painting brush does. */
export interface PaintBrushState {
  /** Like `#d2433c`. It is kept while paint is taken off. */
  brushColor: string;
  isErasing: boolean;
  /** Up to 1. */
  brushStrength: number;
}

/** A short sentence in the bottom strip. Stored as keys so that it follows a language change. */
export type Notice =
  | { kind: 'coreError'; error: CoreError }
  | { kind: 'platformError'; code: FileErrorCode }
  | { kind: 'saved' | 'imported' | 'pictureAdded' | 'coveredWith' | 'exported'; name: string }
  /** `materials` is a second file, without which the first one has no colours. */
  | { kind: 'exportedWith'; name: string; materials: string }
  /** One of the shapes that the user keeps for all projects. */
  | { kind: 'shapeKept' | 'shapeDamaged'; name: string }
  /** The same for materials. */
  | { kind: 'materialKept' | 'materialDamaged'; name: string }
  /** Something came into the scene, which only whole objects can do. */
  | { kind: 'editingEnded'; name: string }
  | { kind: 'copied'; count: number }
  /** Of the program: downloaded, and installed when the window closes. */
  | { kind: 'updateReady'; version: string; byHand?: boolean }
  /** Was to be installed when the program was closed last, and is not there. */
  | ({ kind: 'updateMissed' } & MissedUpdate)
  /** How much a tool that repairs the model has found. */
  | { kind: 'cleaned'; tool: Cleanup; count: number }
  /** The same search with more room, if that can help. */
  | { kind: 'foundNothing'; tool: Finder; wider: readonly Command[] }
  /** A tool was asked for that only works with whole objects, or only with parts of one. */
  | { kind: 'wrongMode'; needed: 'object' | 'edit'; tool: ToolDefinition }
  /** Its points are too far from each other for the brush. */
  | { kind: 'fewPoints'; object: ObjectId }
  /** The marks have changed, but somebody has put the pieces of the surface where they are. */
  | { kind: 'seamsWait'; object: ObjectId; layout: Layout }
  | {
      kind:
        | 'holdAndDrag'
        | 'settingsNotSaved'
        | 'nothingToUndo'
        | 'nothingToRedo'
        | 'nothingToPaste'
        /** The selected things are plain, or have different materials. */
        | 'nothingToKeep'
        | 'nothingByAngle'
        | 'notANumber'
        /** With the knife: beside the model, and while a line is being drawn. */
        | 'knifeMissed'
        | 'viewHeld'
        /** With the pencil: the sky, or a wall that is seen from its edge. */
        | 'sketchMissed'
        /** Turned in the meantime, so that the drawing is seen from its edge. */
        | 'sketchEdgeOn'
        | 'tipIsOff'
        | 'recoveryNotKept'
        /** Fixing a transform has given linked copies different shapes. */
        | 'linksCut'
        /** Nothing may be seen of it at first. */
        | 'mirrorAdded'
        /** What to do with a hole now, and why a group with one looks as before. */
        | 'holeMade'
        | 'holeNeedsSolid'
        | 'holeMisses'
        /** Parts can be stretched only along the axes of their object. */
        | 'onlyObjectAxes';
    };

export interface UiState {
  settings: Settings;
  closedPanels: readonly PanelId[];
  /** The panels at the right. Not saved: without them the program looks broken the next day. */
  sideIsOpen: boolean;
  /** The window in front of the program. */
  dialog: DialogId | null;
  popover: PopoverId | null;
  project: ProjectState;
  /** Set while the user is being asked about unsaved changes; call it with the answer. */
  unsavedQuestion: ((answer: UnsavedAnswer) => void) | null;
  /** Unsaved work of a program that crashed. */
  recoverable: readonly RecoveryEntry[];
  /** What the import window is about. */
  imported: ImportReview | null;
  /** Files that are being read or written, oldest first. */
  jobs: readonly RunningJob[];
  /** For actions that do not start in a component. */
  viewport: Viewport | null;
  /** What a drag in the 3D view does; null is the plain select tool. */
  activeTool: ViewTool | null;
  /** With which object others are lined up; null for the box around all of them. */
  alignAnchor: ObjectId | null;
  /** What the pencil makes of a line: what was drawn last. */
  sketchBody: SketchBody;
  paintBrush: PaintBrushState;
  /** With what the editing mode begins: what was used last. */
  elementKind: ElementKind;
  /** Not saved: transparent objects would puzzle whoever opens the program the next day. */
  shading: Shading;
  flatView: boolean;
  /** The menu around the pointer; null while it is closed. */
  roundMenu: RoundMenuState | null;
  /** Whose name is being typed in the scene list; an object or a group. */
  renaming: SceneId | null;
  /** The field for attaching was asked for; otherwise beginners do not see it. */
  isAttaching: boolean;
  /** Any colour can be mixed in the properties, not only a ready one be chosen. */
  isMixing: boolean;
  /** The id of the tool whose menu is open. */
  toolMenu: string | null;
  /** The panel that says whether the model can be printed in 3D is open. */
  isCheckingPrint: boolean;
  /** The panel that shows the surface of what is edited flat is open. */
  unwrapIsOpen: boolean;
  /** The model was begun for the printer, so what that prints on lies below it. */
  isForPrinting: boolean;
  /** How much smaller than usual the last new shape was; the next one is like it. */
  shapeScale: number;
  /** The same for all shapes, however close the user looks: a lesson counts on their size. */
  fixedShapeScale: number | null;
  /** What is being dragged in the 3D view right now. */
  dragging: DragInfo['kind'] | null;
  /** What is done is written down as the draft of a lesson; for authors. */
  isRecording: boolean;
  notice: Notice | null;
  /** Advice that nobody asked for; a notice goes before it. */
  tip: Tip | null;
  /** What is known about newer versions; null: nobody has looked yet. */
  update: UpdateSearch | { kind: 'searching' } | ({ kind: 'missed' } & MissedUpdate) | null;
  /** Newer versions wait for a button, because the system asks for a password. */
  updatesByHand: boolean;
  fatal: FatalProblem | null;
  changeSettings: (change: Partial<Settings>) => void;
  togglePanel: (panel: PanelId) => void;
  showPanel: (panel: PanelId) => void;
  openSide: (sideIsOpen: boolean) => void;
  openDialog: (dialog: DialogId | null) => void;
  openPopover: (popover: PopoverId | null) => void;
  setRecoverable: (entries: readonly RecoveryEntry[]) => void;
  activateTool: (tool: ViewTool | null) => void;
  /** Chosen again it does not count any more. */
  chooseAnchor: (object: ObjectId) => void;
  chooseSketchBody: (body: SketchBody) => void;
  changeBrush: (change: Partial<PaintBrushState>) => void;
  rememberKind: (kind: ElementKind) => void;
  changeView: (change: Partial<Pick<UiState, 'shading' | 'flatView'>>) => void;
  setDragging: (dragging: DragInfo['kind'] | null) => void;
  showRoundMenu: (menu: RoundMenuState | null) => void;
  /** Opens the name for typing; null when that is over. */
  rename: (id: SceneId | null) => void;
  startAttaching: () => void;
  setMixing: (isMixing: boolean) => void;
  record: (isRecording: boolean) => void;
  openToolMenu: (tool: string | null) => void;
  checkPrint: (isCheckingPrint: boolean) => void;
  openUnwrap: (unwrapIsOpen: boolean) => void;
  notify: (notice: Notice) => void;
  /** For when the notice no longer applies, e.g. because the next attempt worked. */
  clearNotice: () => void;
  closeTip: () => void;
  fail: (problem: FatalProblem) => void;
}

const noticeMs = 6000;
/** Has a button that must be reached, or comes when nobody has asked for anything. */
const longNoticeMs = 20_000;
let noticeTimer: ReturnType<typeof setTimeout> | undefined;

/** Interface state only. The document is never copied here; it is read from the session. */
export const useUi = create<UiState>()((set) => ({
  settings: defaultSettings('tr'),
  // Long, and rarely needed: Undo does the same step by step.
  closedPanels: ['history'],
  sideIsOpen: true,
  dialog: null,
  popover: null,
  project: { name: '', file: null, modified: false },
  unsavedQuestion: null,
  recoverable: [],
  imported: null,
  jobs: [],
  viewport: null,
  activeTool: 'move',
  alignAnchor: null,
  sketchBody: 'thick',
  paintBrush: { brushColor: '#d2433c', isErasing: false, brushStrength: 1 },
  elementKind: 'faces',
  shading: 'solid',
  flatView: false,
  roundMenu: null,
  renaming: null,
  isAttaching: false,
  isMixing: false,
  toolMenu: null,
  isCheckingPrint: false,
  unwrapIsOpen: false,
  isForPrinting: false,
  shapeScale: 1,
  fixedShapeScale: null,
  dragging: null,
  isRecording: false,
  notice: null,
  tip: null,
  update: null,
  updatesByHand: false,
  fatal: null,
  changeSettings: (change) => {
    set((state) => ({ settings: { ...state.settings, ...change } }));
  },
  togglePanel: (panel) => {
    set(({ closedPanels }) => ({
      closedPanels: closedPanels.includes(panel)
        ? closedPanels.filter((id) => id !== panel)
        : [...closedPanels, panel],
    }));
  },
  showPanel: (panel) => {
    set(({ closedPanels }) => ({
      closedPanels: closedPanels.filter((id) => id !== panel),
      sideIsOpen: true,
    }));
  },
  openSide: (sideIsOpen) => {
    set({ sideIsOpen });
  },
  openDialog: (dialog) => {
    // The bytes of a large file must not stay in memory for ever.
    set({ dialog, imported: null });
  },
  openPopover: (popover) => {
    set({ popover });
  },
  setRecoverable: (recoverable) => {
    set({ recoverable });
  },
  activateTool: (activeTool) => {
    set({ activeTool, alignAnchor: null });
  },
  chooseAnchor: (object) => {
    set(({ alignAnchor }) => ({ alignAnchor: alignAnchor === object ? null : object }));
  },
  chooseSketchBody: (sketchBody) => {
    set({ sketchBody });
  },
  changeBrush: (change) => {
    set(({ paintBrush }) => ({ paintBrush: { ...paintBrush, ...change } }));
  },
  rememberKind: (elementKind) => {
    set({ elementKind });
  },
  changeView: (change) => {
    set(change);
  },
  setDragging: (dragging) => {
    set((state) => (state.dragging === dragging ? state : { dragging }));
  },
  showRoundMenu: (roundMenu) => {
    set({ roundMenu });
  },
  rename: (renaming) => {
    // Typing in a closed panel would be invisible.
    set(({ closedPanels, sideIsOpen }) => ({
      renaming,
      closedPanels: closedPanels.filter((id) => renaming === null || id !== 'scene'),
      sideIsOpen: sideIsOpen || renaming !== null,
    }));
  },
  startAttaching: () => {
    set({ isAttaching: true });
  },
  setMixing: (isMixing) => {
    set({ isMixing });
  },
  record: (isRecording) => {
    set({ isRecording });
  },
  openToolMenu: (toolMenu) => {
    set({ toolMenu });
  },
  checkPrint: (isCheckingPrint) => {
    set(({ sideIsOpen }) => ({ isCheckingPrint, sideIsOpen: sideIsOpen || isCheckingPrint }));
  },
  openUnwrap: (unwrapIsOpen) => {
    set(({ sideIsOpen }) => ({ unwrapIsOpen, sideIsOpen: sideIsOpen || unwrapIsOpen }));
  },
  notify: (notice) => {
    clearTimeout(noticeTimer);
    set({ notice });
    const isLong =
      notice.kind === 'updateMissed' ||
      notice.kind === 'fewPoints' ||
      notice.kind === 'seamsWait' ||
      (notice.kind === 'foundNothing' && notice.wider.length > 0);
    noticeTimer = setTimeout(
      () => {
        set({ notice: null });
      },
      isLong ? longNoticeMs : noticeMs,
    );
  },
  clearNotice: () => {
    clearTimeout(noticeTimer);
    set({ notice: null });
  },
  closeTip: () => {
    set((state) => (state.tip ? { tip: null } : state));
  },
  // The first problem is the cause; later ones are usually its echoes.
  fail: (problem) => {
    set((state) => ({ fatal: state.fatal ?? problem }));
  },
}));
