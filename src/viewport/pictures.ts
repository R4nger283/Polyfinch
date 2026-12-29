import {
  BufferAttribute,
  BufferGeometry,
  DoubleSide,
  Group,
  Mesh,
  ShaderMaterial,
  Texture,
} from 'three';

import {
  CoreError,
  type Card,
  type CoreSession,
  type ImageDepth,
  type ImageId,
  type ImageInfo,
  type ObjectId,
  type ObjectInfo,
} from '../session';
import { BEHIND_LAYER, FRONT_LAYER, PICTURE_LAYER, SELECTED_LAYER } from './layers';
import type { ViewportTheme } from './theme';

/**
 * Longest side of a picture on the graphics card, in pixels. A photo near the limit of the core
 * would need 512 MB there; this is still more than a screen shows, and at most 85 MB.
 */
export const LONGEST_SIDE = 4096;

/** The texture holds premultiplied colours, so opacity changes all four numbers alike. */
const VERTEX_SHADER = /* glsl */ `
  varying vec2 place;

  void main() {
    place = uv;
    gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
  }
`;
const FRAGMENT_SHADER = /* glsl */ `
  uniform sampler2D picture;
  uniform float opacity;
  uniform bool mirrored;
  uniform bool isReady;
  uniform bool isDamaged;
  uniform vec3 emptyColor;
  uniform vec3 lineColor;
  // From the upper left corner of the picture to the lower right one.
  varying vec2 place;

  // How much of this pixel a line of two pixels covers, where the number given is 0.
  float line(float away) {
    return clamp(2.0 - abs(away) / fwidth(away), 0.0, 1.0);
  }

  void main() {
    if (isReady) {
      gl_FragColor = texture2D(picture, vec2(mirrored ? 1.0 - place.x : place.x, place.y));
    } else {
      // Not there yet: an empty card with a frame. Damaged: crossed out as well.
      vec2 beside = min(place, 1.0 - place);
      float drawn = max(line(beside.x), line(beside.y));
      if (isDamaged) drawn = max(drawn, max(line(place.x - place.y), line(place.x + place.y - 1.0)));
      gl_FragColor = vec4(mix(emptyColor, lineColor, drawn), 1.0);
    }
    gl_FragColor *= opacity;
    // What cannot be seen must not hide what stands behind it.
    if (gl_FragColor.a < 0.004) discard;
  }
`;

const LAYERS: Record<ImageDepth, number> = {
  behind: BEHIND_LAYER,
  scene: PICTURE_LAYER,
  front: FRONT_LAYER,
};

/** Turns the bytes of a file into pixels; the unit tests bring their own. */
type Decode = (bytes: Uint8Array<ArrayBuffer>, info: ImageInfo) => Promise<ImageBitmap>;

export interface PictureOptions {
  theme: ViewportTheme;
  /** What the graphics card can do. */
  limits: { maxTextureSize: number; getMaxAnisotropy(): number };
  /** A picture has arrived: `sync` and draw again. */
  onChange(): void;
  onProblem(error: CoreError): void;
  decode?: Decode;
}

/**
 * The reference pictures of the scene, as cards that show them in their own colours, without
 * light, from both sides. Like the meshes they can be cleared and rebuilt at any time.
 */
export interface PictureCards {
  group: Group;
  /**
   * Makes the cards equal to the objects that are pictures. `changedImages` are read again: after
   * undoing, the same id can stand for another picture.
   */
  sync(
    session: CoreSession,
    objects: readonly ObjectInfo[],
    changedImages: ReadonlySet<ImageId>,
  ): void;
  /** Whether a visible card is drawn at this depth. */
  shows(depth: ImageDepth): boolean;
  /** Whether a picture is still being read; `onChange` follows. */
  isLoading(): boolean;
  setTheme(theme: ViewportTheme): void;
  clear(): void;
}

interface Picture {
  state: 'loading' | 'ready' | 'damaged';
  texture: Texture | null;
  /** Frees the memory of a picture that never got to the graphics card. */
  close?: () => void;
}

interface ShownCard {
  mesh: Mesh<BufferGeometry, ShaderMaterial>;
  /** The measures that the geometry was made for. */
  measures: string;
}

type CardInfo = ObjectInfo & { image: Card };
const isCard = (object: ObjectInfo): object is CardInfo => object.image !== undefined;

