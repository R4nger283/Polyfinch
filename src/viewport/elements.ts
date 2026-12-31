/** Draws the points, edges and selected faces of the object that is being edited. */
import {
  BufferAttribute,
  BufferGeometry,
  Color,
  DoubleSide,
  Group,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  LineSegments,
  Mesh,
  Points,
  Scene,
  ShaderMaterial,
  Sphere,
  Vector2,
  type Object3D,
  type WebGLRenderer,
} from 'three';

import type {
  CoreSession,
  EditBuffers,
  EditInfo,
  EditUpdate,
  ObjectInfo,
  SoftArea,
} from '../session';
import type { ScreenSize } from './camera';
import type { Eye } from './gizmo';
import type { ViewportTheme } from './theme';
import { overwrite, uploadOnce } from './uploads';
import type { Vec3 } from './vectors';

export interface ElementOverlay {
  /**
   * What a soft selection takes along, shown from the next `sync` on. It stays the same while
   * something is being dragged, although the distances change.
   */
  setSoftArea(area: SoftArea | null): void;
  /** After every change of the document; `object` is the one being edited, if any. */
  sync(session: CoreSession, object: ObjectInfo | null, edited: EditInfo | null): void;
  /** Shows where something would happen: two places in the world for each piece of a line. */
  setGuide(line: readonly Vec3[]): void;
  /**
   * Call after the surfaces have been drawn: what they hide stays hidden, unless the user looks
   * `through` them. As a cage, the object stands around what its effects make of it.
   */
  draw(
    renderer: WebGLRenderer,
    eye: Eye,
    size: ScreenSize,
    pixelRatio: number,
    { through, isCage }: { through: boolean; isCage: boolean },
  ): void;
  setTheme(theme: ViewportTheme): void;
  clear(): void;
  dispose(): void;
}

// CSS pixels.
const LINE_WIDTH = 2.5;
/** So wide that both sides of it can be seen when the edge is selected. */
const SHARP_WIDTH = 5;
/** The same again, for an edge that is also sharp. */
const SEAM_WIDTH = 7.5;
const POINT_SIZE = 7;
const MARKED_POINT_SIZE = 10;
const FACE_OPACITY = 0.55;
const SOFT_OPACITY = 0.6;
/** Many layers may lie behind each other then. */
const FACE_OPACITY_THROUGH = 0.2;
/** With more of them, thin lines have to do: each thick one is a small surface of its own. */
const MOST_THICK_LINES = 200_000;
/** After everything else. */
const GUIDE_ORDER = 100;

/**
 * Everything here lies exactly on the surface, so it is drawn a little nearer to the eye: about
 * as many pixels as it is wide, or a face that slopes towards the viewer would cover half of it.
 */
export const NEARER = /* glsl */ `
  vec3 nearer(vec3 fromEye, float pixels) {
    vec3 sight = isOrthographic ? vec3(0.0, 0.0, -2.7 / projectionMatrix[1][1]) : fromEye;
    return fromEye - sight * 0.0014 * pixels;
  }
`;

const PLAIN_VERTEX = /* glsl */ `
  ${NEARER}
  void main() {
    vec3 fromEye = (modelViewMatrix * vec4(position, 1.0)).xyz;
    gl_Position = projectionMatrix * vec4(nearer(fromEye, 1.0), 1.0);
  }
`;

const PLAIN_FRAGMENT = /* glsl */ `
  uniform vec3 color;
  uniform float opacity;
  void main() {
    gl_FragColor = vec4(color, opacity);
  }
`;

/** Fades out like the effect of a soft selection. */
const SOFT_VERTEX = /* glsl */ `
  attribute float weight;
  varying float strength;
  ${NEARER}
  void main() {
    strength = weight;
    vec3 fromEye = (modelViewMatrix * vec4(position, 1.0)).xyz;
    gl_Position = projectionMatrix * vec4(nearer(fromEye, 0.5), 1.0);
  }
`;

