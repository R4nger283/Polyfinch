import {
  Color,
  Matrix4,
  PerspectiveCamera,
  Vector3,
  WebGLRenderTarget,
  type Camera,
  type WebGLRenderer,
} from 'three';

import {
  cameraBasis,
  clipPlanes,
  DEFAULT_CAMERA,
  eyePosition,
  FIELD_OF_VIEW,
  frameBounds,
  type Bounds,
} from './camera';
import type { CameraState } from './types';

/** Kept, because the eye is placed for every frame. */
const axes = { right: new Vector3(), up: new Vector3(), back: new Vector3() };
const rotation = new Matrix4();

/** The only spot where our axes meet Three.js. */
export function placeAt(eye: Camera, camera: CameraState): void {
  const { right, up, back } = cameraBasis(camera);
  rotation.makeBasis(axes.right.set(...right), axes.up.set(...up), axes.back.set(...back));
  // Not `eye.matrix` directly: Three.js would keep the old world matrix and draw an empty view.
  eye.quaternion.setFromRotationMatrix(rotation);
  eye.position.set(...eyePosition(camera));
}

/**
 * The pixels of a picture that never gets to the screen: everything in `bounds` as it is seen from
 * the usual side. Where nothing is drawn one sees through it. The rows begin at the bottom, and the
 * colours are premultiplied.
 */
export function drawAlone(
  renderer: WebGLRenderer,
  side: number,
  bounds: Bounds,
  draw: (eye: Camera) => void,
): Uint8Array {
  const camera = frameBounds(DEFAULT_CAMERA, bounds, 1);
  const eye = new PerspectiveCamera((FIELD_OF_VIEW * 180) / Math.PI, 1);
  placeAt(eye, camera);
  Object.assign(eye, clipPlanes(camera, bounds, 0));
  eye.updateProjectionMatrix();

  const target = new WebGLRenderTarget(side, side, { samples: 4 });
  const [color, alpha] = [renderer.getClearColor(new Color()), renderer.getClearAlpha()];
  const pixels = new Uint8Array(side * side * 4);
  try {
    renderer.setRenderTarget(target);
    renderer.setClearColor(0, 0);
    draw(eye);
    renderer.readRenderTargetPixels(target, 0, 0, side, side, pixels);
  } finally {
    renderer.setRenderTarget(null);
    renderer.setClearColor(color, alpha);
    target.dispose();
  }
  return pixels;
}

/** Null when the browser cannot draw it. */
export async function toPng(pixels: Uint8Array, side: number): Promise<Uint8Array | null> {
  const canvas = document.createElement('canvas');
  const context = canvas.getContext('2d');
  if (!context) return null;
  canvas.width = side;
  canvas.height = side;
  const image = context.createImageData(side, side);
  image.data.set(upright(pixels, side));
  context.putImageData(image, 0, 0);
  const png = await new Promise<Blob | null>((resolve) => {
    canvas.toBlob(resolve, 'image/png');
  });
  return png && new Uint8Array(await png.arrayBuffer());
}

/** The upper row first, and the colours as they are without their transparency. */
export function upright(pixels: Uint8Array, side: number): Uint8ClampedArray<ArrayBuffer> {
  const result = new Uint8ClampedArray(pixels.length);
  const row = side * 4;
  for (let from = 0; from < pixels.length; from += 4) {
    const alpha = pixels[from + 3] ?? 0;
    if (alpha === 0) continue;
    const to = pixels.length - row * (Math.floor(from / row) + 1) + (from % row);
    for (let part = 0; part < 3; part += 1) {
      result[to + part] = ((pixels[from + part] ?? 0) * 255) / alpha;
    }
    result[to + 3] = alpha;
  }
  return result;
}
