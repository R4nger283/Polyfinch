/** Draws the surface of the edited object flat over its picture, and lets it be moved there. */
import type { CoreSession, FlatInfo, ImageId, Texture } from '../../session';
import { decodePicture } from '../../viewport';
import { attempt } from '../tools/runTool';
import {
  around,
  fits,
  gripAt,
  gripsOf,
  lookAt,
  toCanvas,
  toPicture,
  transformed,
  zoomed,
  type CanvasSize,
  type DragKind,
  type Look,
  type Spot,
} from './flat';
import { flatShapes } from './flatShapes';

export interface FlatEditor {
  /** Draws again although nothing has changed in the document, e.g. in other colours. */
  redraw(): void;
  /** Everything in sight. */
  showAll(): void;
  dispose(): void;
}

/** Larger than the canvas ever is on a screen with fine pixels. */
const MOST_PIXELS = 1024;
/** So far the mouse may move while a button is clicked. */
const CLICK_PIXELS = 3;
/** One press of an arrow key. */
const KEY_PIXELS = 4;
const TURN = 2 * Math.PI;

const arrows: Partial<Record<string, Spot>> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, 1],
  ArrowDown: [0, -1],
};

interface Drag {
  kind: DragKind | 'pan';
  pointer: number;
  /** On the canvas and in the picture. */
  from: Spot;
  start: Spot;
  look: Look;
  box: FlatInfo['selected'];
  hasMoved: boolean;
  /** It began on faces that were selected: a click chooses what lies below them. */
  isOnSelected: boolean;
}

/** The picture on what is selected, or on the first part that has one. */
function textureOf(session: CoreSession): Texture | null {
  const used = session.editInfo()?.materials ?? [];
  const looks = session.materials().filter(({ id }) => used.includes(id));
  return looks.find(({ look }) => look.texture)?.look.texture ?? null;
}

