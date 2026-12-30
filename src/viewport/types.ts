import type {
  Axes,
  Color,
  Command,
  CoreError,
  CoreSession,
  JobControl,
  ObjectId,
  MaterialId,
  Paint,
  SavedPaint,
  Shape,
  SnapTo,
  Soft,
  Surfaces,
} from '../session';
import type { Drag } from './gestures';
import type { Hints } from './hintShapes';
import type { PicturePlace } from './picture-place';

/**
 * The button was let go before everything was ready for the paint. `rest` goes on with what has
 * been begun, and then the command is quick; until then nothing else may happen to the model.
 */
export type CarryOut = (
  command: Command | SavedPaint,
  rest: (control: JobControl) => Promise<void>,
) => void;

/** What something can be painted with: also a material that was kept for all projects. */
export type Coat = Paint | Omit<SavedPaint, 'on'>;

export type Navigation = 'mouse' | 'touchpad';
export type ViewSide = 'front' | 'back' | 'left' | 'right' | 'top' | 'bottom';

/** Z is up; the front of a model faces -Y. Angles are radians. */
export interface CameraState {
  target: [number, number, number];
  distance: number;
  /** Rotation around Z; 0 looks from the front (-Y) towards +Y, +PI/2 looks from the right (+X). */
  yaw: number;
  /** Height angle; 0 is horizontal, +PI/2 looks straight down from the top. */
  pitch: number;
  /** Flat view: no perspective, equal lengths look equally long however far away they are. */
  flat: boolean;
}

/** `wireframe` shows only the edges, `xray` also the surfaces but transparent. */
export type Shading = 'solid' | 'wireframe' | 'xray' | 'material';
/** Whether one sees through everything, and not only through what is made of glass. */
export const isSeenThrough = (shading: Shading) => shading === 'wireframe' || shading === 'xray';

/** Places on the model, in the world and in metres. */
export interface Marks {
  /** Two ends each. */
  lines: Float32Array;
  /** Three corners each. */
  triangles: Float32Array;
}

/** What can be seen besides the model. */
export interface ViewExtras {
  grid: boolean;
  /** The red, green and blue line through the middle of the world. */
  axes: boolean;
  /** Where the faces of the edited object, or of the selected ones, have their front. */
  directions: boolean;
}

export type TransformTool = 'move' | 'rotate' | 'resize';
/** For parts of the object that is being edited. */
export type ShapingTool = 'extrude' | 'inset' | 'bevel' | 'cutLoop' | 'slide' | 'rip';
/** Tools that change something by dragging it. */
export type DragTool = TransformTool | ShapingTool;
/** Selecting with a drawn outline, or with a round brush, instead of with a box. */
export type AreaTool = 'lassoSelect' | 'brushSelect';
export const isAreaTool = (tool: ViewTool | null): tool is AreaTool =>
  tool === 'lassoSelect' || tool === 'brushSelect';
/** What a drag with the left button does; without a tool it selects. */
export type ViewTool =
  | (DragTool | AreaTool)
  | ('weld' | 'measure' | 'bisect' | 'knife' | 'sketch')
  /** Puts objects on faces of others. */
  | 'place'
  /** A click paints what is selected with the colour there. */
  | 'takeColor'
  /** Paints the points of an object below a round brush. */
  | 'paintBrush'
  /** Selects as well, and shows handles that line up what is selected. */
  | 'align';

/** What the painting brush does. */
export interface PaintBrush {
  /** Null takes paint off. */
  color: Color | null;
  /** How much it covers in its middle, up to 1 for all of what is below. */
  strength: number;
}

/**
 * Along which axes the tools work, and what stays in place: the middle of everything, its base
 * (for a single object its origin), or for each object its own origin.
 */
export interface ToolFrames {
  move: { axes: Axes };
  rotate: { around: 'middle' | 'origins'; axes: Axes };
  resize: { around: 'base' | 'middle' | 'origins'; axes: Axes };
}

/** CSS pixels from the top left corner of the 3D view. */
export interface ScreenPoint {
  x: number;
  y: number;
}
export interface ScreenBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** What the tools of `AreaTool` show. */
export type SelectionArea =
  /** Closed from the last point to the first. */
  | { kind: 'outline'; points: readonly ScreenPoint[] }
  /** Also there before it is pressed. `size` is in CSS pixels across. */
  | { kind: 'brush'; center: ScreenPoint; size: number; pressed: boolean };

