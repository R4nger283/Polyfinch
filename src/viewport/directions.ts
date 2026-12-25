/** Short lines in the middle of faces that show where their front looks. */
import {
  Box3,
  BufferAttribute,
  Group,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  Mesh,
  Scene,
  ShaderMaterial,
  Sphere,
  Vector2,
  Vector3,
  DoubleSide,
  type WebGLRenderer,
} from 'three';

import type { CoreSession, MeshId, ObjectId, ObjectInfo } from '../session';
import type { ScreenSize } from './camera';
import { NEARER } from './elements';
import type { Eye } from './gizmo';
import type { ViewportTheme } from './theme';

export interface DirectionLines {
  /**
   * After every change of the document: the lines are drawn for these objects only. Turning,
   * moving and stretching an object costs no upload.
   */
  sync(
    session: CoreSession,
    objects: readonly ObjectInfo[],
    changedMeshes: ReadonlySet<MeshId>,
  ): void;
  /** After the surfaces, which hide what is behind them unless the user looks `through` them. */
  draw(renderer: WebGLRenderer, eye: Eye, size: ScreenSize, through: boolean): void;
  setTheme(theme: ViewportTheme): void;
  clear(): void;
  dispose(): void;
}

// CSS pixels.
const WIDTH = 1.5;
const LENGTH = 22;
/** Shorter ones fade out: a model with many small faces would disappear below its lines. */
const [SHORTEST, FULLY_SEEN] = [3, 6];
/** How long a line is at most, compared with the side of a square as large as its face. */
const PART_OF_FACE = 0.6;

/**
 * One rectangle for each face. All the work is done here, so that turning the view costs nothing
 * and the lines keep their length on the screen.
 *
 * An area that is stretched along with its object turns and grows by the cofactors of the matrix:
 * the inverse transpose, which Three.js provides, times the determinant.
 */
const VERTEX_SHADER = /* glsl */ `
  attribute vec3 middle;
  attribute vec3 area;
  uniform vec2 halfView;
  varying float strength;
  ${NEARER}

  void main() {
    vec3 start = (modelViewMatrix * vec4(middle, 1.0)).xyz;
    vec3 facing = normalMatrix * area * determinant(mat3(modelViewMatrix));
    float size = length(facing);
    float perPixel = (isOrthographic ? 1.0 : -start.z) / (projectionMatrix[1][1] * halfView.y);
    float reach = min(${LENGTH.toFixed(1)} * perPixel, ${PART_OF_FACE.toFixed(1)} * sqrt(size));
    strength = smoothstep(${SHORTEST.toFixed(1)}, ${FULLY_SEEN.toFixed(1)}, reach / perPixel);
    // Behind the eye, too small, or without any area: outside of the picture.
    if (perPixel <= 0.0 || size <= 0.0 || strength <= 0.0) {
      gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
      return;
    }
    vec3 tip = start + facing / size * reach;
    vec4 from = projectionMatrix * vec4(nearer(start, 1.5), 1.0);
    vec4 to = projectionMatrix * vec4(nearer(tip, 1.5), 1.0);
    vec2 along = (to.xy / to.w - from.xy / from.w) * halfView;
    float seen = length(along);
    along = seen > 0.0 ? along / seen : vec2(1.0, 0.0);
    vec2 aside = vec2(-along.y, along.x) * position.x + along * (position.y - 0.5);
    gl_Position = position.y < 0.5 ? from : to;
    gl_Position.xy += aside * ${(WIDTH / 2).toFixed(2)} / halfView * gl_Position.w;
  }
`;

const FRAGMENT_SHADER = /* glsl */ `
  uniform vec3 color;
  varying float strength;
  void main() {
    gl_FragColor = vec4(color, strength);
  }
`;

export function createDirectionLines(theme: ViewportTheme): DirectionLines {
  const scene = new Scene();
  const group = new Group();
  scene.add(group);
  /** One for each mesh of the core, however many objects show it. */
  const geometries = new Map<MeshId, InstancedBufferGeometry>();
  const lines = new Map<ObjectId, Mesh>();
  const color = { value: theme.direction };
  const halfView = { value: new Vector2(1, 1) };
  const material = new ShaderMaterial({
    uniforms: { color, halfView },
    vertexShader: VERTEX_SHADER,
    fragmentShader: FRAGMENT_SHADER,
    side: DoubleSide,
    transparent: true,
    depthWrite: false,
  });

  function dropMeshes(isKept: (id: MeshId) => boolean) {
    for (const [id, geometry] of geometries) {
      if (isKept(id)) continue;
      geometry.dispose();
      geometries.delete(id);
    }
  }
  function clear() {
    group.clear();
    lines.clear();
    dropMeshes(() => false);
  }

  return {
    sync(session, objects, changedMeshes) {
      const used = new Set(objects.map(({ meshId }) => meshId));
      const present = new Set(objects.map(({ id }) => id));
      dropMeshes((id) => used.has(id) && !changedMeshes.has(id));
      for (const [id, line] of lines) {
        if (present.has(id)) continue;
        group.remove(line);
        lines.delete(id);
      }
      for (const object of objects) {
        let geometry = geometries.get(object.meshId);
        if (!geometry) {
          geometry = createLines(session, object);
          geometries.set(object.meshId, geometry);
        }
        let line = lines.get(object.id);
        if (!line) {
          line = new Mesh(geometry, material);
          lines.set(object.id, line);
          group.add(line);
        }
        line.geometry = geometry;
        line.position.set(...object.transform.position);
        line.quaternion.set(...object.transform.rotation);
        line.scale.set(...object.transform.scale);
      }
    },
    draw(renderer, eye, size, through) {
      if (lines.size === 0) return;
      halfView.value.set(size.width / 2, size.height / 2);
      material.depthTest = !through;
      eye.layers.set(0);
      renderer.autoClear = false;
      renderer.render(scene, eye);
      renderer.autoClear = true;
    },
    setTheme(next) {
      color.value = next.direction;
    },
    clear,
    dispose() {
      clear();
      material.dispose();
    },
  };
}

function createLines(session: CoreSession, object: ObjectInfo): InstancedBufferGeometry {
  const geometry = new InstancedBufferGeometry();
  // x: which side of the line; y: which end.
  const corners = new Float32Array([-1, 0, 0, 1, 0, 0, 1, 1, 0, -1, 1, 0]);
  geometry.setAttribute('position', new BufferAttribute(corners, 3));
  geometry.setIndex([0, 1, 2, 0, 2, 3]);
  session.withFaceDirections(object.meshId, ({ middles, areas }) => {
    geometry.setAttribute('middle', perFace(middles));
    geometry.setAttribute('area', perFace(areas));
    geometry.instanceCount = middles.length / 3;
  });
  const box = new Box3(new Vector3(...object.localMin), new Vector3(...object.localMax));
  geometry.boundingSphere = box.getBoundingSphere(new Sphere());
  // The lines stand out from the object, but never farther than its largest face is wide.
  geometry.boundingSphere.radius *= 2.5;
  return geometry;
}

/** A copy, like in `uploadOnce`: it is dropped as soon as the graphics card has it. */
function perFace(view: Float32Array): InstancedBufferAttribute {
  const attribute = new InstancedBufferAttribute(view.slice(), 3);
  attribute.onUpload(() => {
    attribute.array = new Float32Array();
  });
  return attribute;
}
