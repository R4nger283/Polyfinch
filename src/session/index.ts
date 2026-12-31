import init, {
  fileCompanions,
  fileFormats,
  type SavedMaterial as CoreMaterial,
  Session,
} from '../../crates/core-wasm/pkg/polyfinch_core.js';
import { createEffects } from './effects';
import { createJobs } from './jobs';
import { updated } from './listing';
import { giveBack } from './memory';
import type { ObjectUpdate } from './generated/ObjectUpdate';
import { callCore, toCoreError } from './problems';
import {
  type Change,
  type Command,
  type Companion,
  type CoreSession,
  type EditBuffers,
  type EditInfo,
  type EditUpdate,
  type FaceDirections,
  type FlatInfo,
  type FlatView,
  type FormatInfo,
  type HistoryInfo,
  type ImageInfo,
  type MaterialInfo,
  type ObjectInfo,
  type Recovery,
  type RenderBuffers,
  type RenderPart,
  type RenderRoom,
  type SavedPaint,
  type SceneCounts,
  type SessionEvent,
  type SoftArea,
} from './types';

export { JobCancelled, type JobControl, type Jobs } from './jobs';
export type { PrintCheck } from './printCheck';
export * from './types';

/**
 * The generated types have `loadTestGrid` only after a build with the `devtools` feature.
 * Adding it here as optional lets this file compile against both builds.
 */
type WasmSession = Session & { loadTestGrid?(segments: number): string };

/** Files name what belongs to them in their first lines; the rest may be hundreds of megabytes. */
const HEAD_BYTES = 1024 * 1024;

