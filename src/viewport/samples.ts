import {
  BoxGeometry,
  Color,
  Mesh,
  Scene,
  ShaderMaterial,
  SphereGeometry,
  Vector2,
  type Texture,
  type WebGLRenderer,
} from 'three';

import type { Bounds } from './camera';
import { LINEAR_SHADER } from './paints';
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

/** The pictures that lie on it, which are repeated beside their edges. */
export interface SamplePictures {
  color?: Texture;
  /** How rough it is, in the green of the picture. */
  roughness?: Texture;
  /** How metallic, in the blue. */
  metallic?: Texture;
  bumps?: Texture;
  glow?: Texture;
  /** How wide a picture is, for each metre of its height. */
  aspect?: number;
  /** Counterclockwise, in radians. */
  turn?: number;
  /** How much of the shorter side one sees on the half of the ball that is in front. */
  share?: number;
}
const kinds = ['color', 'roughness', 'metallic', 'bumps', 'glow'] as const;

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
  ${LINEAR_SHADER}
  uniform Look look;
  uniform sampler2D colorPicture;
  uniform sampler2D roughnessPicture;
  uniform sampler2D metallicPicture;
  uniform sampler2D bumpsPicture;
  uniform sampler2D glowPicture;
  /** How much of the pictures one sees: of their width and of their height. */
  uniform vec2 share;
  /** Cosine and sine of how they are turned. */
  uniform vec2 turn;
  varying vec3 worldNormal;
  varying vec3 toEye;

  /** The pictures lie on the ball as if they were pressed on it from the side of the eye. */
  void readPictures(inout Look it, inout vec3 facing) {
    vec3 ahead = normalize(cameraPosition);
    vec3 right = normalize(cross(vec3(0.0, 0.0, 1.0), ahead));
    vec3 up = cross(ahead, right);
    vec2 onto = vec2(dot(facing, right), dot(facing, up));
    float turned = asin(min(length(onto), 1.0)) / 1.5708;
    vec2 at = onto / max(length(onto), 1e-4) * turned;
    at = vec2(dot(at, turn), dot(at, vec2(-turn.y, turn.x))) * share * 0.5 + 0.5;
    #ifdef COLOR_PICTURE
      vec4 ink = texture2D(colorPicture, at);
      it.color *= toLinear(ink.rgb + 1.0 - ink.a);
    #endif
    #ifdef ROUGHNESS_PICTURE
      it.roughness *= texture2D(roughnessPicture, at).g;
    #endif
    #ifdef METALLIC_PICTURE
      it.metallic *= texture2D(metallicPicture, at).b;
    #endif
    #ifdef GLOW_PICTURE
      it.glow *= toLinear(texture2D(glowPicture, at).rgb);
    #endif
    #ifdef BUMPS_PICTURE
      vec3 bump = texture2D(bumpsPicture, at).xyz * 2.0 - 1.0;
      vec3 along = normalize(right - facing * dot(right, facing));
      vec3 above = cross(facing, along);
      vec3 across = along * turn.x + above * turn.y;
      vec3 upwards = above * turn.x - along * turn.y;
      facing = normalize(facing * max(bump.z, 0.001) + across * bump.x + upwards * bump.y);
    #endif
  }

  void main() {
    Look it = look;
    vec3 facing = normalize(worldNormal);
    #ifdef PICTURES
      readPictures(it, facing);
    #endif
    gl_FragColor = shine(it, facing, normalize(toEye));
  }
`;

/** The shorter side of the picture fills the ball, and the longer one is cut off. */
function placeOf({ aspect = 1, turn = 0, share = 1 }: SamplePictures) {
  return {
    share: {
      value: new Vector2(Math.min(1, 1 / aspect), Math.min(1, aspect)).multiplyScalar(share),
    },
    turn: { value: new Vector2(Math.cos(turn), Math.sin(turn)) },
  };
}

/** All that belong together; the first one draws the others. */
function createMaterials(
  look: SampleLook,
  light: RoomLight,
  pictures: SamplePictures = {},
): [ShaderMaterial, ...ShaderMaterial[]] {
  const glow = new Color(look.glowColor ?? look.color).multiplyScalar(look.glow);
  const uniforms = {
    ...light.uniforms,
    look: { value: { ...look, color: new Color(look.color), glow } },
    ...Object.fromEntries(kinds.map((it) => [`${it}Picture`, { value: pictures[it] ?? null }])),
    ...placeOf(pictures),
  };
  const shown = kinds.filter((it) => pictures[it]);
  const known = shown.map((it) => [`${it.toUpperCase()}_PICTURE`, true] as const);
  const given = { ...(shown.length > 0 && { PICTURES: true }), ...Object.fromEntries(known) };
  const create = (defines: Record<string, boolean>) =>
    new ShaderMaterial({
      ...{ uniforms, defines: { ...given, ...defines } },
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
  draw(look: SampleLook, side: number, pictures?: SamplePictures): Uint8Array;
  dispose(): void;
}

export function createSampler(renderer: WebGLRenderer, light: RoomLight): Sampler {
  const ball = new SphereGeometry(1, 64, 48);
  const box = new BoxGeometry(0.75, 0.75, 0.75);
  const [insideMaterial] = createMaterials(inside, light);
  // All of them live until the end: Three.js forgets a program that no material uses.
  const materials: ShaderMaterial[] = [];
  return {
    draw(look, side, pictures) {
      const [material, ...more] = createMaterials(look, light, pictures);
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
