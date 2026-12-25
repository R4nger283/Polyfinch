/**
 * Draws what a lesson points at: a ghost of the goal, an arrow, a glowing face.
 *
 * Traps:
 * - The passes of the ghost must share one vertex shader: the last one shows only what has exactly
 *   the depth that the one before has written.
 * - `renderer.autoClear` must be on when the outline of the ghost is drawn, or its picture keeps
 *   what was in it.
 * - A face has another number after every change of the shape. Whoever calls `set` has to look it
 *   up again; an old number makes another face glow without any error.
 * - Whether a hint can be recognised is only seen in a picture. Look from the front, the back and
 *   the top: an arrow that points straight away from the eye has no direction on the screen.
 */
import {
  BufferAttribute,
  BufferGeometry,
  Color,
  DoubleSide,
  FrontSide,
  GreaterDepth,
  Group,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  Mesh,
  Scene,
  ShaderMaterial,
  Sphere,
  Vector2,
  type Material,
  type ShaderMaterialParameters,
  type WebGLRenderer,
} from 'three';

import type { CoreSession, MeshId, ObjectId, ObjectInfo } from '../session';
import type { ScreenSize } from './camera';
import type { Eye } from './gizmo';
import {
  arrowShape,
  dotShape,
  faceShape,
  ghostScale,
  hasArrived,
  isPulsing,
  placeArrow,
  plateShape,
  pulseAt,
  type ArrowPlace,
  type Hints,
} from './hintShapes';
import { SELECTED_LAYER } from './layers';
import { uploadOnce } from './uploads';
import { createSelectionOutline, type SelectionOutline } from './outline';
import type { ViewportTheme } from './theme';

export { focusBounds, type Hints } from './hintShapes';

export type HintTheme = ViewportTheme & { guide: Color };

export interface HintLayer {
  /** Takes effect with the next `sync`. Giving the same hints again costs nothing. */
  set(hints: Hints | null): void;
  /**
   * After `set`, after every change of the document and after `clear`. `changedMeshes` are those
   * whose buffers have to be read again.
   */
  sync(
    session: CoreSession,
    objects: readonly ObjectInfo[],
    changedMeshes: ReadonlySet<MeshId>,
  ): void;
  /**
   * After the surfaces and what lies on them, before the handles: it needs the depth of the
   * surfaces, and leaves its own there.
   */
  draw(renderer: WebGLRenderer, eye: Eye, size: ScreenSize, pixelRatio: number): void;
  setTheme(theme: HintTheme): void;
  /** Frees the graphics card, for example after a lost context; `sync` brings everything back. */
  clear(): void;
  dispose(): void;
}

const GHOST_OPACITY = 0.42;
/** Where the ghost is inside or behind something solid. */
const HIDDEN_GHOST_OPACITY = 0.2;
const FACE_OPACITY = 0.6;
// CSS pixels.
const LINE_WIDTH = 4;
const RIM = 2.5;
/** Slow enough that a laptop does not notice, fast enough for a pulse this slow. */
const FRAME_MS = 50;

/**
 * Where a ghost touches its object both have the same depth, and which one is in front would
 * change from pixel to pixel. A little further away the ghost always loses there.
 */
const GHOST_VERTEX = /* glsl */ `
  varying vec3 worldNormal;
  invariant gl_Position;
  void main() {
    mat3 turnAndStretch = mat3(modelMatrix);
    vec3 stretchSquared = vec3(
      dot(turnAndStretch[0], turnAndStretch[0]),
      dot(turnAndStretch[1], turnAndStretch[1]),
      dot(turnAndStretch[2], turnAndStretch[2])
    );
    worldNormal = turnAndStretch * (normal / stretchSquared);
    vec3 fromEye = (modelViewMatrix * vec4(position, 1.0)).xyz;
    vec3 sight = isOrthographic ? vec3(0.0, 0.0, -2.7 / projectionMatrix[1][1]) : fromEye;
    gl_Position = projectionMatrix * vec4(fromEye + sight * 0.0014, 1.0);
  }
`;

