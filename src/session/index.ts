import init, { fileFormats, Session } from '../../crates/core-wasm/pkg/polyfinch_core.js';
import {
  CoreError,
  type Change,
  type Command,
  type CoreSession,
  type EditBuffers,
  type EditInfo,
  type FaceDirections,
  type FormatInfo,
  type HistoryInfo,
  type ImageInfo,
  type ObjectInfo,
  type Recovery,
  type RenderBuffers,
  type SceneCounts,
  type SessionEvent,
  type SoftArea,
} from './types';

export * from './types';

/**
 * The generated types have `loadTestGrid` only after a build with the `devtools` feature.
 * Adding it here as optional lets this file compile against both builds.
 */
type WasmSession = Session & { loadTestGrid?(segments: number): string };

type ErrorReport = Pick<CoreError, 'code' | 'messageKey' | 'params'>;

/** Loads the core (once per page) and opens a new document with the starting cube. */
export async function createSession(): Promise<CoreSession> {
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
  let listed: { revision: number; objects: readonly ObjectInfo[] } | undefined;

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
  }
  const mustAnnounce = (json: string) => announce(json) as Change;
  const send = (method: 'execute' | 'preview' | 'adjustLast', command: Command) =>
    mustAnnounce(callCore(() => core[method](JSON.stringify(command))));

  /** The return type is what the Rust method promises in its comment. */
  const ask = <T>(call: () => string) => JSON.parse(callCore(call)) as T;

  const session: CoreSession = {
    get revision() {
      return revision;
    },
    objects() {
      if (listed?.revision !== revision) {
        listed = { revision, objects: ask<ObjectInfo[]>(() => core.objects()) };
      }
      return listed.objects;
    },
    groups: () => ask(() => core.groups()),
    history: () => ask<HistoryInfo>(() => core.history()),
    counts: () => (counted ??= ask<SceneCounts>(() => core.counts())),
    rayQuery: (ray) => ask(() => core.rayQuery(JSON.stringify(ray))),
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
    bevelRoom: () => ask(() => core.bevelRoom()),
    pointRails: (near) => ask(() => core.pointRails(JSON.stringify(near))),
    snapQuery: (ray, to, reach, sight, rest) =>
      ask(() =>
        core.snapQuery(
          ...([JSON.stringify(ray), JSON.stringify(to)] as const),
          ...([reach, JSON.stringify(sight), JSON.stringify(rest)] as const),
        ),
      ),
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
    offsetForCopies: (objects) => ask(() => core.offsetForCopies(JSON.stringify(objects))),
    execute: (command) => send('execute', command),
    preview: (command) => send('preview', command),
    commit: () => mustAnnounce(callCore(() => core.commit())),
    cancel: () => mustAnnounce(callCore(() => core.cancel())),
    adjustLast: (command) => send('adjustLast', command),
    undo: () => announce(callCore(() => core.undo())) !== null,
    redo: () => announce(callCore(() => core.redo())) !== null,
    walk: (steps) => announce(callCore(() => core.walk(steps))) !== null,
    steps: () => ask(() => core.steps()),
    repeatLast: () => mustAnnounce(callCore(() => core.repeatLast())),
    copy: (objects) => {
      callCore(() => {
        core.copy(JSON.stringify(objects));
      });
    },
    paste: () => announce(callCore(() => core.paste())),
    save: (thumbnail) => callCore(() => core.save(thumbnail)),
    saveCopy: (thumbnail) => callCore(() => core.saveCopy(thumbnail)),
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
    open: (file) => mustAnnounce(callCore(() => core.open(file))),
    takeJournal: () => callCore(() => core.takeJournal()),
    recover(file, journal) {
      const recovery = ask<Recovery>(() => core.recover(file ?? undefined, journal));
      tell(recovery.change);
      return recovery;
    },
    thumbnailOf: (file) => callCore(() => Session.thumbnailOf(file)) ?? null,
    formats: () => ask<FormatInfo[]>(fileFormats),
    importFile(file, options) {
      type Result = ReturnType<CoreSession['importFile']>;
      const result = ask<Result>(() => core.importFile(file, JSON.stringify(options)));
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
    addImage: (file, image) =>
      mustAnnounce(callCore(() => core.addImage(file, JSON.stringify(image)))),
    images: () => ask<ImageInfo[]>(() => core.images()),
    imageBytes: (id) => callCore(() => core.imageBytes(id)) as Uint8Array<ArrayBuffer>,
    exportFile: (options) => callCore(() => core.exportFile(JSON.stringify(options))),
    exportMeasures: (objects) => ask(() => core.exportMeasures(JSON.stringify(objects))),
    withRenderBuffers(meshId, read) {
      callCore(() => core.prepareRender(meshId));
      // Outside `callCore`: an error of the reader is not an error of the core.
      return read(viewRenderBuffers(core, memory));
    },
    withEditBuffers(read) {
      const places = ask<EditPlaces>(() => core.prepareEdit());
      return read(viewEditBuffers(places, memory));
    },
    withSoftArea(soft, read) {
      const places = ask<SoftPlaces>(() => core.prepareSoft(JSON.stringify(soft)));
      return read(viewSoftArea(places, memory));
    },
    withFaceDirections(meshId, read) {
      const places = ask<DirectionPlaces>(() => core.prepareDirections(meshId));
      return read(viewFaceDirections(places, memory));
    },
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

/** Pointer and length of every array. */
type EditPlaces = Record<keyof EditBuffers, [number, number]>;
type SoftPlaces = Record<keyof SoftArea, [number, number]>;
type DirectionPlaces = Record<keyof FaceDirections, [number, number]>;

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
    markedTriangles: new Uint32Array(buffer, ...places.markedTriangles),
  };
}

function viewSoftArea(places: SoftPlaces, { buffer }: WebAssembly.Memory): SoftArea {
  return {
    weights: new Float32Array(buffer, ...places.weights),
    triangles: new Uint32Array(buffer, ...places.triangles),
  };
}

function viewFaceDirections(places: DirectionPlaces, memory: WebAssembly.Memory): FaceDirections {
  return {
    middles: new Float32Array(memory.buffer, ...places.middles),
    areas: new Float32Array(memory.buffer, ...places.areas),
  };
}

function callCore<T>(call: () => T): T {
  try {
    return call();
  } catch (thrown) {
    throw toCoreError(thrown, 'core.crashed');
  }
}

/** Anything but an error report means that the core did not load or that it panicked. */
function toCoreError(thrown: unknown, fallbackCode: string): CoreError {
  if (isErrorReport(thrown)) return new CoreError(thrown.code, thrown.messageKey, thrown.params);
  const error = new CoreError(fallbackCode, `error.${fallbackCode}`);
  error.cause = thrown;
  return error;
}

function isErrorReport(value: unknown): value is ErrorReport {
  return typeof value === 'object' && value !== null && 'code' in value && 'messageKey' in value;
}
