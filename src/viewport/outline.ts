import {
  Color,
  LinearFilter,
  Mesh,
  OrthographicCamera,
  PlaneGeometry,
  Scene,
  ShaderMaterial,
  Vector2,
  WebGLRenderTarget,
  DoubleSide,
  type Camera,
  type WebGLRenderer,
} from 'three';

import { SELECTED_LAYER } from './layers';
import type { ViewportTheme } from './theme';

/** CSS pixels. */
const WIDTH = 2;

/**
 * The line around selected objects. They are drawn once more as a white silhouette into a picture
 * of their own; a second pass paints every pixel that lies just outside of it. Unlike a slightly
 * larger copy of the mesh this gives the same width everywhere, also at sharp corners, and it
 * shows objects that stand behind others.
 */
export interface SelectionOutline {
  /** Call after the scene has been drawn and only if something selected is visible. */
  draw(renderer: WebGLRenderer, scene: Scene, eye: Camera, pixelRatio: number): void;
  setTheme(theme: ViewportTheme): void;
  dispose(): void;
}

export function createSelectionOutline(theme: ViewportTheme): SelectionOutline {
  const silhouette = new WebGLRenderTarget(1, 1, {
    minFilter: LinearFilter,
    magFilter: LinearFilter,
    samples: 4,
  });
  const white = new ShaderMaterial({
    side: DoubleSide,
    vertexShader: /* glsl */ `
      void main() {
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
      }
    `,
    fragmentShader: /* glsl */ `
      void main() {
        gl_FragColor = vec4(1.0);
      }
    `,
  });

  const uniforms = {
    silhouette: { value: silhouette.texture },
    lineColor: { value: theme.selection },
    /** Size of the line in texture coordinates. */
    reach: { value: new Vector2() },
  };
  const line = new ShaderMaterial({
    uniforms,
    transparent: true,
    depthTest: false,
    depthWrite: false,
    vertexShader: /* glsl */ `
      varying vec2 place;
      void main() {
        place = uv;
        gl_Position = vec4(position.xy, 0.0, 1.0);
      }
    `,
    fragmentShader: /* glsl */ `
      uniform sampler2D silhouette;
      uniform vec3 lineColor;
      uniform vec2 reach;
      varying vec2 place;

      void main() {
        float nearby = 0.0;
        for (int i = 0; i < 12; i++) {
          // Eight looks at the full width and four at half of it, for very thin objects.
          float angle = float(i) * 0.785398 + (i < 8 ? 0.0 : 0.392699);
          float distance = i < 8 ? 1.0 : 0.5;
          if (i >= 8) angle *= 2.0;
          vec2 beside = place + vec2(cos(angle), sin(angle)) * reach * distance;
          nearby = max(nearby, texture2D(silhouette, beside).r);
        }
        float strength = nearby * (1.0 - texture2D(silhouette, place).r);
        if (strength < 0.01) discard;
        gl_FragColor = vec4(lineColor, strength);
      }
    `,
  });
  const wholePicture = new PlaneGeometry(2, 2);
  const picture = new Mesh(wholePicture, line);
  picture.frustumCulled = false;
  const pictureScene = new Scene();
  pictureScene.add(picture);
  const pictureEye = new OrthographicCamera();

  const size = new Vector2();
  const clearColor = new Color();

  return {
    draw(renderer, scene, eye, pixelRatio) {
      renderer.getDrawingBufferSize(size);
      if (silhouette.width !== size.x || silhouette.height !== size.y) {
        silhouette.setSize(size.x, size.y);
      }
      uniforms.reach.value.set((WIDTH * pixelRatio) / size.x, (WIDTH * pixelRatio) / size.y);

      renderer.getClearColor(clearColor);
      const clearAlpha = renderer.getClearAlpha();
      renderer.setClearColor(0x000000, 0);
      renderer.setRenderTarget(silhouette);
      scene.overrideMaterial = white;
      eye.layers.set(SELECTED_LAYER);
      renderer.render(scene, eye);
      scene.overrideMaterial = null;
      renderer.setRenderTarget(null);
      renderer.setClearColor(clearColor, clearAlpha);

      renderer.autoClear = false;
      renderer.render(pictureScene, pictureEye);
      renderer.autoClear = true;
    },
    setTheme({ selection }) {
      uniforms.lineColor.value = selection;
    },
    dispose() {
      silhouette.dispose();
      white.dispose();
      line.dispose();
      wholePicture.dispose();
    },
  };
}