/** What a dragging tool is doing right now, for the label beside the pointer. */
export type DragInfo = ScreenPoint & {
  /** The number as it is being typed, also with a unit; the values below already follow it. */
  typed: string | null;
  /** Where the corner, edge or face is at which it docks; null while it does not. */
  dock: ScreenPoint | null;
  /** How far a soft selection reaches, in metres; null without one. */
  reach: number | null;
} & (
    | {
        kind: 'move';
        axis: 0 | 1 | 2 | null;
        offset: [number, number, number];
        /** The same way along the axes of the object, if those are what the user has chosen. */
        own?: [number, number, number];
      }
    /** Radians, counter-clockwise when the axis points at the viewer. */
    | { kind: 'rotate'; axis: 0 | 1 | 2; angle: number }
    /** `size` is the new real size, known for a single object only. */
    | {
        kind: 'resize';
        axis: 0 | 1 | 2 | null;
        factor: number;
        size: [number, number, number] | null;
      }
    /** In metres; negative goes inwards. */
    | { kind: 'extrude'; distance: number }
    /** Width of the frame, in metres. */
    | { kind: 'inset'; thickness: number }
    /** From the old edge to the rim of the rounding, in metres. */
    | { kind: 'bevel'; width: number }
    /** From -1 to 1: how much of the way to the next line, on one side or the other. */
    | { kind: 'slide'; amount: number }
    | { kind: 'cutLoop'; cuts: number; slide: number }
    /** A line from `from` to the pointer; `steepness` is 0 for a level one, in radians. */
    | { kind: 'bisect'; from: ScreenPoint; steepness: number; onlyFaces: boolean }
    /** A point on its way to another one, which is what it docks at. */
    | { kind: 'weld' }
    /** `degrees`: how far it is turned on that surface, counter-clockwise when looking at it. */
    | { kind: 'place'; on: 'ground' | 'face'; isCentered: boolean; degrees: number }
  );

/** Round values, or a place on another thing. */
export type SnapTarget = 'grid' | SnapTo;

/** The line of the measuring tool. */
export interface Measurement {
  from: ScreenPoint;
  to: ScreenPoint;
  /** From one end to the other, in metres. */
  offset: [number, number, number];
}

/** Handles for lining objects up along one axis of the world. */
export interface AlignRow {
  axis: 0 | 1 | 2;
  /** Beside the lower end, the middle and the upper end of the box around them. */
  places: readonly [ScreenPoint, ScreenPoint, ScreenPoint];
}

export interface AlignHandles {
  /** What is lined up. */
  objects: readonly ObjectId[];
  /** The one of them that stays where it is; null: the box around all of them does. */
  anchor: ObjectId | null;
  /** Without those that cannot be told apart from where the viewer is. */
  rows: readonly AlignRow[];
  /** The middle of the upper side of the box; null behind the viewer. */
  top: ScreenPoint | null;
}

/**
 * The right button on the 3D view, for a menu around the pointer; not when it ends a drag.
 * `held` comes once it is held down for a moment and then with every movement. Each press ends
 * with either `released` or `cancelled`.
 */
export interface MenuPress {
  kind: 'held' | 'released' | 'cancelled';
  start: ScreenPoint;
  /** Where the pointer is now. */
  point: ScreenPoint;
}

/** The path of the knife while it is being drawn. Of every piece of a line both ends. */
export interface KnifeInfo {
  /** Empty before the first click. */
  places: ScreenPoint[];
  line: (readonly [ScreenPoint, ScreenPoint])[];
  /** What a click would add now; null while the pointer is not on the surface. */
  next: {
    at: ScreenPoint;
    line: (readonly [ScreenPoint, ScreenPoint])[];
    /** It has found a point or an edge. */
    snaps: boolean;
    /** It is the first place again: the click closes the path and cuts. */
    closes: boolean;
    /** Why there is no way to it; the line is only a straight one then. */
    problem: CoreError | null;
  } | null;
}

/** What a drawn line becomes: something with straight walls, or something turned like a vase. */
export type SketchBody = 'thick' | 'turned';

type ScreenLine = readonly [ScreenPoint, ScreenPoint];

