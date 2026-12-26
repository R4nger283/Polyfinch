import { DoubleSide, Mesh, PlaneGeometry, ShaderMaterial, Vector2, Vector3 } from 'three';

import { cameraBasis, exactSide, gridSpacing, type Bounds } from './camera';
import { GRID_LAYER } from './layers';
import type { Plate } from './plate';
import type { ViewportTheme } from './theme';
import type { CameraState } from './types';

/**
 * Ground at z = 0 (in the flat view from a side: a wall behind everything), drawn as one square whose shader computes the lines. Real line geometry would
 * need thousands of lines and would shimmer towards the horizon; here every line is measured in
 * pixels, so it stays thin and fades out where lines would run into each other.
 */
const VERTEX_SHADER = /* glsl */ `
  uniform vec3 origin;
  uniform vec3 across;
  uniform vec3 along;
  uniform vec2 center;
  uniform float radius;
  varying vec2 ground;

  void main() {
    ground = center + position.xy * radius;
    vec3 place = origin + across * ground.x + along * ground.y;
    gl_Position = projectionMatrix * viewMatrix * vec4(place, 1.0);
  }
`;

const FRAGMENT_SHADER = /* glsl */ `
  uniform vec2 center;
  uniform float radius;
  uniform float lineWidth;
  uniform float spacing;
  uniform float strength;
  uniform float gridShown;
  uniform float axesShown;
  uniform vec3 minorColor;
  uniform vec3 majorColor;
  uniform vec3 acrossColor;
  uniform vec3 alongColor;
  // Half of its sides; 0 without a plate.
  uniform vec2 plateHalf;
  uniform vec2 plateCenter;
  uniform vec3 plateColor;
  varying vec2 ground;

  // How much of this pixel is covered by lines that are this many metres apart.
  float lines(float apart) {
    vec2 cells = ground / apart;
    vec2 cellsPerPixel = fwidth(cells);
    vec2 pixelsToLine = abs(fract(cells - 0.5) - 0.5) / cellsPerPixel;
    vec2 coverage = clamp(0.5 * lineWidth + 0.5 - pixelsToLine, 0.0, 1.0);
    coverage *= 1.0 - smoothstep(0.08, 0.35, cellsPerPixel);
    return max(coverage.x, coverage.y);
  }

  void main() {
    float major = lines(spacing * 10.0);
    vec3 color = mix(minorColor, majorColor, major);
    float alpha = max(lines(spacing) * strength, major) * gridShown;

    // The axis across is the line where the other number is 0.
    vec2 pixelsToAxis = abs(ground.yx) / fwidth(ground.yx);
    vec2 axis = clamp(0.75 * lineWidth + 0.5 - pixelsToAxis, 0.0, 1.0) * axesShown;
    color = mix(color, acrossColor, axis.x);
    color = mix(color, alongColor, axis.y);
    alpha = max(alpha, max(axis.x, axis.y));

    if (plateHalf.x > 0.0) {
      // Towards the horizon a pixel covers more than all of the plate, and would seem to be its rim.
      vec2 perPixel = fwidth(ground);
      vec2 pixels = plateHalf / perPixel;
      float isLarge = smoothstep(1.0, 3.0, min(pixels.x, pixels.y));
      vec2 toRim = (plateHalf - abs(ground - plateCenter)) / perPixel;
      float within = min(toRim.x, toRim.y);
      float surface = 0.14 * isLarge * clamp(within + 0.5, 0.0, 1.0);
      float rim = isLarge * clamp(0.75 * lineWidth + 0.5 - abs(within), 0.0, 1.0);
      // Like coloured glass over the lines, which stay as clear as they are beside it.
      float both = alpha + surface * (1.0 - alpha);
      color = mix(color, plateColor, both > 0.0 ? surface / both : 0.0);
      color = mix(color, plateColor, rim);
      alpha = max(both, rim);
    }

    alpha *= 1.0 - smoothstep(0.4, 1.0, distance(ground, center) / radius);
    if (alpha <= 0.0) discard;
    gl_FragColor = vec4(color, alpha);
  }
`;

const MIN_RADIUS = 20;
const RADIUS_PER_DISTANCE = 12;

export interface Grid {
  mesh: Mesh;
  /** Keeps the grid around the camera target; returns how far from the eye it can be seen. */
  follow(camera: CameraState, pixelRatio: number, bounds: Bounds | null): number;
  /** Each can be seen without the other. */
  show(shown: { grid: boolean; axes: boolean }): void;
  /** What a 3D printer prints on; it lies on the ground too. */
  setPlate(plate: Plate | null): void;
  setTheme(theme: ViewportTheme): void;
  dispose(): void;
}

