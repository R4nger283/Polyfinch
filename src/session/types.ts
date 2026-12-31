/** Contract between the Rust core (through WASM) and everything that shows it. */
import type { JobControl, Jobs } from './jobs';
import type { Axes } from './generated/Axes';
import type { Change } from './generated/Change';
import type { Command } from './generated/Command';
import type { MapKind } from './generated/MapKind';
import type { Companion } from './generated/Companion';
import type { CutHit } from './generated/CutHit';
import type { EditInfo } from './generated/EditInfo';
import type { ElementHit } from './generated/ElementHit';
import type { ElementKind } from './generated/ElementKind';
import type { Elements } from './generated/Elements';
import type { ExportMeasures } from './generated/ExportMeasures';
import type { ExportOptions } from './generated/ExportOptions';
import type { Fineness } from './generated/Fineness';
import type { FlatInfo } from './generated/FlatInfo';
import type { Layout } from './generated/Layout';
import type { FormatInfo } from './generated/FormatInfo';
import type { GroupId } from './generated/GroupId';
import type { GroupInfo } from './generated/GroupInfo';
import type { HistoryInfo } from './generated/HistoryInfo';
import type { HistorySteps } from './generated/HistorySteps';
import type { ImageId } from './generated/ImageId';
import type { ImageInfo } from './generated/ImageInfo';
import type { ImportOptions } from './generated/ImportOptions';
import type { ImportWarning } from './generated/ImportWarning';
import type { KnifeHit } from './generated/KnifeHit';
import type { KnifePlace } from './generated/KnifePlace';
import type { MaterialId } from './generated/MaterialId';
import type { MaterialInfo } from './generated/MaterialInfo';
import type { MeshId } from './generated/MeshId';
import type { NewImage } from './generated/NewImage';
import type { ObjectId } from './generated/ObjectId';
import type { ObjectInfo } from './generated/ObjectInfo';
import type { Outline } from './generated/Outline';
import type { PaintHit } from './generated/PaintHit';
import type { PointRails } from './generated/PointRails';
import type { Ray } from './generated/Ray';
import type { RayHit } from './generated/RayHit';
import type { Recovery } from './generated/Recovery';
import type { Rest } from './generated/Rest';
import type { SceneCounts } from './generated/SceneCounts';
import type { ScreenArea } from './generated/ScreenArea';
import type { ScreenView } from './generated/ScreenView';
import type { Shape } from './generated/Shape';
import type { Side } from './generated/Side';
import type { Surface } from './generated/Surface';
import type { Text } from './generated/Text';
import type { Sight } from './generated/Sight';
import type { SlideRail } from './generated/SlideRail';
import type { SnapRest } from './generated/SnapRest';
import type { SnapTo } from './generated/SnapTo';
import type { Soft } from './generated/Soft';

// Generated from the Rust types by `cargo test -p polyfinch-core`; never write them by hand.
export type { Change, Command, HistoryInfo, MeshId, ObjectId, ObjectInfo, Ray, RayHit };
export type { GroupId, GroupInfo, HistorySteps, Recovery, Shape, Text };
export type { Companion, ExportMeasures, ExportOptions, FormatInfo, ImportOptions, ImportWarning };
export type { CutHit, EditInfo, ElementHit, ElementKind, Elements, Sight, SlideRail };
export type { Outline, PointRails };
export type { FlatInfo, Layout, MaterialId, MaterialInfo, PaintHit };
export type { FlatBox } from './generated/FlatBox';
export type { Color } from './generated/Color';
export type { LookChange } from './generated/LookChange';
export type { MaterialLook } from './generated/MaterialLook';
export type { MapKind } from './generated/MapKind';
export type { Pattern } from './generated/Pattern';
export type { Maps } from './generated/Maps';
export type { Texture } from './generated/Texture';
export type { TextureAdjustment } from './generated/TextureAdjustment';
export type { TextureChange } from './generated/TextureChange';
export type { Paint } from './generated/Paint';
export type { Palette } from './generated/Palette';
export type { PrintFinding } from './generated/PrintFinding';
export type { PrintFlaw } from './generated/PrintFlaw';
export type { PrintOptions } from './generated/PrintOptions';
export type { PrintPlace } from './generated/PrintPlace';
export type { PrintReport } from './generated/PrintReport';
export type { OutlineBody } from './generated/OutlineBody';
export type { ScreenArea, ScreenView };
export type { Axes, SnapRest, SnapTo, Soft };
export type { Footing } from './generated/Footing';
export type { Rest, Side, Surface };
export type { ImageId, ImageInfo, NewImage };
export type { Card } from './generated/Card';
export type { Facing } from './generated/Facing';
export type { AxisSide } from './generated/AxisSide';
export type { SceneCounts };
export type { Counts } from './generated/Counts';
export type { KnifeHit, KnifePlace };
export type { Falloff } from './generated/Falloff';
export type { ImageDepth } from './generated/ImageDepth';
export type { ImageLook } from './generated/ImageLook';
export type { SelectBy } from './generated/SelectBy';
export type { ElementTrait } from './generated/ElementTrait';
export type { SelectHow } from './generated/SelectHow';
export type { Unit } from './generated/Unit';
export type { UpAxis } from './generated/UpAxis';
export type { ChangeKind } from './generated/ChangeKind';
export type { Modifier } from './generated/Modifier';
export type { ModifierInfo } from './generated/ModifierInfo';
export type { ObjectName } from './generated/ObjectName';
export type { StackedModifier } from './generated/StackedModifier';
export type { Transform } from './generated/Transform';