/** Loads the core (once per page) and opens a new document with the starting cube. */
export async function createSession(log?: (message: string) => void): Promise<CoreSession> {
  const { memory } = await init().catch((cause: unknown) => {
    throw toCoreError(cause, 'core.loadFailed');
  });
  const core: WasmSession = callCore(() => new Session());
  const listeners = new Set<(event: SessionEvent) => void>();
  let revision = 0;
  /** Asked for by the view and by several panels after every change, and not cheap. */
  let edited: { revision: number; info: EditInfo | null } | undefined;
  /**
   * Stays while something is being dragged. Counting looks at the whole geometry again, which
   * would more than double the time of every frame with a large mesh.
   */
  let counted: SceneCounts | undefined;
  let listed: { revision: number; objects: readonly ObjectInfo[] } = { revision: -1, objects: [] };

  /** Every way to change the document ends here, so no listener can miss one. */
  function announce(json: string): Change | null {
    const change = JSON.parse(json) as Change | null;
    if (change) tell(change);
    return change;
  }
  function tell(change: Change) {
    revision += 1;
    if (change.kind !== 'preview') counted = undefined;
    const event = { ...change, revision };
    listeners.forEach((listener) => listener(event));
    effects.look();
  }
  const jobs = createJobs(log);
  const effects = createEffects(core, jobs, announce, log);
  const mustAnnounce = (json: string) => announce(json) as Change;
  const send = (method: 'execute' | 'preview' | 'adjustLast', command: Command) =>
    mustAnnounce(callCore(() => core[method](JSON.stringify(command))));
  const paint = (method: 'executePaint' | 'previewPaint', it: SavedPaint) =>
    mustAnnounce(callCore(() => core[method](...paintParts(it))));

  /** The return type is what the Rust method promises in its comment. */
  const ask = <T>(call: () => string) => JSON.parse(callCore(call)) as T;
  /** Gives the same object as long as the answer is the same: what shows it can stay as it is. */
  const askAgain = <T>(call: () => string): (() => T) => {
    let known: { json: string; value: T } | undefined;
    return () => {
      const json = callCore(call);
      if (known?.json !== json) known = { json, value: JSON.parse(json) as T };
      return known.value;
    };
  };

  const session: CoreSession = {
    jobs,
    isCalculating: () => effects.isCalculating(),
    watchCalculating: (listener) => effects.watch(listener),
    showLess: () => announce(callCore(() => core.showLess())) !== null,
    get revision() {
      return revision;
    },
    objects() {
      if (listed.revision !== revision) {
        const update = ask<ObjectUpdate>(() => core.objectUpdate());
        listed = { revision, objects: updated(listed.objects, update) };
      }
      return listed.objects;
    },
    groups: askAgain(() => core.groups()),
    history: askAgain<HistoryInfo>(() => core.history()),
    counts: () => (counted ??= ask<SceneCounts>(() => core.counts())),
    rayQuery: (ray) => ask(() => core.rayQuery(JSON.stringify(ray))),
    paintQuery: (ray) => ask(() => core.paintQuery(JSON.stringify(ray))),
    fineness: (object) => ask(() => core.fineness(object)),
    faceCorners: (object, face) => ask(() => core.faceCorners(object, face)),
    boxQuery: (corners) => ask(() => core.boxQuery(JSON.stringify(corners))),
    withGroups: (objects) => ask(() => core.withGroups(JSON.stringify(objects))),
    editInfo() {
      if (edited?.revision !== revision) {
        edited = { revision, info: ask<EditInfo | null>(() => core.editInfo()) };
      }
      return edited.info;
    },
    elementQuery: (ray, kind, reach, sight) =>
      ask(() =>
        core.elementQuery(JSON.stringify(ray), JSON.stringify(kind), reach, JSON.stringify(sight)),
      ),
    loopQuery: (ray, kind, reach, sight) =>
      ask(() =>
        core.loopQuery(JSON.stringify(ray), JSON.stringify(kind), reach, JSON.stringify(sight)),
      ),
    cutQuery: (ray, reach, sight) =>
      ask(() => core.cutQuery(JSON.stringify(ray), reach, JSON.stringify(sight))),
    knifeQuery: (ray, reach, sight) =>
      ask(() => core.knifeQuery(JSON.stringify(ray), reach, JSON.stringify(sight))),
    knifeLine: (path, sight) =>
      ask(() => core.knifeLine(JSON.stringify(path), JSON.stringify(sight))),
    slideRail: (near) => ask(() => core.slideRail(JSON.stringify(near))),
    isInsideOut: () => callCore(() => core.isInsideOut()),
    bevelRoom: () => ask(() => core.bevelRoom()),
    pointRails: (near) => ask(() => core.pointRails(JSON.stringify(near))),
    snapQuery: (ray, to, reach, sight, rest) =>
      ask(() =>
        core.snapQuery(
          ...([JSON.stringify(ray), JSON.stringify(to)] as const),
          ...([reach, JSON.stringify(sight), JSON.stringify(rest)] as const),
        ),
      ),
    surfaceQuery: (ray, objects) =>
      ask(() => core.surfaceQuery(JSON.stringify(ray), JSON.stringify(objects))),
    restOf: (objects) => ask(() => core.restOf(JSON.stringify(objects))),
    roomOf: (objects) => ask(() => core.roomOf(JSON.stringify(objects))),
    boxToAlign: (objects, anchor) =>
      ask(() => core.boxToAlign(JSON.stringify(objects), JSON.stringify(anchor))),
    snapSource: (near) => ask(() => core.snapSource(JSON.stringify(near))),
    elementsInBox: (corners, kind, sight) =>
      ask(() =>
        core.elementsInBox(JSON.stringify(corners), JSON.stringify(kind), JSON.stringify(sight)),
      ),
    objectsInArea: (view, area) =>
      ask(() => core.objectsInArea(JSON.stringify(view), JSON.stringify(area))),
    elementsInArea: (view, area, kind) =>
      ask(() =>
        core.elementsInArea(JSON.stringify(view), JSON.stringify(area), JSON.stringify(kind)),
      ),
    placeFor: (shape, [x, y]) => ask(() => core.placeFor(JSON.stringify(shape), x, y)),
    placeForText: (text, [x, y]) => ask(() => core.placeForText(JSON.stringify(text), x, y)),
    placeForOutline: (outline, position, degrees) =>
      ask(() =>
        core.placeForOutline(
          ...([JSON.stringify(outline), JSON.stringify(position)] as const),
          JSON.stringify(degrees),
        ),
      ),
    offsetForCopies: (objects) => ask(() => core.offsetForCopies(JSON.stringify(objects))),
    execute: (command) =>
      'saved' in command ? paint('executePaint', command) : send('execute', command),
    preview: (command) =>
      'saved' in command ? paint('previewPaint', command) : send('preview', command),
    commit: () => mustAnnounce(callCore(() => core.commit())),
    cancel: () => mustAnnounce(callCore(() => core.cancel())),
    adjustLast: (command) => send('adjustLast', command),
    prepare(command, control) {
      const question = callCore(() =>
        'saved' in command
          ? core.preparePaint(...paintParts(command))
          : core.prepare(JSON.stringify(command)),
      );
      if (!question) return null;
      return jobs.makeAhead(question, control).then((answer) => {
        callCore(() => {
          core.takePrepared(answer);
        });
        giveBack(answer.buffer);
      });
    },
    undo: () => announce(callCore(() => core.undo())) !== null,
    redo: () => announce(callCore(() => core.redo())) !== null,
    walk: (steps) => announce(callCore(() => core.walk(steps))) !== null,
    steps: askAgain(() => core.steps()),
    repeatLast: () => mustAnnounce(callCore(() => core.repeatLast())),
    copy: (objects) => {
      callCore(() => {
        core.copy(JSON.stringify(objects));
      });
    },
    paste: () => announce(callCore(() => core.paste())),
    save: (thumbnail) => callCore(() => core.save(thumbnail)),
    saveCopy: (thumbnail) => callCore(() => core.saveCopy(thumbnail)),
    snapshot: () => callCore(() => core.snapshot()),
    markSaved: () => {
      callCore(() => {
        core.markSaved();
      });
    },
    markUnsaved: () => {
      callCore(() => {
        core.markUnsaved();
      });
    },
    isModified: () => callCore(() => core.isModified()),
    begin: () => mustAnnounce(callCore(() => core.beginNew())),
    startingFile: (size) => callCore(() => Session.startingFile(size)),
    open: (file) => mustAnnounce(callCore(() => core.open(file))),
    takeJournal: () => callCore(() => core.takeJournal()),
    needsCopy: () => callCore(() => core.needsCopy()),
    recover(file, journal) {
      const recovery = ask<Recovery>(() => core.recover(file ?? undefined, journal));
      tell(recovery.change);
      return recovery;
    },
    savedShape: (objects, thumbnail) =>
      callCore(() => core.savedShape(JSON.stringify(objects), thumbnail)),
    savedMaterial: (material, thumbnail) => callCore(() => core.savedMaterial(material, thumbnail)),
    materialIn: (file) => callCore(() => core.materialIn(file)),
    addSaved: (file, name, [x, y]) => mustAnnounce(callCore(() => core.addSaved(file, name, x, y))),
    thumbnailOf: (file) => callCore(() => Session.thumbnailOf(file)) ?? null,
    formats: () => ask<FormatInfo[]>(fileFormats),
    companionsOf: (file, format) =>
      ask<string[]>(() => fileCompanions(file.subarray(0, HEAD_BYTES), format)),
    addParcel(parcel) {
      type Result = ReturnType<CoreSession['addParcel']>;
      const result = ask<Result>(() => core.addParcel(parcel));
      tell(result.change);
      return result;
    },
    largestImage: () => Session.largestImage(),
    checkImageBytes: (count) => {
      callCore(() => {
        Session.checkImageBytes(count);
      });
    },
    imageSize: (file) => {
      const [width = 0, height = 0] = callCore(() => Session.imageSize(file));
      return [width, height];
    },
    checkImage: (file) => {
      callCore(() => {
        Session.checkImage(file);
      });
    },
    addImage: (file, image) =>
      mustAnnounce(callCore(() => core.addImage(file, JSON.stringify(image)))),
    setTexture: (file, on, map) => {
      const objects = 'objects' in on ? JSON.stringify(on.objects) : null;
      const faces = 'faces' in on && on.faces ? new Uint32Array(on.faces) : null;
      const kind = map ? JSON.stringify(map) : null;
      return mustAnnounce(callCore(() => core.setTexture(file, objects, faces, kind)));
    },
    images: askAgain<readonly ImageInfo[]>(() => core.images()),
    materials: askAgain<readonly MaterialInfo[]>(() => core.materials()),
    imageBytes: (id) => callCore(() => core.imageBytes(id)) as Uint8Array<ArrayBuffer>,
    exportMeasures: (objects) => ask(() => core.exportMeasures(JSON.stringify(objects))),
    exportCompanion: (options) =>
      ask<Companion | null>(() => core.exportCompanion(JSON.stringify(options))),
    fitsPlate: (size, plate) =>
      callCore(() => Session.fitsPlate(JSON.stringify(size), JSON.stringify(plate))),
    withRenderBuffers(meshId, read) {
      callCore(() => core.prepareRender(meshId));
      // Outside `callCore`: an error of the reader is not an error of the core.
      return read(viewRenderBuffers(core, memory));
    },
    withEditBuffers(read) {
      const places = ask<EditPlaces>(() => core.prepareEdit());
      return read(viewEditBuffers(places, memory));
    },
    withMeshDrawing(meshId, { isKnown, withLines, withUvs }, read) {
      const places = ask<RenderPartPlaces | null>(() =>
        core.prepareMeshDrawing(meshId, isKnown, withLines, withUvs),
      );
      if (places) read(viewRenderPart(places, memory));
      return places !== null;
    },
    withMoreOfMesh(read) {
      const more = ask<MoreOfMesh | null>(() => core.prepareMoreOfMesh());
      if (more === null) return false;
      if (more !== 'later') {
        if ('room' in more) read.room(more.room);
        else read.part(viewRenderPart(more.part, memory));
      }
      return true;
    },
    leaveMesh() {
      callCore(() => {
        core.leaveMesh();
      });
    },
    withEditDrawing(isKnown, read) {
      const drawing = ask<EditDrawing>(() => core.prepareEditDrawing(isKnown));
      if ('part' in drawing) read.part(viewEditUpdate(drawing.part, memory));
      else read.whole(viewEditBuffers(drawing.whole, memory));
    },
    withSoftArea(soft, read) {
      const places = ask<SoftPlaces>(() => core.prepareSoft(JSON.stringify(soft)));
      return read(viewSoftArea(places, memory));
    },
    withFaceDirections(meshId, read) {
      const places = ask<DirectionPlaces>(() => core.prepareDirections(meshId));
      return read(viewFaceDirections(places, memory));
    },
    withFlatView(read) {
      const { info, places } = ask<FlatDrawing>(() => core.prepareFlatView());
      return read(viewFlatView(places, memory), info);
    },
    pieceAt: ([x, y], next) => [...callCore(() => core.pieceAt(x, y, next))],
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };

  if ('loadTestGrid' in core) {
    const measurable = core as Required<WasmSession>;
    session.loadTestGrid = (segments) => {
      announce(callCore(() => measurable.loadTestGrid(segments)));
    };
  }
  return session;
}

