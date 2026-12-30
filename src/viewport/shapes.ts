import { BufferGeometry, GLBufferAttribute, type BufferAttribute } from 'three';

import type { CoreSession, MeshId, RenderPart, RenderRoom } from '../session';

/**
 * The shapes of the core on the graphics card. A large one takes a while to get there, so it comes
 * in parts, and the window can go on in between. Until everything has come, the old shape stays.
 *
 * Nothing is kept here a second time: each part goes from the memory of the core straight to the
 * graphics card. After a lost context everything has to be read again.
 */
export interface Shapes {
  /** The core has changed them. */
  change(ids: Iterable<MeshId>): void;
  /** Which of these are not here as the core has them now. */
  missing(ids: Iterable<MeshId>, wanted: Wanted): Set<MeshId>;
  /**
   * Brings them as they are now, or finishes the one that has been begun as it was then. False if
   * there is more to do at the time `until`, as of `performance.now()`. If only points have moved,
   * they are moved in what is drawn already; all other shapes wait for `settle`.
   */
  bring(session: CoreSession, ids: Set<MeshId>, wanted: Wanted, until: number): boolean;
  /** What has been brought takes the place of the old. The shapes that are not in `keep` go. */
  settle(keep: ReadonlySet<MeshId>): void;
  /** What has been begun but is not one of these, or has changed since then, is given up. */
  giveUpUnless(ids: ReadonlySet<MeshId>, wanted: Wanted): void;
  /** When a whole shape last needed room, as of `performance.now()`. */
  lastSent(): number;
  /** Whether something on any of them is painted by hand, or was. */
  hasPaint(): boolean;
  /** What is drawn. */
  get(id: MeshId): Shape | undefined;
  all(): Shape[];
  /** For when something has gone wrong: only what is certainly right stays. */
  dropDoubtful(): void;
  clear(): void;
}

/** What is needed besides the surfaces. */
export interface Wanted {
  /** Those around the faces, of all shapes. */
  lines: boolean;
  /** Shapes on which a picture lies. */
  textured: ReadonlySet<MeshId>;
}

export interface Shape {
  surface: BufferGeometry;
  /** Around the faces; null if nobody has asked for them. */
  lines: BufferGeometry | null;
}

interface OwnShape extends Shape {
  /** Somebody has asked where its corners are in a picture; perhaps it does not know. */
  withUvs: boolean;
  write(part: RenderPart): void;
  dispose(): void;
}

/** A shape that is on its way. */
interface Begun {
  session: CoreSession;
  id: MeshId;
  withLines: boolean;
  withUvs: boolean;
  /** Once the core knows how much room it needs. */
  shape: OwnShape | null;
}

type Buffers = 'createBuffer' | 'bindBuffer' | 'bufferData' | 'bufferSubData' | 'deleteBuffer';
type Arrays = 'bindVertexArray' | 'getParameter';
type Places = 'COPY_WRITE_BUFFER' | 'ELEMENT_ARRAY_BUFFER' | 'VERTEX_ARRAY_BINDING';
type Names = 'STATIC_DRAW' | 'FLOAT' | 'UNSIGNED_INT' | 'UNSIGNED_BYTE';
/** What this needs of WebGL. */
export type GraphicsMemory = Pick<WebGL2RenderingContext, Buffers | Arrays | Places | Names>;