/** An object or a group; they are numbered together, so an id never means both. */
export type SceneId = ObjectId;
/** In the world, in metres. */
type Place = [number, number, number];
/** Along the axes of the world, in metres. */
export interface Box {
  min: Place;
  max: Place;
}
export type CommandName = Command['name'];
/** The parameters of one command, e.g. `CommandParams<'object.move'>`. */
export type CommandParams<Name extends CommandName> = Extract<Command, { name: Name }>['params'];

/** Whole objects, or faces of the edited one; `null` means the selected ones. */
export type Surfaces = { objects: ObjectId[] } | { faces: number[] | null };

/**
 * A material that was kept for all projects. What is in it, with its pictures, stays on the side of
 * the core, where it takes room until `free` is called.
 */
export interface SavedMaterial {
  free(): void;
}

/** Paints with such a material, which gets this name; for `execute`, `preview` and `prepare`. */
export interface SavedPaint {
  saved: SavedMaterial;
  name: string;
  on: Surfaces;
}

/**
 * Views into WASM memory, in the mesh's own space. They are only valid inside the callback that
 * receives them: the next core call may grow the memory and detach them. Copy, never keep.
 */
export interface RenderBuffers {
  positions: Float32Array;
  normals: Float32Array;
  indices: Uint32Array;
  /** Face index of every triangle. */
  triangleFaces: Uint32Array;
}

/** How much the buffers for a mesh have to hold. */
export interface RenderRoom {
  vertices: number;
  indices: number;
  /** Two for each line around a face; none if nobody has asked for lines. */
  lineEnds: number;
  /** As many as vertices, or none if all faces have the first slot. */
  slots: number;
  /** Two for each vertex; none if nobody has asked for them or the mesh has none. */
  uvs: number;
  /** Four bytes for each vertex, or none if nothing is painted yet. */
  coats: number;
}

/**
 * Views like `RenderBuffers`: what to write into the buffers of a mesh. Which vertices it has is
 * only known to the core: faces share theirs where that looks right.
 */
export interface RenderPart {
  /**
   * Six numbers for each run: its first vertex and how many vertices it has, then the same of its
   * indices and of its line ends.
   */
  runs: Uint32Array;
  /** Three numbers for each vertex of all runs, one after the other; so are the others. */
  positions: Float32Array;
  normals: Float32Array;
  /** Three vertices for each triangle. */
  indices: Uint32Array;
  /** Two vertices for each line around a face. */
  lines: Uint32Array;
  /** For each vertex the place of its material in `ObjectInfo.materials`, if there is room for it. */
  slots: Float32Array;
  /** Two numbers for each vertex: where it is in a picture, in metres. */
  uvs: Float32Array;
  /**
   * What is painted there by hand, four numbers up to 255 for each vertex: red, green, blue and how
   * much it covers. May come without room: until then nothing was painted, and where nobody writes
   * nothing is.
   */
  coats: Uint8Array;
}

/** For the buffers of a mesh: first the room, once, and then all that belongs in there. */
export interface MeshReader {
  room(room: RenderRoom): void;
  part(part: RenderPart): void;
}

