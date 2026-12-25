import {
  BoxGeometry,
  Color,
  ConeGeometry,
  CylinderGeometry,
  Group,
  Mesh,
  Scene,
  ShaderMaterial,
  TorusGeometry,
  Vector3,
  type BufferGeometry,
  type Object3D,
  type OrthographicCamera,
  type PerspectiveCamera,
  type WebGLRenderer,
} from 'three';

import { cameraBasis, eyePosition, metresPerPixel, project, type ScreenSize } from './camera';
import {
  ARROW_LENGTH,
  AXES,
  RING_BACK,
  RING_RADIUS,
  hasMiddle,
  isUsable,
  type Axis,
} from './handles';
import type { ViewportTheme } from './theme';
import type { CameraState, DragTool, TransformTool } from './types';
import { dot, subtract, type Vec3 } from './vectors';

/** One of the two cameras of the 3D view. */
export type Eye = PerspectiveCamera | OrthographicCamera;

export interface GizmoState {
  tool: DragTool;
  center: Vec3;
  /** Null when only the middle handle makes sense. */
  axes: readonly [Vec3, Vec3, Vec3] | null;
  /** The only arrow of the tool that pulls out; null when the middle handle has to do. */
  pull: Vec3 | null;
  /** Drawn brighter: under the pointer or being dragged. */
  active: Axis | 'middle' | null;
  /** While dragging the other handles are out of the way. */
  onlyActive: boolean;
}

/** The arrows, rings and cubes that the user drags. Drawn over everything, always equally large. */
export interface Gizmo {
  draw(
    renderer: WebGLRenderer,
    eye: Eye,
    camera: CameraState,
    size: ScreenSize,
    state: GizmoState,
  ): void;
  setTheme(theme: ViewportTheme): void;
  dispose(): void;
}

// The shapes are built in CSS pixels along +Y (rings around +Z), then scaled to metres.
const THICKNESS = 1.6;
const TIP = 16;

export function createGizmo(theme: ViewportTheme): Gizmo {
  const scene = new Scene();
  const shared = {
    center: { value: new Vector3() },
    back: { value: new Vector3() },
    /** Everything further behind the middle than this many metres is left out. */
    behind: { value: 0 },
  };
  const createMaterial = () =>
    new ShaderMaterial({
      uniforms: { ...shared, color: { value: new Color() } },
      vertexShader: /* glsl */ `
        varying vec3 place;
        void main() {
          vec4 world = modelMatrix * vec4(position, 1.0);
          place = world.xyz;
          gl_Position = projectionMatrix * viewMatrix * world;
        }
      `,
      fragmentShader: /* glsl */ `
        uniform vec3 center;
        uniform vec3 back;
        uniform float behind;
        uniform vec3 color;
        varying vec3 place;
        void main() {
          if (dot(place - center, back) < -behind) discard;
          gl_FragColor = vec4(color, 1.0);
        }
      `,
    });

  const geometries: BufferGeometry[] = [];
  const keep = <T extends BufferGeometry>(geometry: T) => {
    geometries.push(geometry);
    return geometry;
  };
  const shaftLength = ARROW_LENGTH - TIP;
  const shaft = keep(new CylinderGeometry(THICKNESS, THICKNESS, shaftLength, 8));
  shaft.translate(0, shaftLength / 2, 0);
  const point = keep(new ConeGeometry(6.5, TIP, 20));
  point.translate(0, ARROW_LENGTH - TIP / 2, 0);
  const block = keep(new BoxGeometry(11, 11, 11));
  block.translate(0, ARROW_LENGTH - 5.5, 0);
  const ring = keep(new TorusGeometry(RING_RADIUS, THICKNESS, 8, 96));
  const middleBlock = keep(new BoxGeometry(15, 15, 15));

  const parts = AXES.map((axis) => {
    const material = createMaterial();
    const mesh = (geometry: BufferGeometry) => new Mesh(geometry, material);
    const group = (...children: Object3D[]) => new Group().add(...children);
    const shapes: Record<TransformTool, Object3D> = {
      move: group(mesh(shaft), mesh(point)),
      rotate: mesh(ring),
      resize: group(mesh(shaft), mesh(block)),
    };
    scene.add(...Object.values(shapes));
    return { axis, material, shapes };
  });
  const pullMaterial = createMaterial();
  const pullShape = new Group().add(new Mesh(shaft, pullMaterial), new Mesh(point, pullMaterial));
  scene.add(pullShape);
  const middle = { material: createMaterial(), mesh: new Mesh(middleBlock) };
  middle.mesh.material = middle.material;
  scene.add(middle.mesh);

  let colors = theme;
  const colorOf = (axis: Axis) => [colors.axisX, colors.axisY, colors.axisZ][axis];
  const paint = (material: ShaderMaterial, color: Color | undefined) => {
    const uniform = material.uniforms.color;
    if (uniform && color) uniform.value = color;
  };
  const direction = new Vector3();
  const [alongY, aroundZ] = [new Vector3(0, 1, 0), new Vector3(0, 0, 1)];

  return {
    draw(renderer, eye, camera, size, { tool, center, axes, pull, active, onlyActive }) {
      const depth = project(camera, size, center)?.depth;
      if (!depth) return;
      const scale = metresPerPixel(depth, size);
      const { back } = cameraBasis(camera);
      shared.center.value.set(...center);
      shared.back.value.set(...back);
      shared.behind.value = tool === 'rotate' ? -RING_BACK * RING_RADIUS * scale : Infinity;

      for (const { axis, material, shapes } of parts) {
        const own = axes?.[axis];
        const isActive = active === axis;
        const usable = own && (tool === 'rotate' || isActive || isUsable(own, camera));
        for (const [name, shape] of Object.entries(shapes)) {
          shape.visible = Boolean(usable) && name === tool && (isActive || !onlyActive);
          if (!shape.visible || !own) continue;
          shape.position.set(...center);
          shape.scale.setScalar(scale);
          direction.set(...own);
          shape.quaternion.setFromUnitVectors(tool === 'rotate' ? aroundZ : alongY, direction);
        }
        paint(material, isActive ? colors.highlight : colorOf(axis));
      }
      pullShape.visible = pull !== null;
      if (pull) {
        pullShape.position.set(...center);
        pullShape.scale.setScalar(scale);
        pullShape.quaternion.setFromUnitVectors(alongY, direction.set(...pull));
        paint(pullMaterial, active === 'middle' ? colors.highlight : colors.selection);
      }
      middle.mesh.visible = hasMiddle(tool) && !pull && (active === 'middle' || !onlyActive);
      middle.mesh.position.set(...center);
      middle.mesh.scale.setScalar(scale);
      paint(middle.material, active === 'middle' ? colors.highlight : colors.handle);

      // Its own depth range: the handles must not be cut off when the model is close or small.
      if (camera.flat) {
        const middleDepth = dot(subtract(eyePosition(camera), center), back);
        eye.near = middleDepth - 2 * ARROW_LENGTH * scale;
        eye.far = middleDepth + 2 * ARROW_LENGTH * scale;
      } else {
        eye.near = depth / 20;
        eye.far = depth * 20;
      }
      eye.layers.set(0);
      eye.updateProjectionMatrix();
      renderer.autoClear = false;
      renderer.clearDepth();
      renderer.render(scene, eye);
      renderer.autoClear = true;
    },
    setTheme(next) {
      colors = next;
    },
    dispose() {
      geometries.forEach((geometry) => {
        geometry.dispose();
      });
      parts.forEach(({ material }) => {
        material.dispose();
      });
      middle.material.dispose();
      pullMaterial.dispose();
    },
  };
}
