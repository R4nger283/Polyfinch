/**
 * Lines and surfaces that glow on the model, such as the places that cannot be printed. What is
 * hidden behind something is seen as well, only weaker: a hole in the back would be missed.
 */
import {
  Color,
  DoubleSide,
  GreaterDepth,
  Group,
  InstancedInterleavedBuffer,
  InterleavedBufferAttribute,
  Mesh,
  BufferGeometry,
  Scene,
  ShaderMaterial,
  Sphere,
  Vector2,
  type WebGLRenderer,
} from 'three';

import { atLeast, facing, type Bounds, type ScreenSize } from './camera';
import type { Eye } from './gizmo';
import {
  FACE_VERTEX,
  LINE_VERTEX,
  PLAIN_FRAGMENT,
  createPulse,
  prefersCalm,
  thickLines,
  whole,
} from './glow';
import type { ViewportTheme } from './theme';
import type { CameraState, Marks } from './types';
import { uploadOnce } from './uploads';
import { cross, dot, moved, normalized, subtract, type Vec3 } from './vectors';

export interface MarkLayer {
  set(marks: Marks | null): void;
  /** After the surfaces: it needs their depth. */
  draw(renderer: WebGLRenderer, eye: Eye, size: ScreenSize): void;
  setTheme(theme: ViewportTheme): void;
  /** Frees the graphics card, for example after a lost context; the next frame brings it back. */
  clear(): void;
  dispose(): void;
}

// CSS pixels.
const LINE_WIDTH = 4;
const FACE_OPACITY = 0.62;
/** Where they are behind something. */
const HIDDEN_FACE = 0.2;
const HIDDEN_LINE = 0.45;

export function createMarkLayer(
  theme: ViewportTheme,
  requestDraw: () => void,
  isCalm = prefersCalm,
): MarkLayer {
  let marks: Marks | null = null;
  /** The graphics card has what `marks` says. */
  let isShown = false;
  const beat = createPulse(requestDraw, isCalm);
  const color = { value: theme.mark };
  const rimColor = { value: theme.background };
  const halfView = { value: new Vector2(1, 1) };
  const scene = new Scene();
  const group = new Group();
  scene.add(group);

  const materials: ShaderMaterial[] = [];
  function material(ownColor: { value: Color }, opacity: number, width = 0): ShaderMaterial {
    const made = new ShaderMaterial({
      uniforms: {
        ...{ color: ownColor, pulse: beat.strength, opacity: { value: opacity } },
        ...{ halfView, width: { value: width } },
      },
      vertexShader: width > 0 ? LINE_VERTEX : FACE_VERTEX,
      fragmentShader: PLAIN_FRAGMENT,
      side: DoubleSide,
      transparent: true,
      depthWrite: false,
    });
    materials.push(made);
    return made;
  }
  const hidden = (made: ShaderMaterial) => Object.assign(made, { depthFunc: GreaterDepth });
  const faceMaterials = [hidden(material(color, HIDDEN_FACE)), material(color, FACE_OPACITY)];
  const lineMaterials = [
    hidden(material(color, HIDDEN_LINE, LINE_WIDTH)),
    material(rimColor, 1, LINE_WIDTH + 2),
    material(color, 1, LINE_WIDTH),
  ];

  function drop() {
    group.children.forEach((mesh) => {
      (mesh as Mesh).geometry.dispose();
    });
    group.clear();
    isShown = false;
  }

  function show({ lines, triangles }: Marks) {
    // Far away from the middle of the world the graphics card has too few digits.
    const origin = placeAt(lines.length > 0 ? lines : triangles, 0);
    group.position.set(...origin);
    const near = (places: Float32Array) =>
      places.map((value, index) => value - (origin[index % 3] ?? 0));
    if (triangles.length > 0) {
      const geometry = new BufferGeometry();
      geometry.setAttribute('position', uploadOnce(near(triangles), 3));
      geometry.boundingSphere = new Sphere();
      faceMaterials.forEach((own, order) => group.add(whole(new Mesh(geometry, own), order)));
    }
    if (lines.length > 0) {
      const both = new InstancedInterleavedBuffer(near(lines), 6);
      const geometry = thickLines(
        new InterleavedBufferAttribute(both, 3, 0),
        new InterleavedBufferAttribute(both, 3, 3),
      );
      lineMaterials.forEach((own, order) => group.add(whole(new Mesh(geometry, own), order + 2)));
    }
    isShown = true;
  }

  return {
    set(next) {
      if (next === marks) return;
      drop();
      marks = next;
      if (next) beat.begin();
      else beat.stop();
    },
    draw(renderer, eye, size) {
      if (!marks || marks.lines.length + marks.triangles.length === 0) return;
      if (!isShown) show(marks);
      beat.follow(true);
      halfView.value.set(size.width / 2, size.height / 2);
      eye.layers.set(0);
      renderer.autoClear = false;
      renderer.render(scene, eye);
      renderer.autoClear = true;
    },
    setTheme(next) {
      color.value = next.mark;
      rimColor.value = next.background;
    },
    clear: drop,
    dispose() {
      marks = null;
      beat.stop();
      drop();
      materials.forEach((own) => {
        own.dispose();
      });
    },
  };
}

const placeAt = (places: Float32Array, at: number): Vec3 => [
  places[at] ?? 0,
  places[at + 1] ?? 0,
  places[at + 2] ?? 0,
];

/** Around a place there is so much of its object to be seen, as a part of its size. */
const SURROUNDINGS = 0.3;

/**
 * Turns as little as needed to see a place from outside, and shows what is around it. `whole` is
 * the box around its object.
 */
export function lookAtMarks(from: CameraState, marks: Marks, whole: Bounds) {
  const bounds = around([marks.lines, marks.triangles]);
  const size = Math.max(...subtract(whole.max, whole.min));
  return {
    camera: facing(from, frontOf(marks, bounds, whole)),
    bounds: atLeast(bounds, size * SURROUNDINGS),
  };
}

function around(all: readonly Float32Array[]): Bounds {
  const [min, max]: [Vec3, Vec3] = [
    [Infinity, Infinity, Infinity],
    [-Infinity, -Infinity, -Infinity],
  ];
  for (const places of all) {
    places.forEach((value, index) => {
      const axis = (index % 3) as 0 | 1 | 2;
      min[axis] = Math.min(min[axis], value);
      max[axis] = Math.max(max[axis], value);
    });
  }
  return { min, max };
}

/** Where one has to stand to see it; null when any place is as good. */
function frontOf({ triangles }: Marks, bounds: Bounds, whole: Bounds): Vec3 | null {
  let sum: Vec3 = [0, 0, 0];
  let area = 0;
  for (let at = 0; at < triangles.length; at += 9) {
    const [a, b, c] = [
      placeAt(triangles, at),
      placeAt(triangles, at + 3),
      placeAt(triangles, at + 6),
    ];
    const normal = cross(subtract(b, a), subtract(c, a));
    sum = moved(sum, normal, 1);
    area += Math.hypot(...normal);
  }
  // Both sides of a wall look in opposite directions, and all of a ball in every one.
  if (Math.hypot(...sum) > area * 0.3) return normalized(sum);
  const middle = ({ min, max }: Bounds) => moved(min, subtract(max, min), 0.5);
  const outwards = subtract(middle(bounds), middle(whole));
  const size = Math.hypot(...subtract(whole.max, whole.min));
  return Math.sqrt(dot(outwards, outwards)) > size * 0.1 ? normalized(outwards) : null;
}