/** Views like `RenderBuffers`: the same for `EditBuffers`. */
export interface EditUpdate {
  /** Two numbers for each run of points that have moved: the first one, and how many. */
  runs: Uint32Array;
  /** All points, as they are now. */
  points: Float32Array;
  /** All of them, as many as before. */
  markedTriangles: Uint32Array;
}

export interface DrawingReaders<Whole, Part> {
  whole(buffers: Whole): void;
  /** Only what is different from the last time. */
  part(part: Part): void;
}

/** Views like `RenderBuffers`, for the object that is being edited. All indices count points. */
export interface EditBuffers {
  points: Float32Array;
  /** 1 for each selected point, otherwise 0. */
  markedPoints: Float32Array;
  /** Two for each edge. */
  edges: Uint32Array;
  markedEdges: Uint32Array;
  /** Edges at which the surface ends or splits. */
  openEdges: Uint32Array;
  /** Edges that are marked as sharp. */
  sharpEdges: Uint32Array;
  /** Edges that are marked as seams. */
  seamEdges: Uint32Array;
  /** Three for each triangle of the selected faces. */
  markedTriangles: Uint32Array;
}

/** Views like `RenderBuffers`: how far a soft selection reaches in the edited object. */
export interface SoftArea {
  /** For every point how much of a change it takes part in: 0 to 1. */
  weights: Float32Array;
  /** Three points each, without the faces that are selected themselves. */
  triangles: Uint32Array;
}

/** Views like `RenderBuffers`: three numbers for each face, in face order. */
export interface FaceDirections {
  middles: Float32Array;
  /** Where the front looks, as long as the face has square metres. */
  areas: Float32Array;
}

/**
 * Views like `RenderBuffers`: the surface of the edited object as lines in its picture, to the
 * right and upwards. Every place is two numbers.
 */
export interface FlatView {
  /** Around the pieces, two ends each. */
  outlines: Float32Array;
  /** Between the faces of a piece, in the same way. Empty if there are too many. */
  lines: Float32Array;
  /** Of the selected faces. */
  markedCorners: Float32Array;
  /** How many corners each of these faces has. */
  markedCounts: Uint32Array;
}

export interface SessionEvent extends Change {
  /** Increases with every event. */
  revision: number;
}

/** Methods throw `CoreError` when the core refuses; the document has then not changed. */
export interface CoreSession {
  readonly revision: number;
  /** The same list until the next change; nobody may write into it. */
  objects(): readonly ObjectInfo[];
  /**
   * Only groups in which there is something, sorted by id. This, `history`, `steps`, `images` and
   * `materials` give the same object until it changes; nobody may write into it.
   */
  groups(): readonly GroupInfo[];
  history(): HistoryInfo;
  /**
   * How much there is and how much of it is selected. The same object until something changes;
   * a drag counts only when it has ended.
   */
  counts(): SceneCounts;

