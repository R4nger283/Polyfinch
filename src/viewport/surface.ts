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
  CAGE_LAYER,
  EDGE_LAYER,
  FRONT_LAYER,
  GLASS_LAYER,
  GRID_LAYER,
  PICTURE_LAYER,
  RESHAPED_LAYER,
  RESULT_LAYER,
  SURFACE_LAYER,
} from './layers';
import type { MirrorMaterials } from './mirror';
import {
  createPaints,
  LINEAR_SHADER,
  PAINT_SHADER,
  PICTURE_SHADER,
  PLAIN,
  TRAIT_SHADER,
  type Paints,
} from './paints';
import type { PictureCards } from './pictures';
import { createRoomLight, drawAsGlass, SHINE_SHADER, type RoomLight } from './shine';
import { FIRST_LARGE, type TextureStacks } from './textures';
import type { ViewportTheme } from './theme';
import { isSeenThrough, type Shading } from './types';

/**
 * Solid view: one draw call shows both sides, the inside in its own colour (reversed-face warning).
 *
 * The light is fixed to the world and gives all six axis directions a different brightness, so
 * neighbouring faces of a box never look the same. It is applied to the sRGB numbers on purpose:
 * equal steps there also look equal.
 *
 * With `SHINY` the same surface lies in the light of the studio (material view). What one sees through
 * is left out there, and drawn afterwards by the same shader with `SEEN_THROUGH`.
 *
 * `PICTURES` is only there while something shows a picture, in all modes that show colours, and
 * with it `SMALL` or `LARGE` or both, for the stacks that there are. `MAPS` is there with `SHINY`,
 * if some of them say how rough, metallic, bumpy or bright a place is.
 *
 * `PAINTED` is there while something is painted by hand. The paint lies on the colour of the
 * material, and below the picture, which colours both. Paint is mixed as light, like in the core
 * (`coat.rs`), with each colour counting as much as it covers.
 */
const VERTEX_SHADER = /* glsl */ `
  uniform vec3 surfaceColor;
  /** Where the colours of this object begin; each of a batch has its own. */
  uniform float firstPaint;
  varying vec3 worldNormal;
  varying vec3 surface;
  ${PAINT_SHADER}
  ${LINEAR_SHADER}
  #ifdef PAINTED
    /** Red, green, blue and how much it covers. */
    attribute vec4 coat;
    varying vec4 paint;
  #endif
  #ifdef PICTURES
    ${PICTURE_SHADER}
    varying vec3 inPicture;
  #endif
  #ifdef SHINY
    ${TRAIT_SHADER}
    varying vec3 traits;
    varying vec3 glow;
    varying vec3 toEye;
  #endif
  #ifdef MAPS
    varying vec4 mapLayers;
    varying vec3 place3D;
  #endif

  void main() {
    // Objects of the same shape are drawn in one go, each with a place of its own. The matrix of
    // the model only moves all of them (batches.ts).
    #ifdef USE_INSTANCING
      mat4 place = instanceMatrix;
    #else
      mat4 place = modelMatrix;
    #endif
    // The object may be stretched differently along its axes: then normals need the inverse.
    mat3 turnAndStretch = mat3(place);
    vec3 stretchSquared = vec3(
      dot(turnAndStretch[0], turnAndStretch[0]),
      dot(turnAndStretch[1], turnAndStretch[1]),
      dot(turnAndStretch[2], turnAndStretch[2])
    );
    worldNormal = normalize(turnAndStretch * (normal / stretchSquared));
    #ifdef USE_INSTANCING_COLOR
      float first = instanceColor.x;
    #else
      float first = firstPaint;
    #endif
    surface = ownColor(first, surfaceColor);
    #ifdef PAINTED
      paint = vec4(toLinear(coat.rgb) * coat.a, coat.a);
    #endif
    #ifdef PICTURES
      inPicture = vec3(inPictureOf(first, uv), layerOf(first));
    #endif
    #ifdef USE_INSTANCING
      vec3 fromEye = (modelViewMatrix * (place * vec4(position, 1.0))).xyz;
      vec3 seenNormal = mat3(viewMatrix) * worldNormal;
    #else
      vec3 fromEye = (modelViewMatrix * vec4(position, 1.0)).xyz;
      vec3 seenNormal = normalMatrix * normal;
    #endif
    #ifdef SHINY
      surface = toLinear(surface);
      traits = ownTraits(first);
      glow = ownGlow(first);
      // In the flat view everything is seen from the same direction.
      toEye = (isOrthographic ? vec3(0.0, 0.0, 1.0) : -fromEye) * mat3(viewMatrix);
    #endif
    #ifdef MAPS
      mapLayers = mapsOf(first);
      place3D = fromEye * mat3(viewMatrix);
    #endif
    // A face turned away touches the outline of a closed shape at the same depth as the face in
    // front of it, and specks of the warning colour would shine through. Moving it a little along
    // the line of sight changes its depth but not its place on the screen. (The software renderer
    // of headless Chromium still leaves a few faint specks; graphics cards do not.)
    // In the flat view all lines of sight are parallel; there the picture height gives the scale.
    vec3 sight = isOrthographic ? vec3(0.0, 0.0, -2.7 / projectionMatrix[1][1]) : fromEye;
    if (dot(seenNormal, sight) > 0.0) fromEye += sight * 0.0005;
    gl_Position = projectionMatrix * vec4(fromEye, 1.0);
  }
`;

