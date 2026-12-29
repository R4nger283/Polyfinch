import {
  BoxGeometry,
  Color,
  Mesh,
  Scene,
  ShaderMaterial,
  SphereGeometry,
  type WebGLRenderer,
} from 'three';

import type { Bounds } from './camera';
import { drawAlone } from './portrait';
import { drawAsGlass, SHINE_SHADER, type RoomLight } from './shine';

/** What a material looks like. The colours are written as "#rrggbb". */
export interface SampleLook {
  color: string;
  metallic: number;
  roughness: number;
  transparency: number;
  glow: number;
  /** Null when it gives off light of its own colour. */
  glowColor?: string | null;
}

const VERTEX_SHADER = /* glsl */ `
  varying vec3 worldNormal;
  varying vec3 toEye;
  void main() {
    // Nothing here is turned or stretched.
    worldNormal = normal;
    toEye = cameraPosition - (modelMatrix * vec4(position, 1.0)).xyz;
    gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
  }
`;

const FRAGMENT_SHADER = /* glsl */ `
  ${SHINE_SHADER}
  uniform Look look;
  varying vec3 worldNormal;
  varying vec3 toEye;
  void main() {
    gl_FragColor = shine(look, normalize(worldNormal), normalize(toEye));
  }
`;

/** All that belong together; the first one draws the others. */
function createMaterials(
  look: SampleLook,
  light: RoomLight,
): [ShaderMaterial, ...ShaderMaterial[]] {
  const glow = new Color(look.glowColor ?? look.color).multiplyScalar(look.glow);
  const uniforms = {
    ...light.uniforms,
    look: { value: { ...look, color: new Color(look.color), glow } },
  };
  const create = (defines: Record<string, boolean>) =>
    new ShaderMaterial({
      ...{ uniforms, defines },
      ...{ vertexShader: VERTEX_SHADER, fragmentShader: FRAGMENT_SHADER },
    });
  if (look.transparency === 0) return [create({})];
  const glass = create({ SEEN_THROUGH: true });
  const dye = create({ SEEN_THROUGH: true, ONLY_DYE: true });
  drawAsGlass(glass, dye);
  return [glass, dye];
}

/** Not all of the ball: the room that is left around a model is too much for a small picture. */
const BALL: Bounds = { min: [-0.6, -0.6, -0.6], max: [0.6, 0.6, 0.6] };
/** Glass alone shows nothing but its reflections. */
const inside: SampleLook = {
  ...{ color: '#e8e4da', metallic: 0, roughness: 0.7, transparency: 0, glow: 0 },
};

/** Draws small pictures of materials: a ball in the light of the material view. */
export interface Sampler {
  /**
   * The pixels are like those of `drawAlone`. The first of solid ones and the first of those that
   * one sees through take the longest, because the graphics card prepares itself for them.
   */
  draw(look: SampleLook, side: number): Uint8Array;
  dispose(): void;
}

export function createSampler(renderer: WebGLRenderer, light: RoomLight): Sampler {
  const ball = new SphereGeometry(1, 64, 48);
  const box = new BoxGeometry(0.75, 0.75, 0.75);
  const [insideMaterial] = createMaterials(inside, light);
  // All of them live until the end: Three.js forgets a program that no material uses.
  const materials: ShaderMaterial[] = [];
  return {
    draw(look, side) {
      const [material, ...more] = createMaterials(look, light);
      materials.push(material, ...more);
      const scene = new Scene();
      scene.add(new Mesh(ball, material));
      if (material.transparent) scene.add(new Mesh(box, insideMaterial));
      return drawAlone(renderer, side, BALL, (eye) => {
        renderer.render(scene, eye);
      });
    },
    dispose() {
      for (const thing of [ball, box, insideMaterial, ...materials]) thing.dispose();
    },
  };
}