/** The light of the solid view, stronger: half transparent there is little left of it. */
const GHOST_FRAGMENT = /* glsl */ `
  uniform vec3 color;
  uniform float opacity;
  uniform float pulse;
  varying vec3 worldNormal;
  void main() {
    vec3 facing = normalize(worldNormal) * (gl_FrontFacing ? 1.0 : -1.0);
    float brightness = 0.8 + dot(facing, vec3(0.06, -0.16, 0.3)) * 1.6;
    gl_FragColor = vec4(color * brightness, opacity * mix(0.6, 1.0, pulse));
  }
`;

const FACE_VERTEX = /* glsl */ `
  void main() {
    vec3 fromEye = (modelViewMatrix * vec4(position, 1.0)).xyz;
    vec3 sight = isOrthographic ? vec3(0.0, 0.0, -2.7 / projectionMatrix[1][1]) : fromEye;
    gl_Position = projectionMatrix * vec4(fromEye - sight * 0.002, 1.0);
  }
`;

const PLAIN_FRAGMENT = /* glsl */ `
  uniform vec3 color;
  uniform float opacity;
  uniform float pulse;
  void main() {
    gl_FragColor = vec4(color, opacity * pulse);
  }
`;

/** The thick lines of `elements.ts`, without their depth: these are never hidden. */
const LINE_VERTEX = /* glsl */ `
  attribute vec3 start;
  attribute vec3 end;
  uniform vec2 halfView;
  uniform float width;
  void main() {
    vec3 a = (modelViewMatrix * vec4(start, 1.0)).xyz;
    vec3 b = (modelViewMatrix * vec4(end, 1.0)).xyz;
    if (!isOrthographic) {
      float front = -projectionMatrix[3][2] / (projectionMatrix[2][2] - 1.0);
      if (a.z > front && b.z < front) a = mix(a, b, (a.z - front) / (a.z - b.z));
      else if (b.z > front && a.z < front) b = mix(b, a, (b.z - front) / (b.z - a.z));
    }
    vec4 from = projectionMatrix * vec4(a, 1.0);
    vec4 to = projectionMatrix * vec4(b, 1.0);
    vec2 along = (to.xy / to.w - from.xy / from.w) * halfView;
    float size = length(along);
    along = size > 0.0 ? along / size : vec2(1.0, 0.0);
    vec2 across = vec2(-along.y, along.x);
    gl_Position = position.y < 0.5 ? from : to;
    vec2 aside = across * position.x + along * (position.y - 0.5);
    gl_Position.xy += aside * width * 0.5 / halfView * gl_Position.w;
  }
`;

/** Already in pixels of the screen; see `arrowShape` for the three numbers. */
const ARROW_VERTEX = /* glsl */ `
  uniform vec2 halfView;
  uniform vec2 tail;
  uniform vec2 along;
  uniform float size;
  uniform float roundness;
  void main() {
    float ahead = position.y * roundness + position.z * size;
    vec2 place = tail + along * ahead + vec2(along.y, -along.x) * position.x;
    gl_Position = vec4(place / halfView, 0.0, 1.0);
  }
`;

const sameHints = (a: Hints | null, b: Hints | null) => JSON.stringify(a) === JSON.stringify(b);
/** Not the places: the arrow follows an object that is being dragged, and must not flicker. */
const subjectOf = (hints: Hints | null) =>
  JSON.stringify([hints?.ghost?.object, hints?.arrow?.direction, hints?.pick]);

/**
 * The view draws on demand only, so the pulse has to ask for its frames with `requestDraw`. It
 * does so with a timer: between two of them the view counts as idle, and `whenIdle` can answer.
 * After a few beats, without any hint and when the system asks for reduced motion no timer runs.
 */