/** A line that is being drawn on a flat sheet in the scene, to become a body. */
export interface SketchInfo {
  body: SketchBody;
  /** All of it so far, from place to place. */
  line: readonly ScreenPoint[];
  /** Its end follows the pointer right now, with the button held. */
  byHand: boolean;
  /** Those of its places that were clicked. */
  corners: readonly ScreenPoint[];
  /** Where the next click goes; null while the pointer is over nothing to draw on. */
  next: {
    at: ScreenPoint;
    /** The click finishes the line. */
    closes: boolean;
    /** It has found a corner, the axis or the grid. */
    snaps: boolean;
    /** From the last place, in metres; null before the first one. */
    length: number | null;
    /** From earlier places that it is level with, or straight above or below. */
    guides: readonly ScreenLine[];
  } | null;
  /** The length as it is being typed, also with a unit; `next` already follows it. */
  typed: string | null;
  /** A small square that lies around the pointer as the sheet does; empty after the first place. */
  patch: readonly ScreenPoint[];
  /** Around which a line is turned, from the ground upwards; null for all others. */
  axis: ScreenLine | null;
  floor: ScreenLine | null;
  /** The other half of what is turned. */
  mirrored: readonly ScreenPoint[];
}

export interface ViewportOptions {
  /** Must be sized by CSS (e.g. `width: 100%; height: 100%`), never by its own pixel buffer. */
  canvas: HTMLCanvasElement;
  session: CoreSession;
  navigation: Navigation;
  /** CSS pixels at the right edge that controls cover; "show all" keeps the model out of there. */
  coveredWidth?: number;
  /**
   * The user tried to drag something that the core refuses, or a picture in the scene is damaged,
   * and should be told why.
   */
  onProblem?(error: CoreError): void;
  /** The wheel has changed how far a soft selection reaches, in metres. */
  onReach?(radius: number): void;
  /** The wheel has changed how wide the brush is, in whole CSS pixels. */
  onBrushSize?(size: number): void;
  /** Somebody paints an object whose points are too far apart for it to look right. */
  onFewPoints?(object: ObjectId): void;
  /**
   * Why nothing has happened. A click with the knife or with the pencil has met nothing to draw
   * on; a drawing that was begun is seen from its edge; or the user wants to turn the view, which
   * stands still while the path of a cut is open.
   */
  onHint?(hint: 'knifeMissed' | 'sketchMissed' | 'sketchEdgeOn' | 'viewHeld'): void;
  /** The knife or the pencil is out of the hand: after Esc, or because the shape is drawn. */
  onToolLeft?(): void;
  /** Why there is no picture, and null when there is one again. */
  onLoss?(loss: Loss | null): void;
  /** While objects are lined up, a selected one was clicked. */
  onAnchor?(object: ObjectId): void;
}

/** The graphics card is gone, or it has no memory for the model. */
export type Loss = 'gone' | 'tooLarge';