  /** The nearest visible face that a line of sight meets. */
  rayQuery(ray: Ray): RayHit | null;
  /** What the first face there is painted with; null without a face, or for a picture. */
  paintQuery(ray: Ray): PaintHit | null;
  /** Whether an object has points enough to be painted with a brush, without its effects. */
  fineness(object: ObjectId): Fineness;
  /** The corners of a face that `rayQuery` has found, in world space. */
  faceCorners(object: ObjectId, face: number): [number, number, number][];
  /** Visible objects inside a box on the screen; the rays go through its corners, in order. */
  boxQuery(corners: readonly [Ray, Ray, Ray, Ray]): ObjectId[];
  /** These objects and everything visible that shares an outermost group with one of them. */
  withGroups(objects: readonly ObjectId[]): ObjectId[];
  /** Null while no object is being edited. The same object until the document changes. */
  editInfo(): EditInfo | null;
  /**
   * The point, edge or face of the edited object nearest to a line of sight. `reach` is how far
   * beside it a point or an edge may be: in metres in the flat view, otherwise for every metre
   * of distance from the eye.
   */
  elementQuery(ray: Ray, kind: ElementKind, reach: number, sight: Sight): ElementHit | null;
  /**
   * The line of edges or points that runs through the edge there, or the row of faces that
   * crosses it. For faces it is the edge nearest to the line of sight, however far away.
   */
  loopQuery(ray: Ray, kind: ElementKind, reach: number, sight: Sight): ElementHit | null;
  /** Where `mesh.cutLoop` would cut. */
  cutQuery(ray: Ray, reach: number, sight: Sight): CutHit | null;
  /**
   * Where `mesh.knife` would go through: a point within reach, the middle of an edge, a place on
   * an edge or one inside a face. `reach` as in `elementQuery`.
   */
  knifeQuery(ray: Ray, reach: number, sight: Sight): KnifeHit | null;
  /**
   * The line that `mesh.knife` would cut along a path, on both sides with mirror editing: two
   * places for each piece of it. Throws if there is no clear way from one place to the next.
   */
  knifeLine(path: readonly KnifePlace[], sight: Sight): Place[];
  /** How the selected line can slide, at its point nearest to a place; null if it cannot. */
  slideRail(near: readonly [number, number, number]): SlideRail | null;
  /** Whether the edited object, a closed body, shows its inner side. */
  isInsideOut(): boolean;
  /** The largest width that `mesh.bevel` can reach, in metres; null if it can round nothing. */
  bevelRoom(): number | null;
  /** Where the selected point nearest to a place can slide to by itself; null if it cannot. */
  pointRails(near: readonly [number, number, number]): PointRails | null;
  /**
   * Where the selection can dock: at the nearest corner or edge of everything else, or where the
   * line of sight meets a face or the ground. `reach` as in `elementQuery`. In the middle of a
   * drag this is about everything as it was before.
   */
  snapQuery(ray: Ray, to: SnapTo, reach: number, sight: Sight, rest: SnapRest): Place | null;
  /**
   * What there is to put these objects on, where a line of sight meets it first: a face of
   * another object, or the ground as seen from above. In the middle of a drag this and the next
   * two are about everything as it was before.
   */
  surfaceQuery(ray: Ray, objects: readonly ObjectId[]): Surface | null;
  /** How these objects stand: on the lowest side, or on one that touches something. */
  restOf(objects: readonly ObjectId[]): Rest;
  /**
   * How much room these objects take together, holes and partners aside. Looks at every point:
   * the boxes in `ObjectInfo` are quicker, but too large for what is turned.
   */
  roomOf(objects: readonly ObjectId[]): ObjectInfo['size'];
  /** The box with which `object.align` lines these objects up; null without two of them. */
  boxToAlign(objects: readonly ObjectId[], anchor: ObjectId | null): Box | null;
  /** The point of the selection nearest to a place: the one that docks. */
  snapSource(near: readonly [number, number, number]): Place | null;
  /** Points, whole edges and the middles of faces inside a box on the screen. */
  elementsInBox(corners: readonly [Ray, Ray, Ray, Ray], kind: ElementKind, sight: Sight): Elements;
  /** Like `boxQuery`, for a drawn outline or the way of a round brush, which finds no pictures. */
  objectsInArea(view: ScreenView, area: ScreenArea): ObjectId[];
  /**
   * Like `elementsInBox`. A brush also takes the edges that it touches and the face below it.
   * Quick when it is asked again with nothing but another area.
   */
  elementsInArea(view: ScreenView, area: ScreenArea, kind: ElementKind): Elements;
  /** A free place on the ground for a new shape, close to `near` (x, y). */
  placeFor(shape: Shape, near: readonly [number, number]): [number, number, number];
  placeForText(text: Text, near: readonly [number, number]): [number, number, number];
  /** Where to put the sheet of an outline: where it is, if there is room for its body. */
  placeForOutline(
    outline: Outline,
    position: readonly [number, number, number],
    degrees: readonly [number, number, number],
  ): [number, number, number];
  /** How far to move copies of these objects so that they stand beside everything else. */
  offsetForCopies(objects: readonly ObjectId[]): [number, number, number];

  /** Carries a command out as one undoable step. */
  execute(command: Command | SavedPaint): Change;
  /**
   * For dragging: shows what the command would do, always counted from the document before the
   * first preview. End with `commit` (one step) or `cancel` (no trace). Everything else that
   * changes the document is refused in between.
   */
  preview(command: Command | SavedPaint): Change;
  commit(): Change;
  cancel(): Change;
  /** Repeats the last step with other values; it stays one step. */
  adjustLast(command: Command): Change;
  /**
   * To be awaited before `execute` when a command may lay surfaces out flat, which takes seconds
   * for a large model: it is calculated beside the window, and the command then is quick. Changes
   * nothing by itself. The document should stay as it is until then, or all was for nothing. Null
   * when there is nothing to wait for.
   */
  prepare(command: Command | SavedPaint, control?: JobControl): Promise<void> | null;
  /** False when there was nothing to undo. */
  undo(): boolean;
  redo(): boolean;

