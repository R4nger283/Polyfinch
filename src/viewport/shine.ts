/** How the light of the studio (`room.ts`) falls on a material: for the shaders of surfaces. */
import {
  CubeTexture,
  CustomBlending,
  DataTexture,
  LinearFilter,
  LinearMipmapLinearFilter,
  NoColorSpace,
  OneFactor,
  RGBFormat,
  SrcAlphaFactor,
  SrcColorFactor,
  UnsignedInt5999Type,
  Vector3,
  ZeroFactor,
  type ShaderMaterial,
} from 'three';

import { createRoom, packed, ROOM_SIZES } from './room';

export interface RoomLight {
  /** What `SHINE_SHADER` needs; the same for all materials. */
  uniforms: {
    room: { value: CubeTexture };
    roomGlow: { value: Vector3[] };
  };
  dispose(): void;
}

/** It takes about 130 KB of the graphics card. */
export function createRoomLight(): RoomLight {
  const { levels, glow } = createRoom();
  const [sharpest = [], ...blurred] = levels.map((picture, level) => {
    const size = ROOM_SIZES[level] ?? 1;
    return Array.from({ length: 6 }, (_, side) => {
      const words = new Uint32Array(size * size);
      for (let index = 0; index < words.length; index += 1) {
        const at = (side * words.length + index) * 3;
        words[index] = packed(picture[at] ?? 0, picture[at + 1] ?? 0, picture[at + 2] ?? 0);
      }
      return new DataTexture(words, size, size, RGBFormat, UnsignedInt5999Type);
    });
  });
  const room = new CubeTexture(sharpest as unknown as HTMLImageElement[]);
  // For a cube Three.js wants the smaller copies like this, whatever its types say.
  room.mipmaps = blurred.map((image) => ({ image })) as unknown as typeof room.mipmaps;
  room.format = RGBFormat;
  room.type = UnsignedInt5999Type;
  room.colorSpace = NoColorSpace;
  room.minFilter = LinearMipmapLinearFilter;
  room.magFilter = LinearFilter;
  room.generateMipmaps = false;
  room.needsUpdate = true;
  return {
    uniforms: {
      room: { value: room },
      roomGlow: { value: glow.map((color) => new Vector3(...color)) },
    },
    dispose() {
      room.dispose();
    },
  };
}

/**
 * For a fragment shader. All colours that go in are linear (`Color.setStyle` makes them so); what
 * comes out is ready for the screen. A material that one sees through is drawn twice (`drawAsGlass`):
 * with `ONLY_DYE` comes out how much is left of each colour behind it, without it what is added.
 */