/** For everything that has one colour and no light. */
export const ONLY_PLACE_SHADER = /* glsl */ `
  void main() {
    #ifdef USE_INSTANCING
      gl_Position = projectionMatrix * modelViewMatrix * (instanceMatrix * vec4(position, 1.0));
    #else
      gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
    #endif
  }
`;

const FRAGMENT_SHADER = /* glsl */ `
  uniform vec3 backfaceColor;
  uniform float opacity;
  uniform bool onlyReversed;
  /** Width of a stripe in pixels of the screen; 0 for none. */
  uniform float stripes;
  varying vec3 worldNormal;
  varying vec3 surface;
  ${LINEAR_SHADER}
  #ifdef PAINTED
    varying vec4 paint;

    vec3 withPaint(vec3 below) {
      if (paint.a <= 0.0) return below;
      #ifdef SHINY
        return below * (1.0 - paint.a) + paint.rgb;
      #else
        return toScreen(toLinear(below) * (1.0 - paint.a) + paint.rgb);
      #endif
    }
  #endif
  #ifdef SHINY
    varying vec3 traits;
    varying vec3 glow;
    varying vec3 toEye;
    ${SHINE_SHADER}
  #endif
  #ifdef PICTURES
    uniform highp sampler2DArray pictures;
    uniform highp sampler2DArray largePictures;
    const float FIRST_LARGE = ${String(FIRST_LARGE)}.0;
    /** Where in the picture, and which one; below 0 if there is none. */
    varying vec3 inPicture;

    /** This picture here; how much further on it is in the next pixels has to be known. */
    vec4 inkOf(float layer, vec2 across, vec2 along) {
      #ifdef LARGE
        #ifdef SMALL
          if (layer < FIRST_LARGE - 0.5)
            return textureGrad(pictures, vec3(inPicture.xy, layer), across, along);
        #endif
        return textureGrad(largePictures, vec3(inPicture.xy, layer - FIRST_LARGE), across, along);
      #else
        return textureGrad(pictures, vec3(inPicture.xy, layer), across, along);
      #endif
    }

    /** What is left of a white surface under the picture. Where that lets through, all of it. */
    vec3 throughPicture() {
      // Always read, because the size of a pixel is only known outside of conditions.
      #if defined(SMALL) && defined(LARGE)
        vec4 ink = inkOf(max(inPicture.z, 0.0), dFdx(inPicture.xy), dFdy(inPicture.xy));
      #elif defined(LARGE)
        vec4 ink = texture(largePictures, vec3(inPicture.xy, max(inPicture.z - FIRST_LARGE, 0.0)));
      #else
        vec4 ink = texture(pictures, vec3(inPicture.xy, max(inPicture.z, 0.0)));
      #endif
      vec3 left = inPicture.z < -0.5 ? vec3(1.0) : ink.rgb + 1.0 - ink.a;
      #ifdef SHINY
        return toLinear(left);
      #else
        return left;
      #endif
    }
  #endif
  #ifdef MAPS
    /** For roughness, metal, bumps and its own light: which picture that is; below 0 for none. */
    varying vec4 mapLayers;
    /** From the eye, along the axes of the world. */
    varying vec3 place3D;

    /** Changes the look as the further pictures say, and the way that the surface faces. */
    void readMaps(inout Look look, inout vec3 facing) {
      // Outside of conditions, like the size of a pixel above.
      vec2 across = dFdx(inPicture.xy);
      vec2 along = dFdy(inPicture.xy);
      vec3 toRight = dFdx(place3D);
      vec3 toTop = dFdy(place3D);
      #define IN_MAP(layer) inkOf(layer, across, along).rgb
      if (mapLayers.x > -0.5) look.roughness *= IN_MAP(mapLayers.x).g;
      if (mapLayers.y > -0.5) look.metallic *= IN_MAP(mapLayers.y).b;
      if (mapLayers.w > -0.5) look.glow *= toLinear(IN_MAP(mapLayers.w));
      if (mapLayers.z < -0.5) return;
      vec3 bump = IN_MAP(mapLayers.z) * 2.0 - 1.0;
      // The two sides of the picture on the surface, found from how both change from one pixel to
      // the next (C. Schueler, "Normal Mapping Without Precomputed Tangents").
      vec3 a = cross(toTop, facing);
      vec3 b = cross(facing, toRight);
      vec3 pictureRight = a * across.x + b * along.x;
      vec3 pictureDown = a * across.y + b * along.y;
      float longest = max(dot(pictureRight, pictureRight), dot(pictureDown, pictureDown));
      // Somewhere the picture is only a line.
      if (longest <= 0.0) return;
      vec3 aside = (pictureRight * bump.x - pictureDown * bump.y) * inversesqrt(longest);
      facing = normalize(facing * max(bump.z, 0.001) + aside);
    }
  #endif

  void main() {
    if (onlyReversed && gl_FrontFacing) discard;
    vec3 seen = surface;
    #ifdef PAINTED
      seen = withPaint(seen);
    #endif
    #ifdef PICTURES
      seen *= throughPicture();
    #endif
    #ifdef SHINY
      #ifdef SEEN_THROUGH
        if (!gl_FrontFacing || traits.z == 0.0) discard;
      #else
        if (traits.z > 0.0) discard;
      #endif
      if (gl_FrontFacing) {
        Look look = Look(seen, traits.x, traits.y, glow, traits.z);
        vec3 facing = normalize(worldNormal);
        #ifdef MAPS
          readMaps(look, facing);
        #endif
        gl_FragColor = shine(look, facing, normalize(toEye));
        return;
      }
    #endif
    vec3 facing = normalize(worldNormal) * (gl_FrontFacing ? 1.0 : -1.0);
    // Top 1.00, front 0.86, right 0.76, left 0.64, back 0.54, bottom 0.40.
    float brightness = 0.7 + dot(facing, vec3(0.06, -0.16, 0.3));
    // Seen through, the inside of everything is visible and no warning.
    bool isWarning = !gl_FrontFacing && opacity == 1.0;
    gl_FragColor = vec4((isWarning ? backfaceColor : seen) * brightness, opacity);
    if (stripes > 0.0) {
      bool isDark = mod(gl_FragCoord.x + gl_FragCoord.y, 2.0 * stripes) < stripes;
      // What lies inside is seen through it, and its far side more faintly than the near one.
      gl_FragColor.rgb *= isDark ? 0.35 : 1.0;
      gl_FragColor.a *= (isDark ? 1.0 : 0.45) * (gl_FrontFacing ? 1.0 : 0.5);
    }
  }
`;