export function createHintLayer(
  theme: HintTheme,
  requestDraw: () => void,
  isCalm = () => matchMedia('(prefers-reduced-motion: reduce)').matches,
): HintLayer {
  let hints: Hints | null = null;
  let colors = theme;
  let appeared = 0;
  let isStill = false;
  let timer: ReturnType<typeof setTimeout> | null = null;

  const color = { value: theme.guide };
  const rimColor = { value: theme.background };
  const pulse = { value: 1 };
  const steady = { value: 1 };
  const halfView = { value: new Vector2(1, 1) };
  const tail = { value: new Vector2() };
  const along = { value: new Vector2(0, 1) };
  const length = { value: 0 };
  const roundness = { value: 1 };

  const materials: Material[] = [];
  function material(parameters: ShaderMaterialParameters): ShaderMaterial {
    const made = new ShaderMaterial({ transparent: true, depthWrite: false, ...parameters });
    materials.push(made);
    return made;
  }

  // --- Ghost: first what is hidden, then its depth, then only the nearest of its surfaces -------
  // Without its own depth a ring or a cup would show all of its layers on top of each other.

  const ghostScene = new Scene();
  const ghost = new Group();
  ghostScene.add(ghost);
  const ghostMaterial = (opacity: number, parameters: ShaderMaterialParameters = {}) =>
    material({
      uniforms: { color, pulse, opacity: { value: opacity } },
      vertexShader: GHOST_VERTEX,
      fragmentShader: GHOST_FRAGMENT,
      side: DoubleSide,
      ...parameters,
    });
  const ghostPasses = [
    ghostMaterial(HIDDEN_GHOST_OPACITY, { depthFunc: GreaterDepth, side: FrontSide }),
    ghostMaterial(0, { colorWrite: false, depthWrite: true }),
    ghostMaterial(GHOST_OPACITY),
  ].map((pass, order) => {
    const mesh = new Mesh(new BufferGeometry(), pass);
    mesh.renderOrder = order;
    mesh.frustumCulled = false;
    ghost.add(mesh);
    return mesh;
  });
  // The outline draws everything on this layer once: one of the three is enough.
  ghostPasses[0]?.layers.enable(SELECTED_LAYER);
  ghost.visible = false;
  let ghostShape: { mesh: MeshId; geometry: BufferGeometry } | null = null;
  /** As large as the picture, so it exists only while there is a ghost. */
  let ghostLine: SelectionOutline | null = null;

  function dropGhost() {
    ghost.visible = false;
    ghostShape?.geometry.dispose();
    ghostShape = null;
    ghostLine?.dispose();
    ghostLine = null;
  }

  function syncGhost(
    session: CoreSession,
    objects: readonly ObjectInfo[],
    changedMeshes: ReadonlySet<MeshId>,
  ) {
    const wanted = hints?.ghost;
    const object = objects.find(({ id }) => id === wanted?.object);
    if (!wanted || !object) {
      dropGhost();
      return;
    }
    ghost.visible = object.visible && !hasArrived(object, wanted);
    if (!ghost.visible) return;
    if (ghostShape?.mesh !== object.meshId || changedMeshes.has(object.meshId)) {
      ghostShape?.geometry.dispose();
      const geometry = ghostGeometry(session, object.meshId);
      ghostShape = { mesh: object.meshId, geometry };
      for (const pass of ghostPasses) pass.geometry = geometry;
    }
    ghost.position.set(...wanted.position);
    ghost.quaternion.set(...object.transform.rotation);
    ghost.scale.set(...ghostScale(object, wanted.size));
  }

  // --- Face -------------------------------------------------------------------------------------

  const faceScene = new Scene();
  const face = new Group();
  faceScene.add(face);
  const lineScene = new Scene();
  const lines = new Group();
  lineScene.add(lines);
  const faceFill = material({
    uniforms: { color, pulse, opacity: { value: FACE_OPACITY } },
    vertexShader: FACE_VERTEX,
    fragmentShader: PLAIN_FRAGMENT,
    side: DoubleSide,
  });
  const line = (ownColor: { value: Color }, width: number, ownPulse: { value: number }) =>
    material({
      uniforms: {
        ...{ color: ownColor, pulse: ownPulse, opacity: { value: 1 } },
        ...{ halfView, width: { value: width } },
      },
      vertexShader: LINE_VERTEX,
      fragmentShader: PLAIN_FRAGMENT,
      side: DoubleSide,
      depthTest: false,
    });
  const lineMaterials = [line(rimColor, LINE_WIDTH + 2, steady), line(color, LINE_WIDTH, steady)];
  let picked: { object: ObjectId; mesh: MeshId; face: number } | null = null;
  let faceGeometries: BufferGeometry[] = [];

  function dropFace() {
    face.clear();
    lines.clear();
    faceGeometries.forEach((geometry) => {
      geometry.dispose();
    });
    faceGeometries = [];
    picked = null;
  }

  function syncFace(
    session: CoreSession,
    objects: readonly ObjectInfo[],
    changedMeshes: ReadonlySet<MeshId>,
  ) {
    const wanted = hints?.pick;
    const object = objects.find(({ id }) => id === wanted?.object);
    if (!wanted || !object?.visible) {
      dropFace();
      return;
    }
    const { id, meshId, transform } = object;
    const isKnown = picked?.object === id && picked.mesh === meshId && picked.face === wanted.face;
    if (!isKnown || changedMeshes.has(meshId)) {
      dropFace();
      const shape = session.withRenderBuffers(meshId, (buffers) =>
        faceShape(buffers.positions, buffers.indices, buffers.triangleFaces, wanted.face),
      );
      if (!shape) return;
      picked = { object: id, mesh: meshId, face: wanted.face };
      const fill = plainGeometry(shape);
      const outline = loopGeometry(shape.points);
      faceGeometries = [fill, outline];
      face.add(whole(new Mesh(fill, faceFill), 0));
      lines.add(...lineMaterials.map((own, order) => whole(new Mesh(outline, own), order)));
    }
    for (const group of [face, lines]) {
      group.position.set(...transform.position);
      group.quaternion.set(...transform.rotation);
      group.scale.set(...transform.scale);
    }
  }

  // --- Arrow ------------------------------------------------------------------------------------

  const arrowScene = new Scene();
  const arrow = new Group();
  arrowScene.add(arrow);
  const flat = (ownColor: { value: Color }, ownRoundness: { value: number }) =>
    material({
      uniforms: {
        ...{ color: ownColor, pulse: steady, opacity: { value: 1 } },
        ...{ halfView, tail, along, size: length, roundness: ownRoundness },
      },
      vertexShader: ARROW_VERTEX,
      fragmentShader: PLAIN_FRAGMENT,
      side: DoubleSide,
      depthTest: false,
    });
  const plateMaterials = [flat(rimColor, roundness), flat(color, roundness)];
  const arrowMaterials = [flat(rimColor, steady), flat(color, steady)];
  const arrowGeometries: BufferGeometry[] = [];
  /** Twice the same: first its rim, then the shape itself. */
  const rimmed = (shapeWith: typeof arrowShape, own: ShaderMaterial[]) =>
    own.map((ownMaterial, order) => {
      const geometry = plainGeometry(shapeWith(order === 0 ? RIM : 0));
      arrowGeometries.push(geometry);
      const part = whole(new Mesh(geometry, ownMaterial), order);
      arrow.add(part);
      return part;
    });
  const plate = rimmed(plateShape, plateMaterials);
  const pointer = rimmed(arrowShape, arrowMaterials);
  const dot = rimmed(dotShape, plateMaterials);
  const arrowPlace: ArrowPlace = {
    ...{ x: 0, y: 0, alongX: 0, alongY: 1 },
    ...{ length: 0, roundness: 0, isTowards: true },
  };

  function followArrow(eye: Eye, size: ScreenSize): boolean {
    const wanted = hints?.arrow;
    if (!wanted) return false;
    // `render` would do this too late: the place on the screen is needed before.
    eye.updateMatrixWorld();
    if (!placeArrow(eye, size, wanted.from, wanted.direction, arrowPlace)) return false;
    tail.value.set(arrowPlace.x, arrowPlace.y);
    const isSeen = arrowPlace.alongX !== 0 || arrowPlace.alongY !== 0;
    along.value.set(arrowPlace.alongX, isSeen ? arrowPlace.alongY : 1);
    length.value = arrowPlace.length;
    roundness.value = arrowPlace.roundness;
    for (const part of pointer) part.visible = isSeen;
    for (const part of dot) part.visible = !isSeen;
    // What points away stands behind its plate.
    plate.forEach((part, order) => {
      part.renderOrder = order + (arrowPlace.isTowards ? -2 : 2);
    });
    return true;
  }

  // --- Motion -----------------------------------------------------------------------------------

  function stopPulse() {
    if (timer !== null) clearTimeout(timer);
    timer = null;
  }

  function followPulse() {
    const age = performance.now() - appeared;
    pulse.value = isStill ? 1 : pulseAt(age);
    // The arrow does not pulse, so an arrow alone needs no frames.
    const moves = !isStill && isPulsing(age) && (ghost.visible || picked !== null);
    if (!moves || timer !== null) return;
    timer = setTimeout(() => {
      timer = null;
      requestDraw();
    }, FRAME_MS);
  }

  function clear() {
    stopPulse();
    dropGhost();
    dropFace();
  }

  return {
    set(next) {
      if (sameHints(hints, next)) return;
      if (subjectOf(hints) !== subjectOf(next)) {
        appeared = performance.now();
        isStill = isCalm();
      }
      hints = next;
      if (!next) clear();
    },
    sync(session, objects, changedMeshes) {
      syncGhost(session, objects, changedMeshes);
      syncFace(session, objects, changedMeshes);
    },
    draw(renderer, eye, size, pixelRatio) {
      if (!hints) return;
      followPulse();
      halfView.value.set(size.width / 2, size.height / 2);
      const show = (scene: Scene) => {
        eye.layers.set(0);
        renderer.autoClear = false;
        renderer.render(scene, eye);
        renderer.autoClear = true;
      };
      if (picked) show(faceScene);
      if (ghost.visible) {
        show(ghostScene);
        ghostLine ??= createSelectionOutline({ ...colors, selection: colors.guide });
        ghostLine.draw(renderer, ghostScene, eye, pixelRatio);
      }
      if (picked) show(lineScene);
      if (followArrow(eye, size)) show(arrowScene);
    },
    setTheme(next) {
      colors = next;
      color.value = next.guide;
      rimColor.value = next.background;
      ghostLine?.setTheme({ ...next, selection: next.guide });
    },
    clear,
    dispose() {
      hints = null;
      clear();
      arrowGeometries.forEach((geometry) => {
        geometry.dispose();
      });
      materials.forEach((own) => {
        own.dispose();
      });
    },
  };
}