export function createShapes(gl: GraphicsMemory): Shapes {
  const shown = new Map<MeshId, OwnShape>();
  /** Complete, but what is drawn does not know yet. */
  const brought = new Map<MeshId, OwnShape>();
  let begun: Begun | null = null;
  let lastSent = -Infinity;
  /** The newest that is here, even if only begun, is not what the core has. */
  const stale = new Set<MeshId>();

  function giveUp() {
    if (!begun) return;
    const { session, id, shape } = begun;
    begun = null;
    stale.add(id);
    shape?.dispose();
    try {
      session.leaveMesh();
    } catch {
      // A core that has crashed has nothing left to leave.
    }
  }

  const newest = (id: MeshId) => brought.get(id) ?? shown.get(id);

  /** Whether it has all that is wanted of it. */
  const isEnough = (known: OwnShape, id: MeshId, { lines, textured }: Wanted) =>
    (!lines || known.lines !== null) && (!textured.has(id) || known.withUvs);

  function begin(session: CoreSession, id: MeshId, wanted: Wanted) {
    const known = newest(id);
    const isKnown = known !== undefined && isEnough(known, id, wanted);
    const [withLines, withUvs] = [wanted.lines, wanted.textured.has(id)];
    const isThere = session.withMeshDrawing(id, { isKnown, withLines, withUvs }, (part) => {
      known?.write(part);
    });
    if (!isThere) begun = { session, id, withLines, withUvs, shape: null };
    stale.delete(id);
  }

  function drop(all: Map<MeshId, OwnShape>, id: MeshId) {
    all.get(id)?.dispose();
    all.delete(id);
  }

  return {
    change(ids) {
      for (const id of ids) if (newest(id) || begun?.id === id) stale.add(id);
    },
    missing(ids, wanted) {
      const isHere = (id: MeshId) => {
        const known = newest(id);
        if (!known || stale.has(id) || begun?.id === id) return false;
        return isEnough(known, id, wanted);
      };
      return new Set([...ids].filter((id) => !isHere(id)));
    },
    bring(session, ids, wanted, until) {
      const isLate = () => performance.now() >= until;
      try {
        // The one that has been begun comes first.
        for (const id of begun ? [begun.id, ...ids] : ids) {
          if (!ids.has(id)) continue;
          if (!begun) begin(session, id, wanted);
          while (begun) {
            const now: Begun = begun;
            const hasMore = session.withMoreOfMesh({
              room(room) {
                lastSent = performance.now();
                now.shape = createShape(gl, room, now);
              },
              part(part) {
                now.shape?.write(part);
              },
            });
            if (!hasMore) {
              drop(brought, id);
              if (now.shape) brought.set(id, now.shape);
              begun = null;
            } else if (isLate()) return false;
          }
          ids.delete(id);
          if (ids.size > 0 && isLate()) return false;
        }
      } catch (error) {
        for (const id of ids) stale.add(id);
        giveUp();
        throw error;
      }
      return true;
    },
    settle(keep) {
      for (const [id, shape] of brought) {
        drop(shown, id);
        shown.set(id, shape);
      }
      brought.clear();
      for (const id of shown.keys()) if (!keep.has(id)) drop(shown, id);
      for (const id of stale) if (!keep.has(id)) stale.delete(id);
    },
    giveUpUnless(ids, { lines, textured }) {
      if (!begun) return;
      const { id, withLines, withUvs } = begun;
      const lacks = (lines && !withLines) || (textured.has(id) && !withUvs);
      if (!ids.has(id) || stale.has(id) || lacks) giveUp();
    },
    lastSent: () => lastSent,
    hasPaint: () => [...shown.values()].some(({ surface }) => surface.hasAttribute('coat')),
    get: (id) => shown.get(id),
    all: () => [...shown.values()],
    dropDoubtful() {
      for (const id of stale) {
        drop(brought, id);
        drop(shown, id);
      }
      stale.clear();
    },
    clear() {
      giveUp();
      for (const all of [brought, shown]) for (const id of all.keys()) drop(all, id);
      stale.clear();
    },
  };
}

/** Bytes of a number, whether it is a place or an index, and of what is painted at a vertex. */
const SIZE = 4;

/** Three.js draws with such a buffer as with one of its own, but its types do not say so. */
function attribute(buffer: WebGLBuffer, type: number, itemSize: number, count: number) {
  const own = new GLBufferAttribute(buffer, type, itemSize, SIZE, count);
  return own as unknown as BufferAttribute;
}

/** The shader gets four numbers from 0 to 1. */
function coatAttribute(gl: GraphicsMemory, buffer: WebGLBuffer, count: number) {
  const own = new GLBufferAttribute(buffer, gl.UNSIGNED_BYTE, 4, 1, count, true);
  return own as unknown as BufferAttribute;
}