const GLASS_OPACITY = 0.3;
const XRAY_EDGE_OPACITY = 0.55;
/** What effects make of the object that is being edited must not hide it or look like it. */
const RESULT_OPACITY = 0.4;
const RESULT_EDGE_OPACITY = 0.3;
const TOOL_OPACITY = 0.8;
/** In CSS pixels. */
const STRIPE_WIDTH = 5;

/** Draws the scene in one of the view modes. */
export interface SceneShading {
  /** For the objects. The lines around their faces are drawn in all modes but the solid one. */
  materials: MirrorMaterials;
  /** The colours that they draw with. */
  paints: Paints;
  draw(
    renderer: WebGLRenderer,
    scene: Scene,
    eye: Camera,
    shading: Shading,
    pictures: Pick<PictureCards, 'shows'>,
    shown: {
      /** Whether the depth that stays behind is that of the cage around a reshaped object. */
      hasCage: boolean;
      /** Whether there is something on the layer for glass. */
      hasGlass: boolean;
      /** Whether something is painted by hand. */
      hasPaint: boolean;
    },
  ): void;
  setTheme(theme: ViewportTheme): void;
  dispose(): void;
}

export function createSceneShading(
  theme: ViewportTheme,
  textures: Pick<TextureStacks, 'pictures' | 'largePictures' | 'layerOf'>,
): SceneShading {
  const paints = createPaints(textures.layerOf);
  const colors = {
    ...{ paints: paints.table, placements: paints.placements },
    ...{ pictures: textures.pictures, largePictures: textures.largePictures },
    surfaceColor: { value: theme.surface },
    backfaceColor: { value: theme.backface },
  };
  /** The light of the material view; made when somebody looks at it for the first time. */
  let light: RoomLight | null = null;
  const room = {
    room: { value: null as RoomLight['uniforms']['room']['value'] | null },
    roomGlow: { value: [] as RoomLight['uniforms']['roomGlow']['value'] },
  };
  const createSurface = ({ opacity = 1, onlyReversed = false, stripes = { value: 0 } } = {}) => {
    const material = new ShaderMaterial({
      uniforms: {
        ...room,
        ...{ ...colors, firstPaint: { value: PLAIN } },
        ...{ opacity: { value: opacity }, onlyReversed: { value: onlyReversed }, stripes },
      },
      vertexShader: VERTEX_SHADER,
      fragmentShader: FRAGMENT_SHADER,
      side: DoubleSide,
    });
    // Without these, a shape without slots or paint would read what another shader has left there.
    Object.assign(material.defaultAttributeValues, { slot: [0], coat: [0, 0, 0, 0] });
    return material;
  };
  const surface = createSurface();
  // Not the same material: Three.js would go back and forth between its two programs.
  const batchSurface = createSurface();
  const clear = createSurface();
  const dye = createSurface();
  for (const material of [clear, dye]) material.depthWrite = false;
  drawAsGlass(clear, dye);
  const depthOnly = createSurface();
  depthOnly.colorWrite = false;
  // Not `BackSide`: Three.js then swaps front and back, and `gl_FrontFacing` with them.
  const reversed = createSurface({ onlyReversed: true });
  const glass = createSurface({ opacity: GLASS_OPACITY });
  Object.assign(glass, { transparent: true, depthTest: false, depthWrite: false });
  const result = createSurface({ opacity: RESULT_OPACITY });
  // Where it lies on the object itself, that one is seen.
  Object.assign(result, { transparent: true, depthWrite: false });
  Object.assign(result, { polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 1 });
  const stripes = { value: STRIPE_WIDTH };
  const tool = createSurface({ opacity: TOOL_OPACITY, stripes });
  // The walls of a hole lie exactly on what cuts it, and are seen through the stripes.
  Object.assign(tool, { transparent: true, depthWrite: false });
  Object.assign(tool, { polygonOffset: true, polygonOffsetFactor: -1, polygonOffsetUnits: -1 });
  const edgeColor = { value: new Color() };
  const edgeOpacity = { value: 1 };
  const createEdges = (opacity: { value: number }) =>
    new ShaderMaterial({
      uniforms: { color: edgeColor, opacity },
      vertexShader: ONLY_PLACE_SHADER,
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
  const edges = createEdges(edgeOpacity);
  const batchEdges = createEdges(edgeOpacity);
  const resultEdges = createEdges({ value: RESULT_EDGE_OPACITY });

  function setTheme(next: ViewportTheme) {
    colors.surfaceColor.value = next.surface;
    colors.backfaceColor.value = next.backface;
    edgeColor.value = next.edge;
  }
  setTheme(theme);

  /** The materials stay the same; Three.js keeps the programs for all that there was. */
  function define(material: ShaderMaterial, names: readonly string[]) {
    const known = Object.keys(material.defines ?? {});
    if (known.join() === names.join()) return;
    material.defines = Object.fromEntries(names.map((name) => [name, true]));
    material.needsUpdate = true;
  }

  function prepare(isShiny: boolean, hasPaint: boolean) {
    if (isShiny && !light) {
      light = createRoomLight();
      room.room.value = light.uniforms.room.value;
      room.roomGlow.value = light.uniforms.roomGlow.value;
    }
    const small = textures.pictures.value ? ['SMALL'] : [];
    const large = textures.largePictures.value ? ['LARGE'] : [];
    const covered = paints.showsPictures() ? ['PICTURES', ...small, ...large] : [];
    const pictures = [...(hasPaint ? ['PAINTED'] : []), ...covered];
    const maps = isShiny && paints.showsMaps() ? ['MAPS'] : [];
    const shiny = isShiny ? ['SHINY', ...maps] : [];
    for (const material of [surface, batchSurface]) define(material, [...shiny, ...pictures]);
    for (const material of [glass, result, tool]) define(material, pictures);
    define(clear, ['SHINY', 'SEEN_THROUGH', ...maps, ...pictures]);
    define(dye, ['SHINY', 'SEEN_THROUGH', 'ONLY_DYE', ...maps, ...pictures]);
  }

  return {
    paints,
    materials: {
      ...{ surface, edges, batchSurface, batchEdges, clear },
      ...{ result, resultEdges, cage: depthOnly, tool },
    },
    draw(renderer, scene, eye, shading, pictures, { hasCage, hasGlass, hasPaint }) {
      const isShiny = shading === 'material';
      prepare(isShiny, hasPaint);
      stripes.value = STRIPE_WIDTH * renderer.getPixelRatio();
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
      if (!isSeenThrough(shading)) {
        for (const layer of [SURFACE_LAYER, RESULT_LAYER, RESHAPED_LAYER]) eye.layers.enable(layer);
        renderer.render(scene, eye);
        if (isShiny && hasGlass) {
          renderer.autoClear = false;
          eye.layers.set(GLASS_LAYER);
          renderer.render(scene, eye);
        }
        finish();
        if (hasCage) {
          renderer.clearDepth();
          renderer.autoClear = false;
          eye.layers.set(SURFACE_LAYER);
          eye.layers.enable(CAGE_LAYER);
          scene.overrideMaterial = depthOnly;
          renderer.render(scene, eye);
          scene.overrideMaterial = null;
          renderer.autoClear = true;
        }
        return;
      }
      renderer.render(scene, eye);
      renderer.autoClear = false;
      const pass = (material: ShaderMaterial) => {
        eye.layers.set(SURFACE_LAYER);
        eye.layers.enable(RESHAPED_LAYER);
        scene.overrideMaterial = material;
        renderer.render(scene, eye);
        scene.overrideMaterial = null;
      };
      // A reversed face warns in these modes as well, unless something stands in front of it:
      // the inside of a closed shape is no mistake.
      pass(depthOnly);
      pass(reversed);
      if (shading === 'xray') pass(glass);
      edgeOpacity.value = shading === 'xray' ? XRAY_EDGE_OPACITY : 1;
      eye.layers.set(EDGE_LAYER);
      renderer.render(scene, eye);
      finish();
    },
    setTheme,
    dispose() {
      paints.dispose();
      light?.dispose();
      const seenThrough = [clear, dye, glass, result, tool];
      const surfaces = [surface, batchSurface, depthOnly, reversed, ...seenThrough];
      const all = [...surfaces, edges, batchEdges, resultEdges];
      all.forEach((material) => {
        material.dispose();
      });
    },
  };
}