export const SHINE_SHADER = /* glsl */ `
  uniform samplerCube room;
  uniform vec3 roomGlow[9];

  struct Look {
    vec3 color;
    float metallic;
    float roughness;
    /** The light that it gives off itself. */
    vec3 glow;
    float transparency;
  };

  /** All light that falls on a surface that looks this way (room.ts, glow). */
  vec3 lightOn(vec3 n) {
    return roomGlow[0] + roomGlow[1] * n.x + roomGlow[2] * n.y + roomGlow[3] * n.z
      + roomGlow[4] * (n.x * n.y) + roomGlow[5] * (n.y * n.z)
      + roomGlow[6] * (3.0 * n.z * n.z - 1.0) + roomGlow[7] * (n.x * n.z)
      + roomGlow[8] * (n.x * n.x - n.y * n.y);
  }

  /** What a surface of this roughness sees in this direction. */
  vec3 seenInRoom(vec3 way, float roughness) {
    return textureLod(room, way, roughness * ${String(ROOM_SIZES.length - 1)}.0).rgb;
  }

  /**
   * Linear light to the numbers of the screen. What is brighter than the screen can be is squeezed
   * into its last quarter and gets paler; all other colours stay what they are (the "Neutral" curve
   * of Khronos).
   */
  vec3 onScreen(vec3 light) {
    float least = min(light.r, min(light.g, light.b));
    light -= least < 0.08 ? least - 6.25 * least * least : 0.04;
    float most = max(light.r, max(light.g, light.b));
    if (most > 0.76) {
      float squeezed = 1.0 - 0.0576 / (most - 0.52);
      light *= squeezed / most;
      light = mix(vec3(squeezed), light, 1.0 / (0.15 * (most - squeezed) + 1.0));
    }
    return mix(
      light * 12.92,
      1.055 * pow(max(light, vec3(0.0031308)), vec3(1.0 / 2.4)) - 0.055,
      step(0.0031308, light)
    );
  }

  /** Both directions have the length 1: the one the surface looks, and the one to the eye. */
  vec4 shine(Look look, vec3 facing, vec3 toEye) {
    // Seen from afar, a small round edge mirrors half of the studio in one pixel and would glitter.
    vec3 across = dFdx(facing);
    vec3 along = dFdy(facing);
    float alpha = max(look.roughness * look.roughness, 0.002);
    alpha = sqrt(alpha * alpha + min(0.5 * (dot(across, across) + dot(along, along)), 0.18));
    float roughness = min(sqrt(alpha), 1.0);

    float steep = clamp(dot(facing, toEye), 0.0, 1.0);
    vec3 mirrored = reflect(-toEye, facing);
    // Something dull rather scatters straight ahead than where a mirror would send the light.
    mirrored = mix(mirrored, facing, alpha * alpha);
    vec3 reflection = seenInRoom(mirrored, roughness);
    vec3 light = lightOn(facing);

    // How much is mirrored: seen at a flat angle even a dull thing is a mirror. An approximation by
    // Brian Karis; x is a part of the colour, y is white.
    vec4 r = roughness * vec4(-1.0, -0.0275, -0.572, 0.022) + vec4(1.0, 0.0425, 1.04, -0.04);
    float a = min(r.x * r.x, exp2(-9.28 * steep)) * r.x + r.y;
    vec2 part = vec2(-1.04, 1.04) * a + r.zw;
    vec3 straight = mix(vec3(0.04), look.color, look.metallic);
    vec3 once = straight * part.x + part.y;
    // The rest is mirrored more than once before it gets out; else rough metal would be too dark
    // (Carmelo Fdez-Aguera).
    float lost = 1.0 - (part.x + part.y);
    vec3 often = straight + (1.0 - straight) / 21.0;
    vec3 again = once * often / (1.0 - lost * often) * lost;
    vec3 mirror = once * reflection + again * light + look.glow;
    vec3 body = look.color * (1.0 - look.metallic) * (1.0 - once - again) * light;
    vec3 solid = onScreen(mirror + body);
    #ifndef SEEN_THROUGH
      return vec4(solid, 1.0);
    #else
      // Glass keeps its reflections; only its body gives way to what is behind it. A part of that
      // is always the studio, or in front of a dark background no glass would show its colour.
      // Without a colour there is nothing to show.
      vec3 color = onScreen(look.color);
      float most = max(color.r, max(color.g, color.b));
      float least = min(color.r, min(color.g, color.b));
      float share = 0.8 - 0.15 * (most - least) / max(most, 0.001);
      vec3 passing = color * (1.0 - once - again);
      float left = share * dot(passing, vec3(1.0 / 3.0));
      #ifdef ONLY_DYE
        return look.transparency * vec4(share * passing, left);
      #else
        vec3 behind = onScreen(seenInRoom(refract(-toEye, facing, 0.67), max(roughness, 0.3)));
        vec4 glass = vec4(onScreen(mirror) + (1.0 - share) * passing * behind, 1.0 - left);
        return mix(vec4(solid, 1.0), glass, look.transparency);
      #endif
    #endif
  }
`;

/**
 * Coloured glass takes more of one colour than of another from what is behind it, and adds its
 * reflections. Blending does one of the two at a time: whatever `glass` draws, `dye` draws just
 * before. Both have the same shader with `SEEN_THROUGH`, and `dye` also `ONLY_DYE`.
 */
export function drawAsGlass(glass: ShaderMaterial, dye: ShaderMaterial): void {
  const both = { transparent: true, blending: CustomBlending };
  Object.assign(glass, both, { blendSrc: OneFactor, blendDst: OneFactor });
  Object.assign(dye, both, { blendSrc: ZeroFactor, blendDst: SrcColorFactor });
  // The opacity of the whole picture, for pictures without a background.
  Object.assign(dye, { blendSrcAlpha: ZeroFactor, blendDstAlpha: SrcAlphaFactor });
  dye.uniforms = glass.uniforms;
  glass.onBeforeRender = (renderer, scene, eye, geometry, object, group) => {
    renderer.renderBufferDirect(eye, scene, geometry, dye, object, group as never);
  };
}