export function createGrid(theme: ViewportTheme): Grid {
  const uniforms = {
    origin: { value: new Vector3() },
    across: { value: new Vector3() },
    along: { value: new Vector3() },
    center: { value: new Vector2() },
    radius: { value: MIN_RADIUS },
    lineWidth: { value: 1 },
    spacing: { value: 1 },
    strength: { value: 1 },
    gridShown: { value: 1 },
    axesShown: { value: 1 },
    minorColor: { value: theme.grid },
    majorColor: { value: theme.gridMajor },
    acrossColor: { value: theme.axisX },
    alongColor: { value: theme.axisY },
    plateHalf: { value: new Vector2() },
    plateCenter: { value: new Vector2() },
    plateColor: { value: theme.plate },
  };
  const material = new ShaderMaterial({
    uniforms,
    vertexShader: VERTEX_SHADER,
    fragmentShader: FRAGMENT_SHADER,
    side: DoubleSide,
    transparent: true,
    depthWrite: false,
    // Pushed back a little: a face lying exactly on the ground must win instead of flickering.
    polygonOffset: true,
    polygonOffsetFactor: 1,
    polygonOffsetUnits: 1,
  });
  const mesh = new Mesh(new PlaneGeometry(2, 2), material);
  mesh.frustumCulled = false; // The shader moves it, so Three.js does not know where it is.
  mesh.layers.set(GRID_LAYER);
  let colors = theme;
  let shown = { grid: true, axes: true };
  let plate: Plate | null = null;
  const update = () => {
    uniforms.gridShown.value = Number(shown.grid);
    uniforms.axesShown.value = Number(shown.axes);
    mesh.visible = shown.grid || shown.axes || plate !== null;
  };

  return {
    mesh,
    follow(camera, pixelRatio, bounds) {
      const { target, distance } = camera;
      const radius = Math.max(MIN_RADIUS, distance * RADIUS_PER_DISTANCE);
      // Exactly from the side the ground is a mere line, but heights want to be read there.
      const side = camera.flat ? exactSide(camera) : null;
      if (side === null || side === 'top' || side === 'bottom') {
        uniforms.origin.value.set(0, 0, 0);
        uniforms.across.value.set(1, 0, 0);
        uniforms.along.value.set(0, 1, 0);
        uniforms.center.value.set(target[0], target[1]);
        uniforms.acrossColor.value = colors.axisX;
        uniforms.alongColor.value = colors.axisY;
        uniforms.plateHalf.value.set(...(plate?.half ?? [0, 0]));
        uniforms.plateCenter.value.set(...(plate?.center ?? [0, 0]));
      } else {
        uniforms.plateHalf.value.set(0, 0);
        const seesX = side === 'front' || side === 'back';
        const [across, depth] = seesX ? ([0, 1] as const) : ([1, 0] as const);
        const towardsEye = cameraBasis(camera).back[depth];
        const behind = towardsEye > 0 ? bounds?.min[depth] : bounds?.max[depth];
        uniforms.origin.value.set(0, 0, 0);
        uniforms.origin.value.setComponent(depth, (behind ?? 0) - towardsEye * distance * 0.01);
        uniforms.across.value.set(0, 0, 0).setComponent(across, 1);
        uniforms.along.value.set(0, 0, 1);
        uniforms.center.value.set(target[across], target[2]);
        uniforms.acrossColor.value = seesX ? colors.axisX : colors.axisY;
        uniforms.alongColor.value = colors.axisZ;
      }

      uniforms.radius.value = radius;
      uniforms.lineWidth.value = Math.max(1, pixelRatio);
      const { spacing, strength } = gridSpacing(camera);
      uniforms.spacing.value = spacing;
      uniforms.strength.value = strength;
      return distance + Math.max(...target.map(Math.abs)) + radius;
    },
    show(next) {
      shown = next;
      update();
    },
    setPlate(next) {
      plate = next;
      update();
    },
    setTheme(next) {
      colors = next;
      uniforms.minorColor.value = next.grid;
      uniforms.majorColor.value = next.gridMajor;
      uniforms.plateColor.value = next.plate;
    },
    dispose() {
      mesh.geometry.dispose();
      material.dispose();
    },
  };
}