const SOFT_FRAGMENT = /* glsl */ `
  uniform vec3 color;
  uniform float opacity;
  varying float strength;
  void main() {
    gl_FragColor = vec4(color, opacity * strength);
  }
`;

/** A rectangle for each line, because graphics cards draw real lines one pixel wide only. */
const THICK_VERTEX = /* glsl */ `
  attribute vec3 start;
  attribute vec3 end;
  uniform vec2 halfView;
  uniform float width;
  ${NEARER}

  void main() {
    vec3 a = (modelViewMatrix * vec4(start, 1.0)).xyz;
    vec3 b = (modelViewMatrix * vec4(end, 1.0)).xyz;
    if (!isOrthographic) {
      // Only what lies in front of the eye has a place on the screen.
      float front = -projectionMatrix[3][2] / (projectionMatrix[2][2] - 1.0);
      if (a.z > front && b.z < front) a = mix(a, b, (a.z - front) / (a.z - b.z));
      else if (b.z > front && a.z < front) b = mix(b, a, (b.z - front) / (b.z - a.z));
    }
    vec4 from = projectionMatrix * vec4(nearer(a, 1.5), 1.0);
    vec4 to = projectionMatrix * vec4(nearer(b, 1.5), 1.0);
    vec2 along = (to.xy / to.w - from.xy / from.w) * halfView;
    float size = length(along);
    along = size > 0.0 ? along / size : vec2(1.0, 0.0);
    vec2 across = vec2(-along.y, along.x);
    gl_Position = position.y < 0.5 ? from : to;
    // A little longer than the line, so that two of them meet without a notch.
    vec2 aside = across * position.x + along * (position.y - 0.5);
    gl_Position.xy += aside * width * 0.5 / halfView * gl_Position.w;
  }
`;

const POINT_VERTEX = /* glsl */ `
  attribute float marked;
  uniform float size;
  uniform float markedSize;
  varying float isMarked;
  ${NEARER}
  void main() {
    isMarked = marked;
    vec3 fromEye = (modelViewMatrix * vec4(position, 1.0)).xyz;
    // Selected points are nearer still, so that no neighbour covers them.
    gl_Position = projectionMatrix * vec4(nearer(fromEye, marked > 0.5 ? 7.0 : 5.0), 1.0);
    gl_PointSize = marked > 0.5 ? markedSize : size;
  }
`;

/** With an edge in a light colour: the points must be seen on the model and beside it. */
const POINT_FRAGMENT = /* glsl */ `
  uniform vec3 color;
  uniform vec3 rimColor;
  uniform vec3 markedColor;
  varying float isMarked;
  void main() {
    float away = length(gl_PointCoord - 0.5);
    if (away > 0.5) discard;
    vec3 inside = isMarked > 0.5 ? markedColor : color;
    gl_FragColor = vec4(away > 0.34 ? rimColor : inside, 1.0);
  }
`;

/** What is drawn, as far as it changes when points move. */
interface Shown {
  positions: BufferAttribute;
  /** The corners of the selected faces. */
  markedTriangles: BufferAttribute | null;
  /** With two points for each line. */
  lines: { geometry: InstancedBufferGeometry; edges: Uint32Array }[];
  mirror: { pane: BufferGeometry; rim: InstancedBufferGeometry } | null;
  /** As it was given. */
  softArea: SoftArea | null;
}