export function createFlatEditor(canvas: HTMLCanvasElement, session: CoreSession): FlatEditor {
  const context = canvas.getContext('2d');
  let look: Look | null = null;
  /** Of which object, and in which layout, that is. */
  let shown = '';
  let drag: Drag | null = null;
  /** So far the arrow keys have moved what is selected since one was pressed. */
  let nudge: [number, number] | null = null;
  let frame = 0;
  let picture: { id: ImageId; bitmap: ImageBitmap | null } | null = null;
  let isGone = false;

  const sizeOf = (): CanvasSize => ({ width: canvas.clientWidth, height: canvas.clientHeight });
  const spotOf = (event: MouseEvent): Spot => {
    const { left, top } = canvas.getBoundingClientRect();
    return [event.clientX - left, event.clientY - top];
  };

  const dropPicture = () => {
    picture?.bitmap?.close();
    picture = null;
  };
  /** Loads it the first time; the canvas is drawn again when it is there. */
  const bitmapOf = (id: ImageId): ImageBitmap | null => {
    if (picture?.id === id) return picture.bitmap;
    dropPicture();
    const info = session.images().find((image) => image.id === id);
    if (!info) return null;
    const mine: { id: ImageId; bitmap: ImageBitmap | null } = { id, bitmap: null };
    picture = mine;
    const share = Math.min(MOST_PIXELS / Math.max(...info.pixels), 1);
    const [resizeWidth, resizeHeight] = info.pixels.map((side) =>
      Math.max(Math.round(side * share), 1),
    );
    decodePicture(session.imageBytes(id), info, {
      ...{ resizeWidth, resizeHeight, resizeQuality: 'medium' },
    }).then(
      (bitmap) => {
        if (picture !== mine || isGone) {
          bitmap.close();
          return;
        }
        mine.bitmap = bitmap;
        redraw();
      },
      // A damaged one shows as nothing here; the 3D view says so.
      () => undefined,
    );
    return null;
  };

  function drawPicture(
    canvasContext: CanvasRenderingContext2D,
    { size, turn, shift, image }: Texture,
    base: DOMMatrix,
    area: CanvasSize,
  ) {
    const bitmap = bitmapOf(image);
    const pattern = bitmap && canvasContext.createPattern(bitmap, 'repeat');
    if (!pattern) return;
    const [width, height] = size;
    const tile = base
      .translate(...shift)
      .rotate((turn * 360) / TURN)
      .scale(width, height);
    // From the upper left corner of the file, downwards.
    pattern.setTransform(tile.translate(-0.5, 0.5).scale(1 / bitmap.width, -1 / bitmap.height));
    canvasContext.fillStyle = pattern;
    // Where it begins anew it is only a hint.
    canvasContext.globalAlpha = 0.3;
    canvasContext.fillRect(0, 0, area.width, area.height);
    canvasContext.globalAlpha = 1;
    const once = new Path2D();
    const square = new Path2D();
    square.rect(-0.5, -0.5, 1, 1);
    once.addPath(square, tile);
    canvasContext.fill(once);
  }

  function draw() {
    frame = 0;
    const size = sizeOf();
    if (!context || size.width === 0 || size.height === 0) return;
    const dense = window.devicePixelRatio || 1;
    const [width, height] = [size.width, size.height].map((side) => Math.round(side * dense)) as [
      number,
      number,
    ];
    if (canvas.width !== width || canvas.height !== height)
      Object.assign(canvas, { width, height });
    context.setTransform(dense, 0, 0, dense, 0, 0);
    context.clearRect(0, 0, size.width, size.height);
    const edited = session.editInfo();
    const shapes = flatShapes(session);
    if (!edited || !shapes?.info.layout || !shapes.info.bounds) return;
    const { info } = shapes;
    const isSquare = info.layout === 'square';
    const wanted = `${String(edited.object)} ${info.layout}`;
    if (!look || (shown !== wanted && !drag)) {
      const all = around(shapes.info.bounds, isSquare);
      // One that was only moved by hand stays where it is on the screen.
      if (!look || !fits(all, look, size)) look = lookAt(all, size);
      shown = wanted;
    }
    const styles = getComputedStyle(canvas);
    const color = (name: string) => styles.getPropertyValue(`--viewport-${name}`).trim();
    const { scale, middle } = look;
    const base = new DOMMatrix([
      ...[scale, 0, 0, -scale],
      ...[size.width / 2 - middle[0] * scale, size.height / 2 + middle[1] * scale],
    ]);

    const texture = textureOf(session);
    if (texture) drawPicture(context, texture, base, size);
    context.save();
    context.transform(base.a, base.b, base.c, base.d, base.e, base.f);
    const stroke = (path: Path2D, name: string, pixels: number, alpha = 1) => {
      context.globalAlpha = alpha;
      context.strokeStyle = color(name);
      context.lineWidth = pixels / scale;
      context.stroke(path);
    };
    context.lineJoin = 'round';
    if (isSquare) {
      const square = new Path2D();
      square.rect(0, 0, 1, 1);
      stroke(square, 'handle', 1);
    }
    // Dark and light, so that they can be seen on every picture.
    stroke(shapes.outlines, 'bg', 4, 0.7);
    stroke(shapes.lines, 'cage', 1, 0.8);
    stroke(shapes.outlines, 'edge', 1.5);
    context.globalAlpha = 0.35;
    context.fillStyle = color('selection');
    context.fill(shapes.marked);
    stroke(shapes.marked, 'selection', 1.5);
    context.restore();
    context.globalAlpha = 1;

    if (info.selected && drag?.kind !== 'pan') {
      const [left, bottom] = toCanvas(look, size, info.selected.min);
      const [right, top] = toCanvas(look, size, info.selected.max);
      context.strokeStyle = color('selection');
      context.lineWidth = 1;
      context.setLineDash([4, 4]);
      context.strokeRect(left, top, right - left, bottom - top);
      context.setLineDash([]);
      context.fillStyle = color('bg');
      context.lineWidth = 2;
      for (const { kind, at } of gripsOf(info.selected, look, size)) {
        context.beginPath();
        if (kind === 'turn') context.arc(...at, 6, 0, TURN);
        else context.rect(at[0] - 5, at[1] - 5, 10, 10);
        context.fill();
        context.stroke();
      }
    }
  }

  function redraw() {
    if (!frame && !isGone) frame = requestAnimationFrame(draw);
  }

  const isOnSelected = (at: Spot): boolean => {
    const shapes = flatShapes(session);
    if (!context || !shapes || !look) return false;
    context.save();
    context.resetTransform();
    const [x, y] = toPicture(look, sizeOf(), at);
    const found = context.isPointInPath(shapes.marked, x, y);
    context.restore();
    return found;
  };
  const select = (faces: number[], how: 'replace' | 'add' | 'remove') => {
    attempt(() => {
      session.execute({ name: 'edit.select', params: { elements: { faces }, how } });
    });
  };
  /** What is there to be taken hold of. */
  const kindAt = (at: Spot): Drag['kind'] => {
    const selected = flatShapes(session)?.info.selected;
    if (!look) return 'pan';
    const grip = selected && gripAt(gripsOf(selected, look, sizeOf()), at);
    return grip ?? (isOnSelected(at) ? 'move' : 'pan');
  };

  /** However long a key was held, it is one step. */
  const endNudge = () => {
    if (!nudge) return;
    const hasMoved = nudge[0] !== 0 || nudge[1] !== 0;
    nudge = null;
    if (!hasMoved) return;
    attempt(() => {
      session.commit();
    });
  };

  const onDown = (event: PointerEvent) => {
    endNudge();
    if (drag || !look || event.button > 2 || !flatShapes(session)?.info.layout) return;
    // Otherwise the menu of the right button opens, or the page scrolls.
    event.preventDefault();
    canvas.focus({ preventScroll: true });
    const from = spotOf(event);
    const start = toPicture(look, sizeOf(), from);
    let kind = event.button === 0 ? kindAt(from) : 'pan';
    const wasSelected = kind === 'move';
    if (event.button === 0 && (kind === 'pan' || (wasSelected && event.shiftKey))) {
      const faces = session.pieceAt(start, false);
      if (faces.length > 0) {
        kind = 'move';
        select(faces, !event.shiftKey ? 'replace' : wasSelected ? 'remove' : 'add');
        if (wasSelected) return;
      }
    }
    canvas.setPointerCapture(event.pointerId);
    drag = {
      ...{ kind, from, start, look, hasMoved: false },
      ...{ pointer: event.pointerId, isOnSelected: wasSelected },
      box: flatShapes(session)?.info.selected ?? null,
    };
  };
  const onMove = (event: PointerEvent) => {
    const at = spotOf(event);
    if (!drag) {
      const kind = kindAt(at);
      const cursors = { move: 'move', size: 'nesw-resize', turn: 'grab', pan: 'default' };
      canvas.style.cursor = cursors[kind];
      return;
    }
    if (event.pointerId !== drag.pointer) return;
    const away = [at[0] - drag.from[0], at[1] - drag.from[1]] as const;
    if (!drag.hasMoved && Math.hypot(...away) < CLICK_PIXELS) return;
    drag.hasMoved = true;
    if (drag.kind === 'pan') {
      const { middle, scale } = drag.look;
      look = { scale, middle: [middle[0] - away[0] / scale, middle[1] + away[1] / scale] };
      redraw();
      return;
    }
    const { kind, box, start } = drag;
    if (!box) return;
    const now = toPicture(drag.look, sizeOf(), at);
    const params = transformed(kind, box, start, now, event.shiftKey);
    attempt(() => {
      // Back where it was there is nothing to do.
      if (params) session.preview({ name: 'mesh.transformPlaces', params });
      else session.cancel();
    });
  };
  const finish = (isKept: boolean) => {
    const done = drag;
    drag = null;
    redraw();
    if (!done || done.kind === 'pan') return;
    attempt(() => {
      if (done.hasMoved && isKept) session.commit();
      else session.cancel();
    });
    // A click on something that was selected already: what lies there below it comes next.
    if (!done.hasMoved && isKept && done.kind === 'move' && done.isOnSelected) {
      select(session.pieceAt(done.start, true), 'replace');
    }
  };
  const onUp = (event: PointerEvent) => {
    if (event.pointerId === drag?.pointer) finish(true);
  };
  const onLost = (event: PointerEvent) => {
    if (event.pointerId === drag?.pointer) finish(false);
  };
  const onWheel = (event: WheelEvent) => {
    // Not even while dragging: the panels would scroll away below the mouse.
    event.preventDefault();
    if (!look || drag) return;
    look = zoomed(look, sizeOf(), spotOf(event), Math.exp(-event.deltaY * 0.0015));
    redraw();
  };
  const onKey = (event: KeyboardEvent) => {
    if (event.key === 'Escape' && drag) {
      event.stopPropagation();
      finish(false);
      return;
    }
    const way = arrows[event.key];
    if (nudge && event.key === 'Escape') {
      event.stopPropagation();
      nudge = null;
      session.cancel();
      return;
    }
    // Any other key may ask for something that has to wait for the end of a movement.
    if (!way && event.key !== 'Shift') endNudge();
    if (!way || !look || drag || !flatShapes(session)?.info.selected) return;
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    event.preventDefault();
    event.stopPropagation();
    const step = (KEY_PIXELS * (event.shiftKey ? 5 : 1)) / look.scale;
    const [right, up] = nudge ?? [0, 0];
    const offset: [number, number] = [right + way[0] * step, up + way[1] * step];
    attempt(() => {
      // Back where it was there is nothing to do.
      if (offset[0] === 0 && offset[1] === 0) session.cancel();
      else session.preview({ name: 'mesh.transformPlaces', params: { offset } });
      nudge = offset;
    });
  };
  const onKeyUp = (event: KeyboardEvent) => {
    if (event.key in arrows) endNudge();
  };
  const noMenu = (event: Event) => {
    event.preventDefault();
  };

  const stopListening = session.subscribe(({ changedImages }) => {
    if (picture && changedImages?.includes(picture.id)) dropPicture();
    redraw();
  });
  const resized = new ResizeObserver(redraw);
  resized.observe(canvas);
  canvas.addEventListener('pointerdown', onDown);
  canvas.addEventListener('pointermove', onMove);
  canvas.addEventListener('pointerup', onUp);
  canvas.addEventListener('lostpointercapture', onLost);
  canvas.addEventListener('wheel', onWheel, { passive: false });
  canvas.addEventListener('keydown', onKey);
  canvas.addEventListener('keyup', onKeyUp);
  canvas.addEventListener('blur', endNudge);
  canvas.addEventListener('contextmenu', noMenu);
  redraw();

  return {
    redraw,
    showAll() {
      look = null;
      redraw();
    },
    dispose() {
      if (drag) finish(false);
      endNudge();
      isGone = true;
      cancelAnimationFrame(frame);
      stopListening();
      resized.disconnect();
      dropPicture();
      canvas.removeEventListener('pointerdown', onDown);
      canvas.removeEventListener('pointermove', onMove);
      canvas.removeEventListener('pointerup', onUp);
      canvas.removeEventListener('lostpointercapture', onLost);
      canvas.removeEventListener('wheel', onWheel);
      canvas.removeEventListener('keydown', onKey);
      canvas.removeEventListener('keyup', onKeyUp);
      canvas.removeEventListener('blur', endNudge);
      canvas.removeEventListener('contextmenu', noMenu);
    },
  };
}