/** `materialIn` is the only source of these, so it is one of the core's. */
const paintParts = ({ saved, name, on }: SavedPaint) =>
  [saved as CoreMaterial, name, JSON.stringify(on)] as const;

/** Pointer and length of every array. */
type EditPlaces = Record<keyof EditBuffers, [number, number]>;
type RenderPartPlaces = Record<keyof RenderPart, [number, number]>;
type MoreOfMesh = 'later' | { room: RenderRoom } | { part: RenderPartPlaces };
type EditDrawing = { whole: EditPlaces } | { part: Record<keyof EditUpdate, [number, number]> };
type SoftPlaces = Record<keyof SoftArea, [number, number]>;
type DirectionPlaces = Record<keyof FaceDirections, [number, number]>;
type FlatPlaces = Record<keyof FlatView, [number, number]>;
interface FlatDrawing {
  info: FlatInfo;
  places: FlatPlaces;
}

/**
 * The only places that create views into WASM memory. They must run after the last
 * call that can allocate and right before the reader: `memory.buffer` is replaced whenever the
 * memory grows, and every view on the old one becomes empty.
 */
function viewRenderBuffers(core: Session, memory: WebAssembly.Memory): RenderBuffers {
  const { buffer } = memory;
  return {
    positions: new Float32Array(buffer, core.positionsPtr, core.positionsLen),
    normals: new Float32Array(buffer, core.normalsPtr, core.normalsLen),
    indices: new Uint32Array(buffer, core.indicesPtr, core.indicesLen),
    triangleFaces: new Uint32Array(buffer, core.triangleFacesPtr, core.triangleFacesLen),
  };
}