export interface Viewport {
  /** Drag deltas in CSS pixels; used by the on-screen navigation buttons. */
  orbitBy(dx: number, dy: number): void;
  panBy(dx: number, dy: number): void;
  /** Positive moves closer. */
  zoomBy(pixels: number): void;
  viewFrom(side: ViewSide): void;
  showAll(): void;
  /** Where `showAll` would take the view as it is turned now; null without anything to show. */
  whereAllIsSeen(): CameraState | null;
  /** Like `showAll` for what is selected only; without anything selected it does nothing. */
  showSelected(): void;
  /**
   * Shows everything if some of what is selected lies outside of the view or under its controls.
   * `room` is what is needed beside it, in CSS pixels.
   */
  bringIntoView(room?: number): void;
  /** CSS pixels at the left edge that something lies over, such as the lesson panel. */
  setCoveredLeft(pixels: number): void;
  /** Where a new reference picture of so many pixels faces the user, and how large it is there. */
  placeForPicture(pixels: readonly [number, number]): PicturePlace;
  setFlat(flat: boolean): void;
  setShading(shading: Shading): void;
  setExtras(extras: ViewExtras): void;
  /** Width and depth of what the user prints on, which then lies on the ground; null for none. */
  setPlate(sides: readonly [number, number] | null): void;
  setNavigation(navigation: Navigation): void;
  /** Shows the handles of a tool; null for selecting only. */
  setTool(tool: ViewTool | null): void;
  /**
   * Whether dragging gives round values, or docks at other things when something is moved or
   * pulled out. Ctrl does the opposite for as long as it is held.
   */
  setSnapping(snapping: boolean, target: SnapTarget): void;
  /** Null for what the tools do as long as there is nothing to choose. */
  setFrames(frames: ToolFrames | null): void;
  /** Moving, turning and resizing parts takes their surroundings along; null for exactly them. */
  setSoft(soft: Soft | null): void;
  /** How wide the brush is that selects or paints, in CSS pixels. */
  setBrushSize(size: number): void;
  setPaintBrush(paint: PaintBrush): void;
  /** What the pencil makes of a line. */
  setSketchBody(body: SketchBody): void;
  /** What a number means that is typed while an object is moved or resized: 0.01 for centimetres. */
  setTypedLength(metres: number): void;
  /** Re-reads colours from the CSS theme variables. */
  refreshTheme(): void;
  /** What a lesson points at; to be called again after every change of the document. */
  setHints(hints: Hints | null): void;
  /** Turns to what the hints are about. Once per step: after that the view is the user's again. */
  focusOnHint(hints: Hints): void;
  /** Lets places glow until others are given, or null. They do not follow the model. */
  setMarks(marks: Marks | null): void;
  /** Turns to these places as far as needed to see them. `objects` are those in which they lie. */
  focusOnMarks(marks: Marks, objects: readonly ObjectId[]): void;
  /** Same object until the camera changes; treat it as read-only. */
  getCamera(): CameraState;
  /** Jumps without animation. */
  setCamera(camera: CameraState): void;
  /** Called with the current camera immediately and on every change. */
  subscribeCamera(listener: (camera: CameraState) => void): () => void;
  /** The box that is being drawn to select objects; null when there is none. */
  subscribeSelectionBox(listener: (box: ScreenBox | null) => void): () => void;
  /** The outline that is being drawn, or the brush where the pointer is; null without one. */
  subscribeSelectionArea(listener: (area: SelectionArea | null) => void): () => void;
  /** Follows the camera; null when nothing is measured. */
  subscribeMeasurement(listener: (measurement: Measurement | null) => void): () => void;
  subscribeMenuPress(listener: (press: MenuPress) => void): () => void;
  /**
   * Selects what is there, unless it is selected already, and says whether anything is. Beside
   * everything the selection stays as it is.
   */
  takeAt(point: ScreenPoint): boolean;
  /** Where the pointer rests on the 3D view; null when it is somewhere else. */
  getPointer(): ScreenPoint | null;
  /** Called with what there is immediately; null while the knife is not in use. */
  subscribeKnife(listener: (knife: KnifeInfo | null) => void): () => void;
  /** Whether a path of the knife is open; the view does not turn then. */
  isCutOpen(): boolean;
  /** Whether any line is open, also that of the pencil. */
  isLineOpen(): boolean;
  /** Called with what there is immediately; null while the pencil is not in use. */
  subscribeSketch(listener: (sketch: SketchInfo | null) => void): () => void;
  /** Takes back the last place of a line that is being drawn; false without one. */
  stepBack(): boolean;
  /** Null when no object is being dragged. */
  subscribeDrag(listener: (drag: DragInfo | null) => void): () => void;
  /** Follows the camera; null while nothing can be lined up, or with another tool. */
  subscribeAlign(listener: (handles: AlignHandles | null) => void): () => void;
  /** With which object the others are lined up; null for the box around all of them. */
  setAnchor(anchor: ObjectId | null): void;
  /**
   * A new shape on its way into the scene, from a button outside of the 3D view: it stands where
   * the pointer is, also on a face, and is gone beside the 3D view. The places of this drag are
   * CSS pixels of the window. `stands`: whether there would be something if it ended now.
   */
  bring(shape: Shape): Drag & { stands(): boolean };
  /**
   * The same with paint: the object under the pointer shows it, or in the middle of editing the
   * face, and has it when the button is let go. `carryOut` does what is left then, if the surface
   * is not ready yet.
   */
  bringPaint(coat: Coat, carryOut: CarryOut): Drag & { stands(): boolean };
  /** What `bringPaint` would paint there, or null: CSS pixels of the window. */
  surfaceUnder(place: ScreenPoint): Surfaces | null;
  /** A small PNG of the model as it is seen now, without handles; null without a picture. */
  picture(): Promise<Uint8Array | null>;
  /**
   * A small PNG of these objects alone, from the usual side and on nothing; null if none of them
   * can be seen. The 3D view stays as it is.
   */
  portrait(objects: readonly ObjectId[]): Promise<Uint8Array | null>;
  /** A small PNG of a ball that is made of this material; null if it cannot be drawn. */
  sample(material: MaterialId): Promise<Uint8Array | null>;
  /** Resolves once every requested frame has been drawn and every picture in it was read. */
  whenIdle(): Promise<void>;
  dispose(): void;
}

/** Thrown by `createViewport` when the graphics card cannot run the 3D view. */
export class GpuUnavailableError extends Error {
  constructor(cause?: unknown) {
    super('WebGL2 is not available', { cause });
    this.name = 'GpuUnavailableError';
  }
}
