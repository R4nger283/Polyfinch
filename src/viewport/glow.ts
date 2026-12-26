/** What glows on the model: shaders and shapes for the hints of lessons and for marks. */
import { BufferAttribute, InstancedBufferGeometry, Sphere, type Mesh } from 'three';

import { isPulsing, pulseAt } from './hintShapes';

/** A little nearer to the eye than the surface in which it lies. */
export const FACE_VERTEX = /* glsl */ `
  void main() {
    vec3 fromEye = (modelViewMatrix * vec4(position, 1.0)).xyz;
    vec3 sight = isOrthographic ? vec3(0.0, 0.0, -2.7 / projectionMatrix[1][1]) : fromEye;
    gl_Position = projectionMatrix * vec4(fromEye - sight * 0.002, 1.0);
  }
`;

export const PLAIN_FRAGMENT = /* glsl */ `
  uniform vec3 color;
  uniform float opacity;
  uniform float pulse;
  void main() {
    gl_FragColor = vec4(color, opacity * pulse);
  }
`;

/** The thick lines of `elements.ts`, as near to the eye as `FACE_VERTEX`. */
export const LINE_VERTEX = /* glsl */ `
  attribute vec3 start;
  attribute vec3 end;
  uniform vec2 halfView;
  uniform float width;
  vec3 nearer(vec3 place) {
    vec3 fromEye = (modelViewMatrix * vec4(place, 1.0)).xyz;
    vec3 sight = isOrthographic ? vec3(0.0, 0.0, -2.7 / projectionMatrix[1][1]) : fromEye;
    return fromEye - sight * 0.002;
  }
  void main() {
    vec3 a = nearer(start);
    vec3 b = nearer(end);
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

/** For `LINE_VERTEX`: one line from each start to its end. */
export function thickLines(
  starts: InstancedBufferGeometry['attributes'][string],
  ends: InstancedBufferGeometry['attributes'][string],
): InstancedBufferGeometry {
  const geometry = new InstancedBufferGeometry();
  const corners = new Float32Array([-1, 0, 0, 1, 0, 0, 1, 1, 0, -1, 1, 0]);
  geometry.setAttribute('position', new BufferAttribute(corners, 3));
  geometry.setIndex([0, 1, 2, 0, 2, 3]);
  geometry.setAttribute('start', starts);
  geometry.setAttribute('end', ends);
  geometry.instanceCount = starts.count;
  geometry.boundingSphere = new Sphere();
  return geometry;
}

/** Three.js could not work it out from arrays that are gone, and nothing here is left out. */
export function whole<T extends Mesh>(mesh: T, order: number): T {
  mesh.renderOrder = order;
  mesh.frustumCulled = false;
  return mesh;
}

/** Slow enough that a laptop does not notice, fast enough for a pulse this slow. */
const FRAME_MS = 50;

export interface Pulse {
  /** For the uniform of the shaders: 1 is the full strength. */
  readonly strength: { value: number };
  /** Something new has appeared. */
  begin(): void;
  /** With every frame. */
  follow(isSeen: boolean): void;
  stop(): void;
}

/**
 * The view draws on demand only, so the pulse has to ask for its frames with `requestDraw`. It
 * does so with a timer: between two of them the view counts as idle, and `whenIdle` can answer.
 * After a few beats, with nothing to be seen and when the system asks for reduced motion no timer
 * runs.
 */
export function createPulse(requestDraw: () => void, isCalm: () => boolean): Pulse {
  const strength = { value: 1 };
  let appeared = 0;
  let isStill = false;
  let timer: ReturnType<typeof setTimeout> | null = null;
  return {
    strength,
    begin() {
      appeared = performance.now();
      isStill = isCalm();
    },
    follow(isSeen) {
      const age = performance.now() - appeared;
      strength.value = isStill ? 1 : pulseAt(age);
      if (isStill || !isPulsing(age) || !isSeen || timer !== null) return;
      timer = setTimeout(() => {
        timer = null;
        requestDraw();
      }, FRAME_MS);
    },
    stop() {
      if (timer !== null) clearTimeout(timer);
      timer = null;
    },
  };
}

export const prefersCalm = (): boolean => matchMedia('(prefers-reduced-motion: reduce)').matches;