function viewEditBuffers(places: EditPlaces, { buffer }: WebAssembly.Memory): EditBuffers {
  return {
    points: new Float32Array(buffer, ...places.points),
    markedPoints: new Float32Array(buffer, ...places.markedPoints),
    edges: new Uint32Array(buffer, ...places.edges),
    markedEdges: new Uint32Array(buffer, ...places.markedEdges),
    openEdges: new Uint32Array(buffer, ...places.openEdges),
    sharpEdges: new Uint32Array(buffer, ...places.sharpEdges),
    seamEdges: new Uint32Array(buffer, ...places.seamEdges),
    markedTriangles: new Uint32Array(buffer, ...places.markedTriangles),
  };
}

function viewRenderPart(places: RenderPartPlaces, { buffer }: WebAssembly.Memory): RenderPart {
  return {
    runs: new Uint32Array(buffer, ...places.runs),
    positions: new Float32Array(buffer, ...places.positions),
    normals: new Float32Array(buffer, ...places.normals),
    indices: new Uint32Array(buffer, ...places.indices),
    lines: new Uint32Array(buffer, ...places.lines),
    slots: new Float32Array(buffer, ...places.slots),
    uvs: new Float32Array(buffer, ...places.uvs),
    coats: new Uint8Array(buffer, ...places.coats),
  };
}

function viewEditUpdate(
  places: Record<keyof EditUpdate, [number, number]>,
  { buffer }: WebAssembly.Memory,
): EditUpdate {
  return {
    runs: new Uint32Array(buffer, ...places.runs),
    points: new Float32Array(buffer, ...places.points),
    markedTriangles: new Uint32Array(buffer, ...places.markedTriangles),
  };
}

function viewSoftArea(places: SoftPlaces, { buffer }: WebAssembly.Memory): SoftArea {
  return {
    weights: new Float32Array(buffer, ...places.weights),
    triangles: new Uint32Array(buffer, ...places.triangles),
  };
}

function viewFlatView(places: FlatPlaces, { buffer }: WebAssembly.Memory): FlatView {
  return {
    outlines: new Float32Array(buffer, ...places.outlines),
    lines: new Float32Array(buffer, ...places.lines),
    markedCorners: new Float32Array(buffer, ...places.markedCorners),
    markedCounts: new Uint32Array(buffer, ...places.markedCounts),
  };
}

function viewFaceDirections(places: DirectionPlaces, memory: WebAssembly.Memory): FaceDirections {
  return {
    middles: new Float32Array(memory.buffer, ...places.middles),
    areas: new Float32Array(memory.buffer, ...places.areas),
  };
}