/** Three.js could not work it out from arrays that are gone, and nothing here is left out. */
function whole<T extends Mesh>(mesh: T, order: number): T {
  mesh.renderOrder = order;
  mesh.frustumCulled = false;
  return mesh;
}

/** Its own copy: the one of the mirror may be disposed at any time. */
function ghostGeometry(session: CoreSession, mesh: MeshId): BufferGeometry {
  const geometry = new BufferGeometry();
  session.withRenderBuffers(mesh, ({ positions, normals, indices }) => {
    geometry.setAttribute('position', uploadOnce(positions.slice(), 3));
    geometry.setAttribute('normal', uploadOnce(normals.slice(), 3));
    geometry.setIndex(uploadOnce(indices.slice(), 1));
  });
  geometry.boundingSphere = new Sphere();
  return geometry;
}

function plainGeometry({ points, triangles }: { points: Float32Array; triangles: Uint32Array }) {
  const geometry = new BufferGeometry();
  geometry.setAttribute('position', new BufferAttribute(points, 3));
  geometry.setIndex(new BufferAttribute(triangles, 1));
  geometry.boundingSphere = new Sphere();
  return geometry;
}

/** Thick lines from each point to the next one and back to the first. */
function loopGeometry(points: Float32Array): InstancedBufferGeometry {
  const ends = new Float32Array(points.length);
  ends.set(points.subarray(3));
  ends.set(points.subarray(0, 3), points.length - 3);
  const geometry = new InstancedBufferGeometry();
  const corners = new Float32Array([-1, 0, 0, 1, 0, 0, 1, 1, 0, -1, 1, 0]);
  geometry.setAttribute('position', new BufferAttribute(corners, 3));
  geometry.setIndex([0, 1, 2, 0, 2, 3]);
  geometry.setAttribute('start', new InstancedBufferAttribute(points, 3));
  geometry.setAttribute('end', new InstancedBufferAttribute(ends, 3));
  geometry.instanceCount = points.length / 3;
  geometry.boundingSphere = new Sphere();
  return geometry;
}