export function createElementOverlay(theme: ViewportTheme): ElementOverlay {
  const scene = new Scene();
  const place = new Group();
  scene.add(place);
  let geometries: BufferGeometry[] = [];
  let guide: Mesh<BufferGeometry, ShaderMaterial> | null = null;
  let softArea: SoftArea | null = null;
  let shown: Shown | null = null;

  const colors = {
    line: { value: theme.meshLine },
    cage: { value: theme.cage },
    rim: { value: theme.edge },
    marked: { value: theme.selection },
    open: { value: theme.backface },
    sharp: { value: theme.sharp },
    seam: { value: theme.seam },
    guide: { value: theme.highlight },
  };
  const halfView = { value: new Vector2(1, 1) };
  const width = { value: LINE_WIDTH };
  const sharpWidth = { value: SHARP_WIDTH };
  const seamWidth = { value: SEAM_WIDTH };
  const pointSize = { value: POINT_SIZE };
  const markedPointSize = { value: MARKED_POINT_SIZE };

  const plain = (color: { value: Color }, opacity: number) =>
    new ShaderMaterial({
      uniforms: { color, opacity: { value: opacity } },
      vertexShader: PLAIN_VERTEX,
      fragmentShader: PLAIN_FRAGMENT,
      side: DoubleSide,
    });
  const thick = (color: { value: Color }, opacity = 1, lineWidth = width) =>
    new ShaderMaterial({
      uniforms: { color, opacity: { value: opacity }, halfView, width: lineWidth },
      vertexShader: THICK_VERTEX,
      fragmentShader: PLAIN_FRAGMENT,
      side: DoubleSide,
    });
  const materials = {
    soft: new ShaderMaterial({
      uniforms: { color: colors.marked, opacity: { value: SOFT_OPACITY } },
      vertexShader: SOFT_VERTEX,
      fragmentShader: SOFT_FRAGMENT,
      side: DoubleSide,
    }),
    faces: plain(colors.marked, FACE_OPACITY),
    edges: plain(colors.line, 0.75),
    cage: plain(colors.cage, 1),
    openEdges: thick(colors.open),
    thinOpenEdges: plain(colors.open, 1),
    seamEdges: thick(colors.seam, 1, seamWidth),
    thinSeamEdges: plain(colors.seam, 1),
    sharpEdges: thick(colors.sharp, 1, sharpWidth),
    thinSharpEdges: plain(colors.sharp, 1),
    markedEdges: thick(colors.marked),
    thinMarkedEdges: plain(colors.marked, 1),
    guide: thick(colors.guide),
    mirror: plain(colors.guide, 0.12),
    mirrorRim: thick(colors.guide, 0.6),
    points: new ShaderMaterial({
      uniforms: {
        ...{ color: colors.line, rimColor: colors.rim, markedColor: colors.marked },
        ...{ size: pointSize, markedSize: markedPointSize },
      },
      vertexShader: POINT_VERTEX,
      fragmentShader: POINT_FRAGMENT,
    }),
  };
  for (const material of Object.values(materials)) {
    // In the order in which they are added, and none of them hides another one.
    Object.assign(material, { transparent: true, depthWrite: false });
  }

  function clear() {
    place.clear();
    geometries.forEach((geometry) => {
      geometry.dispose();
    });
    geometries = [];
    shown = null;
  }

  function dropGuide() {
    if (!guide) return;
    scene.remove(guide);
    guide.geometry.dispose();
    guide = null;
  }

  function add(shape: Object3D) {
    shape.renderOrder = place.children.length;
    shape.frustumCulled = false;
    place.add(shape);
  }

  function keep<T extends BufferGeometry>(geometry: T): T {
    geometry.boundingSphere = anySphere();
    geometries.push(geometry);
    return geometry;
  }

  function build(object: ObjectInfo, edited: EditInfo | null, buffers: EditBuffers) {
    clear();
    const positions = uploadOnce(buffers.points.slice(), 3);
    const next: Shown = { positions, softArea, lines: [], mirror: null, markedTriangles: null };
    const indexed = (indices: Uint32Array) => {
      const geometry = new BufferGeometry();
      geometry.setAttribute('position', positions);
      geometry.setIndex(uploadOnce(indices.slice(), 1));
      return keep(geometry);
    };
    const lines = (edges: Uint32Array, wide: ShaderMaterial, thin: ShaderMaterial) => {
      if (edges.length === 0) return;
      if (edges.length > 2 * MOST_THICK_LINES) {
        add(new LineSegments(indexed(edges), thin));
        return;
      }
      const geometry = keep(thickLines(buffers.points, edges));
      next.lines.push({ geometry, edges: edges.slice() });
      add(new Mesh(geometry, wide));
    };

    if (edited?.mirror) {
      const { points, outline } = mirrorFrame(object);
      const pane = keep(new BufferGeometry());
      pane.setAttribute('position', new BufferAttribute(points, 3));
      pane.setIndex([0, 1, 2, 0, 2, 3]);
      add(new Mesh(pane, materials.mirror));
      const rim = keep(thickLines(points, outline));
      add(new Mesh(rim, materials.mirrorRim));
      next.mirror = { pane, rim };
    }
    if (softArea && softArea.triangles.length > 0 && softArea.weights.length === positions.count) {
      const geometry = indexed(softArea.triangles);
      geometry.setAttribute('weight', uploadOnce(softArea.weights.slice(), 1));
      add(new Mesh(geometry, materials.soft));
    }
    if (buffers.markedTriangles.length > 0) {
      const geometry = indexed(buffers.markedTriangles);
      next.markedTriangles = geometry.index;
      add(new Mesh(geometry, materials.faces));
    }
    const all = indexed(buffers.edges);
    for (const name of ['edges', 'cage'] as const) {
      const shape = new LineSegments(all, materials[name]);
      shape.name = name;
      add(shape);
    }
    lines(buffers.openEdges, materials.openEdges, materials.thinOpenEdges);
    lines(buffers.seamEdges, materials.seamEdges, materials.thinSeamEdges);
    lines(buffers.sharpEdges, materials.sharpEdges, materials.thinSharpEdges);
    lines(buffers.markedEdges, materials.markedEdges, materials.thinMarkedEdges);
    if (edited?.kind === 'points') {
      const geometry = new BufferGeometry();
      geometry.setAttribute('position', positions);
      geometry.setAttribute('marked', uploadOnce(buffers.markedPoints.slice(), 1));
      add(new Points(keep(geometry), materials.points));
    }
    shown = next;
  }

  function movePoints(object: ObjectInfo, { runs, points, markedTriangles }: EditUpdate) {
    if (!shown) return;
    for (let run = 0; run < runs.length; run += 2) {
      const [first = 0, count = 0] = runs.subarray(run);
      overwrite(shown.positions, 3 * first, points.subarray(3 * first, 3 * (first + count)));
    }
    if (shown.markedTriangles) overwrite(shown.markedTriangles, 0, markedTriangles);
    for (const { geometry, edges } of shown.lines) moveLines(geometry, points, edges);
    if (shown.mirror) {
      const { pane, rim } = shown.mirror;
      const frame = mirrorFrame(object);
      const corners = pane.getAttribute('position') as BufferAttribute;
      corners.copyArray(frame.points).needsUpdate = true;
      moveLines(rim, frame.points, frame.outline);
    }
  }

  return {
    setSoftArea(area) {
      softArea = area;
    },
    sync(session, object, edited) {
      if (!object?.visible) {
        clear();
        return;
      }
      place.position.set(...object.transform.position);
      place.quaternion.set(...object.transform.rotation);
      place.scale.set(...object.transform.scale);
      const hasMirror = edited?.mirror ?? false;
      const isKnown =
        shown !== null && shown.softArea === softArea && hasMirror === (shown.mirror !== null);
      try {
        session.withEditDrawing(isKnown, {
          whole(buffers) {
            build(object, edited, buffers);
          },
          part(update) {
            movePoints(object, update);
          },
        });
      } catch (error) {
        clear();
        throw error;
      }
    },
    setGuide(line) {
      dropGuide();
      if (line.length === 0) return;
      const edges = Uint32Array.from(line, (_, index) => index);
      const geometry = thickLines(new Float32Array(line.flat()), edges);
      geometry.boundingSphere = anySphere();
      guide = new Mesh(geometry, materials.guide);
      guide.frustumCulled = false;
      guide.renderOrder = GUIDE_ORDER;
      scene.add(guide);
    },
    draw(renderer, eye, size, pixelRatio, { through, isCage }) {
      if (place.children.length === 0) return;
      halfView.value.set(size.width / 2, size.height / 2);
      pointSize.value = POINT_SIZE * pixelRatio;
      markedPointSize.value = MARKED_POINT_SIZE * pixelRatio;
      for (const material of Object.values(materials)) material.depthTest = !through;
      const { opacity } = materials.faces.uniforms;
      if (opacity) opacity.value = through ? FACE_OPACITY_THROUGH : FACE_OPACITY;
      for (const child of place.children) {
        // The wire frame and the X-ray view draw these lines themselves, in their own colour.
        if (child.name === 'edges') child.visible = !through && !isCage;
        if (child.name === 'cage') child.visible = !through && isCage;
      }
      eye.layers.set(0);
      renderer.autoClear = false;
      renderer.render(scene, eye);
      renderer.autoClear = true;
    },
    setTheme(next) {
      colors.line.value = next.meshLine;
      colors.cage.value = next.cage;
      colors.rim.value = next.edge;
      colors.marked.value = next.selection;
      colors.open.value = next.backface;
      colors.sharp.value = next.sharp;
      colors.seam.value = next.seam;
      colors.guide.value = next.highlight;
    },
    clear() {
      clear();
      dropGuide();
    },
    dispose() {
      clear();
      dropGuide();
      for (const material of Object.values(materials)) material.dispose();
    },
  };
}