export function createPictureCards(options: PictureOptions): PictureCards {
  const { limits } = options;
  const longest = Math.min(LONGEST_SIDE, limits.maxTextureSize);
  const decode =
    options.decode ?? ((bytes, info) => decodePicture(bytes, info, shrunk(info.pixels, longest)));
  const group = new Group();
  const cards = new Map<ObjectId, ShownCard>();
  /** One per picture of the core, however many cards show it. */
  const pictures = new Map<ImageId, Picture>();
  const depths = new Set<ImageDepth>();
  /** One after another: decoding takes far more memory than what is kept in the end. */
  let queue = Promise.resolve();
  const colors = {
    emptyColor: { value: options.theme.grid },
    lineColor: { value: options.theme.handle },
  };

  function dropPicture(id: ImageId) {
    const picture = pictures.get(id);
    pictures.delete(id);
    picture?.texture?.dispose();
    picture?.close?.();
  }

  function dropCard(id: ObjectId) {
    const card = cards.get(id);
    if (!card) return;
    cards.delete(id);
    group.remove(card.mesh);
    card.mesh.geometry.dispose();
    card.mesh.material.dispose();
  }

  function pictureOf(session: CoreSession, id: ImageId): Picture {
    const known = pictures.get(id);
    if (known) return known;
    const picture: Picture = { state: 'loading', texture: null };
    pictures.set(id, picture);
    queue = queue.then(() => load(session, id, picture));
    return picture;
  }

  /** Never rejects. Meanwhile the picture may have gone, or another one have taken its id. */
  async function load(session: CoreSession, id: ImageId, picture: Picture) {
    const isWanted = () => pictures.get(id) === picture;
    if (!isWanted()) return;
    try {
      const info = session.images().find((image) => image.id === id);
      // Removed since the last `sync`, so the next one drops it.
      if (!info) return;
      const bitmap = await decode(session.imageBytes(id), info);
      if (!isWanted()) {
        bitmap.close();
        return;
      }
      picture.texture = createTexture(bitmap, Math.min(8, limits.getMaxAnisotropy()));
      picture.close = () => {
        bitmap.close();
      };
      picture.state = 'ready';
    } catch (cause) {
      if (!isWanted()) return;
      picture.state = 'damaged';
      const problem = new CoreError('image.unreadable', 'error.image.unreadable');
      problem.cause = cause;
      options.onProblem(problem);
    }
    options.onChange();
  }

  function cardOf(object: CardInfo): ShownCard {
    const measures = [...object.localMin, ...object.localMax].join();
    const known = cards.get(object.id);
    if (known?.measures === measures) return known;
    // An id can come back for another object, like the ids of the pictures.
    dropCard(object.id);
    const mesh = new Mesh(createCardGeometry(object), createCardMaterial(colors));
    const card = { mesh, measures };
    cards.set(object.id, card);
    group.add(mesh);
    return card;
  }

  return {
    group,
    sync(session, objects, changedImages) {
      const wanted = objects.filter(isCard);
      const present = new Set(wanted.map(({ id }) => id));
      const used = new Set(wanted.map(({ image }) => image.image));
      for (const id of cards.keys()) if (!present.has(id)) dropCard(id);
      for (const id of pictures.keys()) {
        if (!used.has(id) || changedImages.has(id)) dropPicture(id);
      }
      depths.clear();
      for (const object of wanted) {
        const { mesh } = cardOf(object);
        const { look } = object.image;
        mesh.visible = object.visible;
        // A picture that nobody sees is not even read.
        if (!object.visible) continue;
        depths.add(look.depth);
        mesh.position.set(...object.transform.position);
        mesh.quaternion.set(...object.transform.rotation);
        mesh.scale.set(...object.transform.scale);
        mesh.layers.set(LAYERS[look.depth]);
        if (object.selected) mesh.layers.enable(SELECTED_LAYER);

        const { state, texture } = pictureOf(session, object.image.image);
        const { material } = mesh;
        const values = {
          ...{ picture: texture, isReady: state === 'ready', isDamaged: state === 'damaged' },
          ...{ opacity: look.opacity, mirrored: look.mirrored },
        };
        for (const [name, value] of Object.entries(values)) {
          const uniform = material.uniforms[name];
          if (uniform) uniform.value = value;
        }
        const isSolid = look.opacity === 1;
        material.depthTest = look.depth === 'scene';
        material.depthWrite = look.depth === 'scene' && isSolid;
        // A solid card hides the grid behind it, so it comes before the grid (order 0); through
        // a faint one the grid shines.
        mesh.renderOrder = isSolid ? -1 : 1;
      }
    },
    shows: (depth) => depths.has(depth),
    isLoading: () => [...pictures.values()].some(({ state }) => state === 'loading'),
    setTheme({ grid, handle }) {
      colors.emptyColor.value = grid;
      colors.lineColor.value = handle;
    },
    clear() {
      [...cards.keys()].forEach(dropCard);
      [...pictures.keys()].forEach(dropPicture);
      depths.clear();
    },
  };
}