  /** Work that would hold up the window. */
  readonly jobs: Jobs;
  /**
   * Whether an object may still show an older result of its effects, because the new one takes a
   * while. It comes by itself, with an event of the kind `results`. Commands do not have to wait.
   */
  isCalculating(): boolean;
  /** Called when a calculation begins and when all are done; answers with a way to stop. */
  watchCalculating(listener: () => void): () => void;
  /**
   * For when the graphics card has no memory for what is shown: the largest results of effects are
   * made anew with fewer faces, and the effects for which that is not enough do nothing and say why.
   * False if that would not help.
   */
  showLess(): boolean;

  /**
   * The bytes of the user's file; `thumbnail` is a PNG. They are not compressed yet, which is for
   * `jobs.tighten`. In this order a crash never loses anything: `save`, add `takeJournal` to the
   * journal, write the file, `markSaved`.
   */
  save(thumbnail?: Uint8Array): Uint8Array;
  /** Like `save`, for automatic copies: the document does not count as saved. */
  saveCopy(thumbnail?: Uint8Array): Uint8Array;
  /** The document for `jobs.convertFile`; leaves no trace. */
  snapshot(): Uint8Array;
  /** What the last `save` returned is on the disk now. */
  markSaved(): void;
  /** The document is in no file of the user, for example because it came from a copy. */
  markUnsaved(): void;
  /** Whether the user's file lacks something; selecting does not count. Cheap. */
  isModified(): boolean;
  /** Starts over with the document of a new user and forgets the history. */
  begin(): Change;
  /** The file of a new document for `open`: one cube with edges of so many metres. */
  startingFile(size: number): Uint8Array;
  /** Replaces the document and forgets the history. */
  open(file: Uint8Array): Change;
  /** Text for the end of the journal; empty when nothing has happened since the last call. */
  takeJournal(): string;
  /** Something was too large for the journal; `saveCopy` makes up for it. */
  needsCopy(): boolean;
  /** After a crash: the last saved file, or null without one, and what the journal adds to it. */
  recover(file: Uint8Array | null, journal: string): Recovery;
  /**
   * The file in which objects are kept as a shape for all projects, with a PNG that shows them.
   * Not compressed yet, like the bytes of `save`.
   */
  savedShape(objects: readonly ObjectId[], thumbnail?: Uint8Array): Uint8Array;
  /** The same for a material alone: the file has no objects, only what paints them. */
  savedMaterial(material: MaterialId, thumbnail?: Uint8Array): Uint8Array;
  /** The material in such a file, or the one that is used in any other `.polyfinch` file. */
  materialIn(file: Uint8Array): SavedMaterial;
  /**
   * Adds what is in such a file, or in any other `.polyfinch` file, as one thing with this name. It
   * stands on the ground, near this place (x, y).
   */
  addSaved(file: Uint8Array, name: string, near: readonly [number, number]): Change;
  /** The PNG inside a file, without opening it. */
  thumbnailOf(file: Uint8Array): Uint8Array | null;

