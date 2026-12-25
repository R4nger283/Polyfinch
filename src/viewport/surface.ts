import {
  Color,
  DoubleSide,
  ShaderMaterial,
  type Camera,
  type Scene,
  type WebGLRenderer,
} from 'three';

import {
  BEHIND_LAYER,
  EDGE_LAYER,
  FRONT_LAYER,
  GRID_LAYER,
  PICTURE_LAYER,
  SURFACE_LAYER,
} from './layers';
import type { PictureCards } from './pictures';
import type { ViewportTheme } from './theme';
import type { Shading } from './types';

/**
 * Solid view: one draw call shows both sides, the inside in its own colour (reversed-face warning).
 *
 * The light is fixed to the world and gives all six axis directions a different brightness, so
 * neighbouring faces of a box never look the same. It is applied to the sRGB numbers on purpose:
 * equal steps there also look equal.
 */
const VERTEX_SHADER = /* glsl */ `
  varying vec3 worldNormal;

  void main() {
    // The object may be stretched differently along its axes: then normals need the inverse.
    mat3 turnAndStretch = mat3(modelMatrix);
    vec3 stretchSquared = vec3(
      dot(turnAndStretch[0], turnAndStretch[0]),
      dot(turnAndStretch[1], turnAndStretch[1]),
      dot(turnAndStretch[2], turnAndStretch[2])
    );
    worldNormal = normalize(turnAndStretch * (normal / stretchSquared));
    vec3 fromEye = (modelViewMatrix * vec4(position, 1.0)).xyz;
    // A face turned away touches the outline of a closed shape at the same depth as the face in
    // front of it, and specks of the warning colour would shine through. Moving it a little along
    // the line of sight changes its depth but not its place on the screen. (The software renderer
    // of headless Chromium still leaves a few faint specks; graphics cards do not.)
    // In the flat view all lines of sight are parallel; there the picture height gives the scale.
    vec3 sight = isOrthographic ? vec3(0.0, 0.0, -2.7 / projectionMatrix[1][1]) : fromEye;
    if (dot(normalMatrix * normal, sight) > 0.0) fromEye += sight * 0.0005;
    gl_Position = projectionMatrix * vec4(fromEye, 1.0);
  }
`;

const FRAGMENT_SHADER = /* glsl */ `
  uniform vec3 surfaceColor;
  uniform vec3 backfaceColor;
  uniform float opacity;
  uniform bool onlyReversed;
  varying vec3 worldNormal;

  void main() {
    if (onlyReversed && gl_FrontFacing) discard;
    vec3 facing = normalize(worldNormal) * (gl_FrontFacing ? 1.0 : -1.0);
    // Top 1.00, front 0.86, right 0.76, left 0.64, back 0.54, bottom 0.40.
    float brightness = 0.7 + dot(facing, vec3(0.06, -0.16, 0.3));
    // Seen through, the inside of everything is visible and no warning.
    bool isWarning = !gl_FrontFacing && opacity == 1.0;
    gl_FragColor = vec4((isWarning ? backfaceColor : surfaceColor) * brightness, opacity);
  }
`;

const GLASS_OPACITY = 0.3;
const XRAY_EDGE_OPACITY = 0.55;

/** Draws the scene in one of the view modes. */
export interface SceneShading {
  /** For the surfaces in the scene. */
  surface: ShaderMaterial;
  /** For the lines around their faces, which are drawn in all modes but the solid one. */
  edges: ShaderMaterial;
  draw(
    renderer: WebGLRenderer,
    scene: Scene,
    eye: Camera,
    shading: Shading,
    pictures: Pick<PictureCards, 'shows'>,
  ): void;
  setTheme(theme: ViewportTheme): void;
  dispose(): void;
}

export function createSceneShading(theme: ViewportTheme): SceneShading {
  const colors = {
    surfaceColor: { value: theme.surface },
    backfaceColor: { value: theme.backface },
  };
  const createSurface = ({ opacity = 1, onlyReversed = false } = {}) =>
    new ShaderMaterial({
      uniforms: { ...colors, opacity: { value: opacity }, onlyReversed: { value: onlyReversed } },
      vertexShader: VERTEX_SHADER,
      fragmentShader: FRAGMENT_SHADER,
      side: DoubleSide,
    });
  const surface = createSurface();
  const depthOnly = createSurface();
  depthOnly.colorWrite = false;
  // Not `BackSide`: Three.js then swaps front and back, and `gl_FrontFacing` with them.
  const reversed = createSurface({ onlyReversed: true });
  const glass = createSurface({ opacity: GLASS_OPACITY });
  Object.assign(glass, { transparent: true, depthTest: false, depthWrite: false });
  const edges = new ShaderMaterial({
    uniforms: { color: { value: new Color() }, opacity: { value: 1 } },
    vertexShader: /* glsl */ `
      void main() {
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
      }
    `,
    fragmentShader: /* glsl */ `
      uniform vec3 color;
      uniform float opacity;
      void main() {
        gl_FragColor = vec4(color, opacity);
      }
    `,
    transparent: true,
    depthTest: false,
    depthWrite: false,
  });

  function setTheme(next: ViewportTheme) {
    colors.surfaceColor.value = next.surface;
    colors.backfaceColor.value = next.backface;
    if (edges.uniforms.color) edges.uniforms.color.value = next.edge;
  }
  setTheme(theme);

  return {
    surface,
    edges,
    draw(renderer, scene, eye, shading, pictures) {
      if (pictures.shows('behind')) {
        eye.layers.set(BEHIND_LAYER);
        renderer.render(scene, eye);
        renderer.autoClear = false;
      }
      const finish = () => {
        if (pictures.shows('front')) {
          renderer.autoClear = false;
          eye.layers.set(FRONT_LAYER);
          renderer.render(scene, eye);
        }
        renderer.autoClear = true;
      };
      // Pictures look the same in every mode: lines and glass are seen in front of them.
      eye.layers.set(GRID_LAYER);
      eye.layers.enable(PICTURE_LAYER);
      if (shading === 'solid') {
        eye.layers.enable(SURFACE_LAYER);
        renderer.render(scene, eye);
        finish();
        return;
      }
      renderer.render(scene, eye);
      renderer.autoClear = false;
      const pass = (material: ShaderMaterial) => {
        eye.layers.set(SURFACE_LAYER);
        scene.overrideMaterial = material;
        renderer.render(scene, eye);
        scene.overrideMaterial = null;
      };
      // A reversed face warns in these modes as well, unless something stands in front of it:
      // the inside of a closed shape is no mistake.
      pass(depthOnly);
      pass(reversed);
      if (shading === 'xray') pass(glass);
      if (edges.uniforms.opacity) {
        edges.uniforms.opacity.value = shading === 'xray' ? XRAY_EDGE_OPACITY : 1;
      }
      eye.layers.set(EDGE_LAYER);
      renderer.render(scene, eye);
      finish();
    },
    setTheme,
    dispose() {
      [surface, depthOnly, reversed, glass, edges].forEach((material) => {
        material.dispose();
      });
    },
  };
}