/**
 * Three.js wants one but could not work it out: the arrays are gone after the upload. The order
 * of drawing is given and nothing here is left out, so any will do.
 */
const anySphere = () => new Sphere();

/** Where the object is mirrored: upright in its origin, a little larger than the object. */
export function mirrorFrame({ localMin, localMax }: Pick<ObjectInfo, 'localMin' | 'localMax'>): {
  points: Float32Array;
  outline: Uint32Array;
} {
  const [, bottomY, bottomZ] = localMin;
  const [, topY, topZ] = localMax;
  const rim = 0.15 * Math.max(topY - bottomY, topZ - bottomZ);
  const [near, far] = [bottomY - rim, topY + rim];
  const [low, high] = [bottomZ - rim, topZ + rim];
  return {
    points: new Float32Array([0, near, low, 0, far, low, 0, far, high, 0, near, high]),
    outline: new Uint32Array([0, 1, 1, 2, 2, 3, 3, 0]),
  };
}

function thickLines(points: Float32Array, edges: Uint32Array): InstancedBufferGeometry {
  const count = edges.length / 2;
  const geometry = new InstancedBufferGeometry();
  // x: which side of the line; y: which end.
  const corners = new Float32Array([-1, 0, 0, 1, 0, 0, 1, 1, 0, -1, 1, 0]);
  geometry.setAttribute('position', new BufferAttribute(corners, 3));
  geometry.setIndex([0, 1, 2, 0, 2, 3]);
  geometry.setAttribute('start', new InstancedBufferAttribute(new Float32Array(3 * count), 3));
  geometry.setAttribute('end', new InstancedBufferAttribute(new Float32Array(3 * count), 3));
  geometry.instanceCount = count;
  moveLines(geometry, points, edges);
  return geometry;
}

/** Puts the ends of lines where their points are now. */
function moveLines(geometry: InstancedBufferGeometry, points: Float32Array, edges: Uint32Array) {
  for (const [name, end] of [
    ['start', 0],
    ['end', 1],
  ] as const) {
    const attribute = geometry.getAttribute(name) as InstancedBufferAttribute;
    const known = attribute.array;
    let [first, last] = [known.length, -1];
    for (let place = 0; place < known.length; place += 3) {
      const from = 3 * (edges[(2 * place) / 3 + end] ?? 0);
      for (let axis = 0; axis < 3; axis += 1) {
        const value = points[from + axis] ?? 0;
        if (known[place + axis] === value) continue;
        known[place + axis] = value;
        first = Math.min(first, place);
        last = place + 3;
      }
    }
    if (last < 0) continue;
    attribute.addUpdateRange(first, last - first);
    attribute.needsUpdate = true;
  }
}