  /** The kinds of files that other programs share, in the order in which to offer them. */
  formats(): FormatInfo[];
  /**
   * The files that this one names and that lie next to it, such as the materials of an OBJ. Their
   * texts go into `ImportOptions.companions`; without them the model comes without its colours.
   */
  companionsOf(file: Uint8Array, format: string): string[];
  /** Adds what `jobs.readFile` has found as one step and selects it. */
  addParcel(parcel: Uint8Array): { change: Change; warnings: ImportWarning[] };
  /** The largest picture file that `addImage` takes, in bytes. */
  largestImage(): number;
  /** Throws what `addImage` would throw about a file of so many bytes, before it is read. */
  checkImageBytes(count: number): void;
  /**
   * Width and height of a PNG or JPEG file in pixels, as it is meant to be seen; throws what
   * `addImage` would throw.
   */
  imageSize(file: Uint8Array): [width: number, height: number];
  /**
   * Throws when a picture is not all there. `addImage` takes it nevertheless, and what a browser
   * then shows is up to that.
   */
  checkImage(file: Uint8Array): void;
  /** Puts a reference picture into the scene as one step and selects it. */
  addImage(file: Uint8Array, image: NewImage): Change;
  /**
   * Puts a picture on something as one step. Large surfaces should be prepared before (`prepare`;
   * there the picture itself may be missing). With `map` it is not for the colours.
   */
  setTexture(file: Uint8Array, on: Surfaces, map?: MapKind): Change;
  /** Every picture that an object shows, once each. */
  images(): readonly ImageInfo[];
  /** Every material of the document, sorted by id. */
  materials(): readonly MaterialInfo[];
  /** A copy of the file, unchanged. */
  imageBytes(id: ImageId): Uint8Array<ArrayBuffer>;
  /** The real size of what would be exported; null means everything visible. */
  exportMeasures(objects: readonly ObjectId[] | null): ExportMeasures;
  /**
   * What has to lie next to the file that `jobs.convertFile` makes with these options, or null.
   * It must get the name that `ExportOptions.fileName` gives it, with `.mtl` behind.
   */
  exportCompanion(options: ExportOptions): Companion | null;
  /** Whether that has room in a printer; both are width, depth and height in metres. */
  fitsPlate(
    size: readonly [number, number, number],
    plate: readonly [number, number, number],
  ): boolean;

  /** Undoes `-steps` steps at once, or redoes `steps`; false when there was nothing to do. */
  walk(steps: number): boolean;
  /** The command names of every step that can be undone or redone. */
  steps(): HistorySteps;
  /** Does what the last step did once more, now with what is selected. */
  repeatLast(): Change;
  /** Remembers objects for `paste`, also after another document was opened. */
  copy(objects: readonly ObjectId[]): void;
  /** Null when nothing was copied yet. */
  paste(): Change | null;

  withRenderBuffers<T>(meshId: MeshId, read: (buffers: RenderBuffers) => T): T;
  /** Throws while no object is being edited. */
  withEditBuffers<T>(read: (buffers: EditBuffers) => T): T;
  /**
   * For the 3D view only, because the core remembers what it has read. With `isKnown` it still has
   * what it got for this mesh the last time: then it gets only what is different, if nothing but
   * points has moved since. False if it needs new buffers instead: what belongs in there comes from
   * `withMoreOfMesh`. If a reader throws, the view has to ask for everything the next time.
   */
  withMeshDrawing(
    meshId: MeshId,
    view: { isKnown: boolean; withLines: boolean; withUvs: boolean },
    read: (part: RenderPart) => void,
  ): boolean;
  /**
   * The next step for the new buffers, of the mesh as it was then; some have nothing to read yet.
   * False when there is no more: only after that the view knows the mesh. Each step takes a few
   * milliseconds at most.
   */
  withMoreOfMesh(read: MeshReader): boolean;
  /** Nobody needs the rest of that mesh any more. */
  leaveMesh(): void;
  /** The same for what is drawn on the object that is being edited. */
  withEditDrawing(isKnown: boolean, read: DrawingReaders<EditBuffers, EditUpdate>): void;
  withSoftArea<T>(soft: Soft, read: (area: SoftArea) => T): T;
  withFaceDirections<T>(meshId: MeshId, read: (directions: FaceDirections) => T): T;
  /** Throws while no object is being edited. */
  withFlatView<T>(read: (view: FlatView, info: FlatInfo) => T): T;
  /**
   * The faces of the piece of the edited object at a place in the picture; none if there is
   * nothing. Where pieces lie on each other it is the selected one, or with `next` the one that
   * comes after it.
   */
  pieceAt(place: readonly [number, number], next: boolean): number[];
  subscribe(listener: (event: SessionEvent) => void): () => void;
  /** Only in WASM built with the `devtools` feature: a flat grid for measuring large meshes. */
  loadTestGrid?(segments: number): void;
}

/** Thrown when the core reports a problem; `messageKey` is an i18n key. */
export class CoreError extends Error {
  constructor(
    readonly code: string,
    readonly messageKey: string,
    readonly params: Record<string, string | number> = {},
  ) {
    super(code);
    this.name = 'CoreError';
  }
}