/**
 * Not through an `<img>`, which the security policy of the app would refuse for bytes from
 * memory. A photo taken with the camera on its side comes out upright, as the core counts it.
 */
export function decodePicture(
  bytes: Uint8Array<ArrayBuffer>,
  { format }: ImageInfo,
  resize: ImageBitmapOptions,
): Promise<ImageBitmap> {
  return createImageBitmap(new Blob(format === 'png' ? withoutExif(bytes) : [bytes]), {
    imageOrientation: 'from-image',
    premultiplyAlpha: 'premultiply',
    ...resize,
  });
}

/**
 * The parts of a PNG file around its `eXIf` chunks. Browsers turn the picture by what is written
 * there. Other programs do not agree about it, and the core leaves it out: its measures would not
 * fit.
 */
export function withoutExif(png: Uint8Array<ArrayBuffer>): Uint8Array<ArrayBuffer>[] {
  const view = new DataView(png.buffer, png.byteOffset, png.byteLength);
  const parts = [];
  let begin = 0;
  // Behind the signature: length, name, contents and checksum, again and again.
  for (let at = 8; at + 12 <= png.length;) {
    const end = at + 12 + view.getUint32(at);
    if (view.getUint32(at + 4) === 0x65584966) {
      parts.push(png.subarray(begin, at));
      begin = end;
    }
    at = end;
  }
  return [...parts, png.subarray(begin)];
}

/** Empty for a picture that is small enough. */
export function shrunk([width, height]: readonly [number, number], longest: number) {
  const factor = longest / Math.max(width, height);
  if (factor >= 1) return {};
  const side = (pixels: number) => Math.max(1, Math.round(pixels * factor));
  // "medium" looks at every pixel; "high" is made for enlarging.
  return {
    ...{ resizeWidth: side(width), resizeHeight: side(height) },
    resizeQuality: 'medium' as const,
  };
}

function createTexture(bitmap: ImageBitmap, anisotropy: number): Texture {
  const texture = new Texture(bitmap);
  // The colours stay sRGB numbers, which the shader writes to the screen as they are.
  texture.flipY = false;
  texture.anisotropy = anisotropy;
  texture.needsUpdate = true;
  texture.onUpdate = () => {
    bitmap.close(); // The graphics card has it now.
  };
  return texture;
}

/** A card stands upright and faces -Y; the first row of the picture is its upper edge. */
function createCardGeometry({ localMin, localMax }: ObjectInfo): BufferGeometry {
  const [left, y, bottom] = localMin;
  const [right, , top] = localMax;
  const corners = [left, y, bottom, right, y, bottom, right, y, top, left, y, top];
  const geometry = new BufferGeometry();
  geometry.setAttribute('position', new BufferAttribute(new Float32Array(corners), 3));
  geometry.setAttribute('uv', new BufferAttribute(new Float32Array([0, 1, 1, 1, 1, 0, 0, 0]), 2));
  geometry.setIndex([0, 1, 2, 0, 2, 3]);
  return geometry;
}

function createCardMaterial(colors: ShaderMaterial['uniforms']): ShaderMaterial {
  return new ShaderMaterial({
    uniforms: {
      ...colors,
      ...{ picture: { value: null }, isReady: { value: false }, isDamaged: { value: false } },
      ...{ opacity: { value: 1 }, mirrored: { value: false } },
    },
    vertexShader: VERTEX_SHADER,
    fragmentShader: FRAGMENT_SHADER,
    side: DoubleSide,
    transparent: true,
    premultipliedAlpha: true,
  });
}