function createShape(
  gl: GraphicsMemory,
  room: RenderRoom,
  { withLines, withUvs }: Pick<Begun, 'withLines' | 'withUvs'>,
): OwnShape {
  // Not where Three.js puts the buffers that it draws with: it remembers what is in place there.
  const place = gl.COPY_WRITE_BUFFER;
  const create = (count: number, firstPlace: number = place) => {
    const buffer = gl.createBuffer();
    gl.bindBuffer(firstPlace, buffer);
    gl.bufferData(firstPlace, SIZE * count, gl.STATIC_DRAW);
    return buffer;
  };
  // WebGL draws with indices only if theirs was the first place of the buffer. Each vertex array has
  // one of its own, and that of the one in use stays as it is.
  const createIndices = (count: number) => {
    const inUse = gl.getParameter(gl.VERTEX_ARRAY_BINDING) as WebGLVertexArrayObject | null;
    gl.bindVertexArray(null);
    const buffer = create(count, gl.ELEMENT_ARRAY_BUFFER);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, null);
    gl.bindVertexArray(inUse);
    return buffer;
  };
  const put = (
    buffer: WebGLBuffer | null,
    at: number,
    numbers: Float32Array | Uint32Array | Uint8Array,
    from: number,
    count: number,
  ) => {
    // To WebGL, a count of 0 means all of them.
    if (!buffer || count === 0) return;
    gl.bindBuffer(place, buffer);
    gl.bufferSubData(place, numbers.BYTES_PER_ELEMENT * at, numbers, from, count);
  };

  const { vertices, indices, lineEnds } = room;
  const slots = room.slots > 0 ? create(room.slots) : null;
  const uvs = room.uvs > 0 ? create(room.uvs) : null;
  const positions = create(3 * vertices);
  const normals = create(3 * vertices);
  const triangles = createIndices(indices);
  const pairs = withLines ? createIndices(lineEnds) : null;

  const position = attribute(positions, gl.FLOAT, 3, vertices);
  const surface = new BufferGeometry();
  surface.setAttribute('position', position);
  surface.setAttribute('normal', attribute(normals, gl.FLOAT, 3, vertices));
  if (slots) surface.setAttribute('slot', attribute(slots, gl.FLOAT, 1, vertices));
  if (uvs) surface.setAttribute('uv', attribute(uvs, gl.FLOAT, 2, vertices));
  surface.setIndex(attribute(triangles, gl.UNSIGNED_INT, 1, indices));
  let coats: WebGLBuffer | null = null;
  const makeRoomForPaint = () => {
    // All zeros, which is no paint.
    coats = create(vertices);
    surface.setAttribute('coat', coatAttribute(gl, coats, vertices));
  };
  if (room.coats > 0) makeRoomForPaint();
  const lines = pairs && new BufferGeometry();
  lines?.setAttribute('position', position);
  if (pairs) lines?.setIndex(attribute(pairs, gl.UNSIGNED_INT, 1, lineEnds));

  return {
    surface,
    lines,
    withUvs,
    write(part) {
      if (!coats && part.coats.length > 0) makeRoomForPaint();
      let [vertex, index, lineEnd] = [0, 0, 0];
      for (let run = 0; run < part.runs.length; run += 6) {
        const [atVertex = 0, newVertices = 0, atIndex = 0, newIndices = 0] =
          part.runs.subarray(run);
        const [atLineEnd = 0, newLineEnds = 0] = part.runs.subarray(run + 4);
        put(positions, 3 * atVertex, part.positions, 3 * vertex, 3 * newVertices);
        put(normals, 3 * atVertex, part.normals, 3 * vertex, 3 * newVertices);
        if (part.slots.length > 0) put(slots, atVertex, part.slots, vertex, newVertices);
        if (part.uvs.length > 0) put(uvs, 2 * atVertex, part.uvs, 2 * vertex, 2 * newVertices);
        if (part.coats.length > 0)
          put(coats, 4 * atVertex, part.coats, 4 * vertex, 4 * newVertices);
        put(triangles, atIndex, part.indices, index, newIndices);
        put(pairs, atLineEnd, part.lines, lineEnd, newLineEnds);
        vertex += newVertices;
        index += newIndices;
        lineEnd += newLineEnds;
      }
    },
    dispose() {
      surface.dispose();
      lines?.dispose();
      // Three.js knows only those with which it has drawn.
      const all = [positions, normals, slots, uvs, coats, triangles, pairs];
      for (const buffer of all) gl.deleteBuffer(buffer);
    },
  };
}
