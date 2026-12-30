import { Color, OrthographicCamera, PerspectiveCamera, Scene, WebGLRenderer } from 'three';

import type { CoreError, ImageId, MeshId, ObjectId, ObjectInfo, Ray } from '../session';
import { createAligner } from './aligner';
import { createAreaSelector } from './area-select';
import {
  DEFAULT_CAMERA,
  FIELD_OF_VIEW,
  atLeast,
  blendCameras,
  clipPlanes,
  frameBounds,
  exactSide,
  isUncovered,
  metresPerPixel,
  normalizeCamera,
  orbit,
  pan,
  rayThrough,
  sameCamera,
  viewFrom,
  zoom,
  type Bounds,
} from './camera';
import { createDirectionLines } from './directions';
import { createElementOverlay } from './elements';
import { attachGestures, type Drag } from './gestures';
import { createGrid } from './grid';
import { createHintLayer, focusBounds } from './hints';
import { createKnife, keepsPlaces } from './knife';
import { attachLineKeys } from './lineKeys';
import { createColorTaker } from './colorTaker';
import { createMeasurer } from './measurer';
import { createMarkLayer, lookAtMarks } from './marks';
import { attachMenuPress } from './menuPress';
import { createLosses } from './losses';
import { asEdited, boundsOf, createSceneMirror } from './mirror';
import { attachNavigation } from './navigation';
import { createNextTurn } from './nextTurn';
import { createSelectionOutline } from './outline';
import { placeForPicture } from './picture-place';
import { createPictureCards } from './pictures';
import { bringPaint, surfaceUnder } from './painter';
import { createBrushPainter } from './paintBrush';
import { createPlacer } from './placer';
import { plateUnder, withPlate, type Plate } from './plate';
import { createElementPicker } from './picker';
import { drawAlone, placeAt, toPng } from './portrait';
import type { Brought } from './pull';
import { looksAt, pictureToFollow, viewOf } from './sheet';
import { readSamplePictures } from './samplePictures';
import { createSampler } from './samples';
import { createRoomLight } from './shine';
import { createSketcher } from './sketcher';
import { createSlicer } from './slicer';
import { boxBetween, boxMode, clickMode, combineSelection, type SelectionMode } from './selection';
import { createSceneShading } from './surface';
import { createTextureStacks } from './textures';
import { readTheme } from './theme';
import { createTransformer } from './transformer';
import { createWelder } from './welder';
import {
  GpuUnavailableError,
  isAreaTool,
  type AlignHandles,
  type CameraState,
  isSeenThrough,
  type DragInfo,
  type KnifeInfo,
  type Measurement,
  type MenuPress,
  type ScreenBox,
  type ScreenPoint,
  type SelectionArea,
  type Shading,
  type SketchBody,
  type SketchInfo,
  type Viewport,
  type ViewportOptions,
} from './types';

const MAX_PIXEL_RATIO = 2;
const TRANSITION_MS = 180;
/** How long the window waits for large shapes before it looks after everything else again. */
const SYNC_MS = 12;
/** Focusing on a part of an object shows no less than this part of its size. */
const SMALLEST_VIEW = 0.25;

interface Transition {
  from: CameraState;
  to: CameraState;
  start: number;
}

/** What the graphics card gets when it has no memory for the model. */
const NOTHING: ReadonlySet<ObjectId> = new Set();

/** Pixels of both sides of the picture inside a saved file. */
const PICTURE_SIZE = 256;
/** Of the ball that shows a material: twice as large as on the screen, for small pixels. */
const SAMPLE_SIZE = 64;

/** Throws `GpuUnavailableError` when the browser gives no usable WebGL2 context. */
export function createViewport(options: ViewportOptions): Viewport {
  const { canvas, session, coveredWidth = 0 } = options;
  let { navigation } = options;
  let coveredLeft = 0;
  const renderer = createRenderer(canvas);
  const theme = readTheme(canvas);
  const gl = renderer.getContext() as WebGL2RenderingContext;
  const loading = {
    onChange() {
      sceneIsStale = true;
      requestDraw();
    },
    onProblem: (error: CoreError) => options.onProblem?.(error),
  };
  const textures = createTextureStacks({ gl, ...loading });
  const look = createSceneShading(theme, textures);
  const grid = createGrid(theme);
  const outline = createSelectionOutline(theme);
  const overlay = createElementOverlay(theme);
  const directions = createDirectionLines(theme);
  const hintLayer = createHintLayer(theme, requestDraw);
  const markLayer = createMarkLayer(theme, requestDraw);
  const mirror = createSceneMirror(look.materials, look.paints, gl);
  const losses = createLosses(session, (loss) => options.onLoss?.(loss));
  const pictures = createPictureCards({ theme, limits: renderer.capabilities, ...loading });
  const scene = new Scene();
  scene.add(mirror.group, pictures.group, grid.mesh);

  // Placed by hand from `CameraState`; the only spot where our axes meet Three.js.
  const eyes = {
    natural: new PerspectiveCamera((FIELD_OF_VIEW * 180) / Math.PI),
    flat: new OrthographicCamera(),
  };

  let camera = DEFAULT_CAMERA;
  let shading: Shading = 'solid';
  let showsDirections = false;
  let transition: Transition | null = null;
  const cameraListeners = new Set<(camera: CameraState) => void>();
  const boxListeners = new Set<(box: ScreenBox | null) => void>();
  const areaListeners = new Set<(area: SelectionArea | null) => void>();
  const dragListeners = new Set<(drag: DragInfo | null) => void>();
  const measurementListeners = new Set<(measurement: Measurement | null) => void>();
  const menuListeners = new Set<(press: MenuPress) => void>();
  const knifeListeners = new Set<(knife: KnifeInfo | null) => void>();
  const sketchListeners = new Set<(sketch: SketchInfo | null) => void>();
  const alignListeners = new Set<(handles: AlignHandles | null) => void>();

  const cssSize = { width: 0, height: 0 };
  let pixelRatio = 1;

  /** What to read again before the next frame. */
  let changedMeshes = new Set<MeshId>();
  let changedImages = new Set<ImageId>();
  /** Of `changedMeshes`: those of which the mirror has not heard yet. */
  let newlyChanged = new Set<MeshId>();
  /** Of `changedImages`: those of which the textures have not heard yet. */
  let newImages = new Set<ImageId>();
  let sceneIsStale = true;
  let pictureIsStale = true;
  let requestedFrame = 0;
  let disposed = false;
  let idleWaiters: (() => void)[] = [];

  const transformer = createTransformer({
    ...{ session, theme, requestDraw, size: cssSize },
    camera: () => camera,
    isThrough: () => isSeenThrough(shading),
    onDrag: tellDrag,
    onProblem: (error) => options.onProblem?.(error),
    onReach(soft) {
      measureSoftArea();
      options.onReach?.(soft.radius);
    },
  });

  const picker = createElementPicker({
    ...{ session, size: cssSize },
    camera: () => camera,
    isThrough: () => isSeenThrough(shading),
  });

  /** Where the pointer rests; null when it is not on the 3D view. */
  let pointer: ScreenPoint | null = null;

  function tellDrag(info: DragInfo | null) {
    dragListeners.forEach((listener) => listener(info));
  }

  const brushOptions = {
    ...{ session, requestDraw, size: cssSize },
    camera: () => camera,
    isThrough: () => isSeenThrough(shading),
    onArea(area: SelectionArea | null) {
      areaListeners.forEach((listener) => listener(area));
    },
    onBrushSize: (size: number) => options.onBrushSize?.(size),
  };
  const areaSelector = createAreaSelector(brushOptions);
  const brushPainter = createBrushPainter({
    ...brushOptions,
    onProblem: (error) => options.onProblem?.(error),
    onFewPoints: (object) => options.onFewPoints?.(object),
  });
  /** The one that is in the hand. */
  const brushNow = () => {
    if (brushPainter.isOn()) return brushPainter;
    return areaSelector.tool() === 'brushSelect' ? areaSelector : null;
  };

  /** Where the pointer rests while the next click would cut. */
  let cutPlace: ScreenPoint | null = null;
  const isCutting = () => transformer.tool() === 'cutLoop' && isEditing();

  let isWelding = false;
  const welder = createWelder({
    ...{ session, size: cssSize, requestDraw },
    camera: () => camera,
    isThrough: () => isSeenThrough(shading),
    onDrag: (info) => {
      dragListeners.forEach((listener) => listener(info));
    },
    onProblem: (error) => options.onProblem?.(error),
  });

  let isTakingColor = false;
  const colorTaker = createColorTaker({
    ...{ session, size: cssSize },
    camera: () => camera,
    onTaken: () => options.onToolLeft?.(),
    onProblem: (error) => options.onProblem?.(error),
  });

  let isPlacing = false;
  const placer = createPlacer({
    ...{ session, size: cssSize },
    camera: () => camera,
    onDrag: tellDrag,
    onProblem: (error) => options.onProblem?.(error),
  });

  let alignHandles: AlignHandles | null = null;
  const aligner = createAligner({
    ...{ session, size: cssSize },
    camera: () => camera,
    onChange(handles) {
      alignHandles = handles;
      alignListeners.forEach((listener) => listener(handles));
    },
  });

  let isMeasuring = false;
  const measurer = createMeasurer({
    ...{ session, size: cssSize },
    camera: () => camera,
    onChange: (measurement) => {
      measurementListeners.forEach((listener) => listener(measurement));
    },
  });

  let isSlicing = false;
  const slicer = createSlicer({
    ...{ session, size: cssSize },
    camera: () => camera,
    onDrag: tellDrag,
    onProblem: (error) => options.onProblem?.(error),
  });

  let knifeInfo: KnifeInfo | null = null;
  const knife = createKnife({
    ...{ session, size: cssSize },
    camera: () => camera,
    isThrough: () => isSeenThrough(shading),
    onChange: (info) => {
      knifeInfo = info;
      knifeListeners.forEach((listener) => listener(info));
    },
    onProblem: (error) => options.onProblem?.(error),
    onMissed: () => options.onHint?.('knifeMissed'),
  });

  let sketchBody: SketchBody = 'thick';
  let sketchInfo: SketchInfo | null = null;
  const sketcher = createSketcher({
    ...{ session, size: cssSize },
    camera: () => camera,
    middle: () => pan(camera, -aside(), 0, cssSize.height).target,
    onChange: (info) => {
      sketchInfo = info;
      sketchListeners.forEach((listener) => listener(info));
    },
    onProblem: (error) => options.onProblem?.(error),
    onMissed: (isOpen) => options.onHint?.(isOpen ? 'sketchEdgeOn' : 'sketchMissed'),
    onMade() {
      sketcher.setOn(false);
      turnBack();
      viewport.bringIntoView();
      options.onToolLeft?.();
    },
  });

  /** For every wish of the user to look from somewhere else. */
  function mayTurn(): boolean {
    if (!knife.isOpen()) return true;
    options.onHint?.('viewHeld');
    return false;
  }

  // --- Drawing ---------------------------------------------------------------------------------

  function requestDraw() {
    pictureIsStale = true;
    requestFrame();
  }

  function requestFrame() {
    if (!disposed && requestedFrame === 0) requestedFrame = requestAnimationFrame(onFrame);
  }

  /** Goes on with the shapes for which there was no time. */
  const nextTurn = createNextTurn(() => {
    // The restored context begins anew.
    if (disposed || gl.isContextLost()) return;
    if (sceneIsStale) syncScene();
    if (pictureIsStale) requestFrame();
    if (isIdle()) finishIdle();
  });

  const isLoading = () => pictures.isLoading() || textures.isLoading();
  const isIdle = () => requestedFrame === 0 && !nextTurn.isAsked() && !isLoading();

  function onFrame(now: number) {
    // This frame still counts as requested, so what the brush does here asks for no other.
    const isLate = advanceBrush();
    requestedFrame = 0;
    if (isLate || brushNow()?.isWaiting()) requestDraw();
    if (isLate) return;
    // The restored context asks for a new frame, and `whenIdle` keeps waiting for that one.
    if (gl.isContextLost()) return;
    if (transition) advance(transition, now);
    draw();
    if (transition) requestDraw();
    if (isIdle()) finishIdle();
  }

  function advanceBrush(): boolean {
    try {
      return brushNow()?.advance() ?? false;
    } catch (error) {
      reportError(error);
      return false;
    }
  }

  function draw(isPicture = false) {
    if (sceneIsStale && isPicture) syncScene(Infinity);
    else if (sceneIsStale && !nextTurn.isAsked()) syncScene();
    // While a large shape is on its way, there is nothing new to see.
    if (!pictureIsStale && !isPicture) return;
    if (cssSize.width === 0 || cssSize.height === 0) return;
    pictureIsStale = false;
    const eye = placeEye();
    mirror.follow(eye);
    const isCage = mirror.showsCage();
    const [hasGlass, hasPaint] = [mirror.showsGlass(), mirror.showsPaint()];
    const shown = { hasCage: isCage, hasGlass, hasPaint };
    look.draw(renderer, scene, eye, shading, pictures, shown);
    if (isPicture) return;
    const cut = cutPlace && isCutting() ? picker.cut(cutPlace) : null;
    overlay.setGuide(cut?.line ?? welder.guide());
    const through = isSeenThrough(shading);
    if (session.editInfo()) overlay.draw(renderer, eye, cssSize, pixelRatio, { through, isCage });
    else if (mirror.showsSelection()) outline.draw(renderer, scene, eye, pixelRatio);
    directions.draw(renderer, eye, cssSize, through);
    markLayer.draw(renderer, eye, cssSize);
    hintLayer.draw(renderer, eye, cssSize, pixelRatio);
    transformer.draw(renderer, eye);
  }

  function measureSoftArea() {
    const soft = session.editInfo() && transformer.soft();
    overlay.setSoftArea(
      soft &&
        session.withSoftArea(soft, ({ weights, triangles }) => ({
          weights: weights.slice(),
          triangles: triangles.slice(),
        })),
    );
  }

  /**
   * Reads all events since the last frame at once: dragging can change an object faster than we
   * draw. Large shapes take several turns; until they are there, everything stays as it is.
   */
  function syncScene(mayTake = SYNC_MS) {
    const [unheard, unheardImages] = [newlyChanged, newImages];
    newlyChanged = new Set();
    newImages = new Set();
    sceneIsStale = false;
    nextTurn.cancel();
    try {
      const edited = session.editInfo();
      textures.sync(session, unheardImages);
      const progress = mirror.sync(session, unheard, {
        ...{ withEdges: isSeenThrough(shading), edited: edited?.object },
        withGlass: shading === 'material',
        // Seen through each other, their colours mix in the order in which they are drawn.
        inBatches: shading !== 'xray',
        only: losses.isThereRoom() ? undefined : NOTHING,
        mayTake,
      });
      if (progress !== 'done') {
        sceneIsStale = true;
        nextTurn.ask();
      }
      if (progress === 'waiting') return;
      pictureIsStale = true;
      const [changed, images] = [changedMeshes, changedImages];
      changedMeshes = new Set();
      changedImages = new Set();
      const objects = mirror.objects().map((it) => (it.id === edited?.object ? asEdited(it) : it));
      pictures.sync(session, objects, images);
      const object = objects.find(({ id }) => id === edited?.object);
      if (!transformer.isDragging()) measureSoftArea();
      overlay.sync(session, object ?? null, edited);
      directions.sync(session, showsDirections ? withDirections(objects) : [], changed);
      hintLayer.sync(session, objects, changed);
      transformer.follow();
    } catch (error) {
      // Goes to the diagnostics like any uncaught error, but the view stays usable.
      reportError(error);
    }
  }

  /** The edited object is the only selected one. A reference picture has no faces to speak of. */
  const withDirections = (objects: readonly ObjectInfo[]) =>
    objects.filter(({ selected, visible, image }) => selected && visible && !image);

  function placeEye() {
    const eye = camera.flat ? eyes.flat : eyes.natural;
    placeAt(eye, camera);
    const bounds = mirror.bounds();
    const reach = grid.follow(camera, pixelRatio, bounds);
    Object.assign(eye, clipPlanes(camera, bounds, reach));
    if (eye instanceof PerspectiveCamera) eye.aspect = cssSize.width / cssSize.height;
    else {
      const perPixel = metresPerPixel(camera.distance, cssSize);
      eye.right = (cssSize.width / 2) * perPixel;
      eye.top = (cssSize.height / 2) * perPixel;
      eye.left = -eye.right;
      eye.bottom = -eye.top;
    }
    eye.updateProjectionMatrix();
    return eye;
  }

  function finishIdle() {
    const waiters = idleWaiters;
    idleWaiters = [];
    waiters.forEach((resolve) => resolve());
  }

  // --- Camera ----------------------------------------------------------------------------------

  function setState(next: CameraState) {
    if (sameCamera(camera, next)) return;
    camera = next;
    cameraListeners.forEach((listener) => listener(camera));
    measurer.refresh();
    knife.refresh();
    sketcher.refresh();
    aligner.refresh();
  }

  /** Direct movement always wins over a running transition. */
  function jump(next: CameraState) {
    if (!mayTurn()) return;
    transition = null;
    setState(next);
    requestDraw();
  }

  function glide(change: (from: CameraState) => CameraState) {
    if (!mayTurn()) return;
    // From the destination of a running transition: "front" then "show all" must do both.
    const to = change(transition?.to ?? camera);
    if (sameCamera(camera, to) || matchMedia('(prefers-reduced-motion: reduce)').matches) {
      jump(to);
      return;
    }
    transition = { from: camera, to, start: performance.now() };
    requestDraw();
  }

  /** Where the view has turned for drawing, and where it was before. */
  let turned: { from: CameraState; to: CameraState } | null = null;

  /**
   * A line is drawn best from above, and one that is turned around an axis from the side. With a
   * reference picture in the scene its outline is what will be followed, so from its front.
   */
  function turnToSheet() {
    const now = transition?.to ?? camera;
    const isOurs = turned !== null && sameCamera(now, turned.to);
    const isUpright = sketchBody === 'turned';
    const picture = pictureToFollow(session, isUpright);
    // Whoever looks at something straight from the front has chosen where to draw.
    const isChosen = exactSide(now) || (picture && looksAt(now, picture.sheet));
    if (!isOurs && isChosen && !(isUpright && now.pitch !== 0)) return;
    const from = isOurs && turned ? turned.from : now;
    const to = picture
      ? framed(viewOf(from, picture.sheet), picture.bounds)
      : viewFrom(from, isUpright ? 'front' : 'top');
    if (isUpright && !picture) {
      // The ground is in the lower part of the view: what stands on it needs the rest.
      const height = metresPerPixel(to.distance, cssSize) * cssSize.height;
      to.target = [to.target[0], to.target[1], height / 4];
    }
    glide(() => to);
    turned = { from, to };
  }

  function turnBack() {
    if (!turned) return;
    const { from, to } = turned;
    turned = null;
    const now = transition?.to ?? camera;
    // Whoever has turned the view since then wants to look from there.
    if (now.yaw !== to.yaw || now.pitch !== to.pitch) return;
    glide(() => (sameCamera(now, to) ? from : { ...now, yaw: from.yaw, pitch: from.pitch }));
  }

  /** What the user prints on, if that is shown, and how large it is. */
  let plate: Plate | null = null;
  let plateSides: readonly [number, number] | null = null;
  function putPlate(sides: readonly [number, number] | null, mayStay: boolean) {
    const center = mayStay && plate ? plate.center : null;
    plate = sides && plateUnder(sides, boundsOf(session.objects()));
    // It does not follow what is moved, and stays where it is when only its size changes.
    if (plate && center) plate.center = center;
    plateSides = sides;
    grid.setPlate(plate);
    requestDraw();
  }
  const everything = () => withPlate(boundsOf(session.objects()), plate);

  /** Pixels that the middle of what can be seen lies to the right of the middle of the view. */
  const aside = () => (Math.max(coveredLeft, coveredWidth) - coveredWidth) / 2;

  /**
   * The same margin on both sides, so that the model stays in the middle, where it turns. With
   * more covered on the left it moves aside by half of the difference, which is hardly felt.
   */
  function framed(from: CameraState, bounds: Bounds | null): CameraState {
    const left = Math.max(coveredLeft, coveredWidth);
    // Beside the lesson panel only little is left in a small window.
    const width = Math.max(cssSize.width - left - coveredWidth, cssSize.width / 4);
    const aspect = cssSize.height > 0 ? width / cssSize.height : 1;
    return pan(frameBounds(from, bounds, aspect), aside(), 0, cssSize.height);
  }

  function frameBox(bounds: Bounds | null) {
    glide((from) => framed(from, bounds));
  }

  function advance({ from, to, start }: Transition, now: number) {
    // The frame time can lie slightly before `start`.
    const progress = Math.min(Math.max((now - start) / TRANSITION_MS, 0), 1);
    if (progress === 1) transition = null;
    setState(blendCameras(from, to, 1 - (1 - progress) ** 3));
  }

  // --- Size ------------------------------------------------------------------------------------

  /**
   * `exact` is the size in device pixels, known only to the observer: with fractional display
   * scales the rounded one can be a pixel off, which blurs the picture. It is ignored above the
   * pixel ratio limit, and in emulated screens (Playwright), where Chromium reports CSS pixels.
   */
  function resize(width: number, height: number, exact?: ResizeObserverSize): boolean {
    Object.assign(cssSize, { width, height });
    pixelRatio = Math.min(devicePixelRatio, MAX_PIXEL_RATIO);
    const toPixels = (cssLength: number, exactLength?: number) => {
      const rounded = Math.round(cssLength * pixelRatio);
      return exactLength && Math.abs(exactLength - rounded) <= 1 ? exactLength : rounded;
    };
    const columns = toPixels(width, exact?.inlineSize);
    const rows = toPixels(height, exact?.blockSize);
    if (canvas.width === columns && canvas.height === rows) return false;
    renderer.setSize(columns, rows, false);
    measurer.refresh();
    knife.refresh();
    sketcher.refresh();
    aligner.refresh();
    return true;
  }

  const sizeObserver = new ResizeObserver(([entry]) => {
    if (!entry) return;
    const { width, height } = entry.contentRect;
    // Resizing clears the canvas. Drawing right away, not in the next frame, avoids a flash.
    const changed = resize(width, height, entry.devicePixelContentBoxSize?.[0]);
    if (!changed || gl.isContextLost()) return;
    pictureIsStale = true;
    draw();
  });
  try {
    // Also reports a changed display scale, for example after moving to another monitor.
    sizeObserver.observe(canvas, { box: 'device-pixel-content-box' });
  } catch {
    sizeObserver.observe(canvas); // Safari (a later macOS version) does not know that box.
  }

  // --- Selection -------------------------------------------------------------------------------

  const rayAt = (point: ScreenPoint): Ray => rayThrough(camera, point, cssSize);

  function select(touched: ObjectId[], mode: SelectionMode) {
    const before = session.objects().flatMap(({ id, selected }) => (selected ? [id] : []));
    const objects = combineSelection(before, touched, mode);
    session.execute({ name: 'selection.set', params: { objects } });
  }

  /** What a click or a drag is about: whole objects, or parts of the one being edited. */
  const isEditing = () => session.editInfo() !== null;

  function startBox(start: ScreenPoint): Drag {
    let box = boxBetween(start, start);
    const show = (shown: ScreenBox | null) => {
      boxListeners.forEach((listener) => listener(shown));
    };
    return {
      move(point) {
        box = boxBetween(start, point);
        show(box);
      },
      finish(modifiers) {
        show(null);
        const [{ left, top }, right, bottom] = [box, box.left + box.width, box.top + box.height];
        const corners = [
          rayAt({ x: left, y: top }),
          rayAt({ x: right, y: top }),
          rayAt({ x: right, y: bottom }),
          rayAt({ x: left, y: bottom }),
        ] as const;
        if (isEditing()) picker.box(corners, modifiers);
        else select(session.withGroups(session.boxQuery(corners)), boxMode(modifiers));
      },
      cancel: () => {
        show(null);
      },
    };
  }

  const isSelected = (object: ObjectId) =>
    session.objects().some(({ id, selected }) => id === object && selected);

  /** Selects the object there, unless it is selected already; null when there is none. */
  function takeObject(point: ScreenPoint) {
    const hit = session.rayQuery(rayAt(point));
    if (!hit) return null;
    if (!isSelected(hit.object)) select(session.withGroups([hit.object]), 'replace');
    return hit;
  }

  /** One of several that can be lined up with each other right now. */
  const isLinedUp = (object: ObjectId) => alignHandles?.objects.includes(object) ?? false;

  /** With some tools things can be taken anywhere, not only by their handles. */
  function startOnModel(start: ScreenPoint): Drag | null {
    const tool = transformer.tool();
    if (isEditing()) {
      if (isWelding) return welder.start(start);
      if (!tool || tool === 'rotate' || tool === 'resize') return null;
      if (tool === 'cutLoop') return null;
      const place = picker.take(start);
      return place && transformer.start({ tool, axis: null }, start, place);
    }
    if (isPlacing) return takeObject(start) && placer.start(start);
    if (tool !== 'move') return null;
    const hit = takeObject(start);
    return hit && transformer.start({ tool: 'move', axis: null }, start, hit.point);
  }

  // --- Connections -----------------------------------------------------------------------------

  const detachNavigation = attachNavigation(canvas, {
    navigation: () => navigation,
    act: (action, byWheel) => {
      const pixels = action.kind === 'zoom' ? action.pixels : -action.dy;
      // Also while a new shape is on its way from its button.
      if (placer.isDragging()) {
        placer.turnWheel(pixels);
        return;
      }
      const brush = brushNow();
      if (brush && (byWheel || gestures.isDragging())) {
        brush.turnWheel(pixels);
        return;
      }
      // The wheel in the middle of a drag would pull the object away from the pointer.
      if (gestures.isDragging()) {
        transformer.turnWheel(pixels);
        return;
      }
      if (action.kind === 'zoom') viewport.zoomBy(action.pixels);
      else if (action.kind === 'pan') viewport.panBy(action.dx, action.dy);
      else viewport.orbitBy(action.dx, action.dy);
    },
  });

  const gestures = attachGestures(canvas, {
    grab(point, modifiers) {
      transition = null; // The model must not swim away under the pointer.
      cutPlace = null;
      if (isMeasuring) return measurer.start(point);
      if (isSlicing) return slicer.start(point);
      if (areaSelector.tool() === 'brushSelect') return areaSelector.brush(point, modifiers);
      if (brushPainter.isOn()) return brushPainter.start(point, modifiers);
      if (knife.isOn()) return knife.start(point);
      if (sketcher.isOn()) return sketcher.start(point, modifiers);
      if (isTakingColor) return { ...colorTaker.start(point), mayBeClick: true };
      const cut = isCutting() ? picker.cut(point) : null;
      if (cut) return transformer.cut(cut, point);
      const handle = transformer.handleAt(point);
      const drag = handle && transformer.start(handle, point);
      // Often the next thing to select is below a handle.
      return drag && { ...drag, mayBeClick: true };
    },
    drag: (start) =>
      areaSelector.tool() === 'lassoSelect'
        ? areaSelector.outline(start)
        : (startOnModel(start) ?? startBox(start)),
    click(point, modifiers) {
      if (isMeasuring) return; // Only the sky was hit; nothing to measure and nothing to select.
      if (isTakingColor) {
        colorTaker.take(point);
        return;
      }
      if (knife.isOn()) {
        knife.click(point);
        return;
      }
      if (sketcher.isOn()) {
        sketcher.click(point, modifiers);
        return;
      }
      if (sketcher.isAfterLast(point)) return;
      if (isEditing()) {
        picker.click(point, modifiers);
        return;
      }
      const hit = session.rayQuery(rayAt(point));
      // A handle belongs to what is selected, so a click on it can only mean something else.
      if (transformer.handleAt(point) && (!hit || isSelected(hit.object))) return;
      const mode = clickMode(modifiers);
      if (hit && mode === 'replace' && isLinedUp(hit.object)) {
        // For all objects of a group the same one, so that a second click means it again.
        const group = session.withGroups([hit.object]);
        options.onAnchor?.(group.find(isLinedUp) ?? hit.object);
        return;
      }
      // Missing an object while adding to the selection must not lose the others.
      if (hit || mode === 'replace') select(hit ? session.withGroups([hit.object]) : [], mode);
    },
    doubleClick(point, modifiers) {
      if (isMeasuring || isTakingColor || isCutting()) return;
      if (brushNow()) return;
      if (knife.isOn()) {
        knife.doubleClick();
        return;
      }
      if (sketcher.isOn()) {
        sketcher.doubleClick();
        return;
      }
      if (sketcher.isAfterLast(point)) return;
      if (isEditing()) {
        picker.loop(point, modifiers);
        return;
      }
      const hit = session.rayQuery(rayAt(point));
      // The way to one object of a group without going through the scene list.
      if (hit && !isLinedUp(hit.object)) select([hit.object], 'replace');
    },
    hover: (point, modifiers) => {
      pointer = point;
      transformer.hover(point);
      areaSelector.hover(point);
      brushPainter.hover(point);
      if (knife.isOn()) knife.hover(point);
      if (sketcher.isOn()) sketcher.hover(point, modifiers);
      const next = isCutting() ? point : null;
      if (next ?? cutPlace) requestDraw();
      cutPlace = next;
    },
  });

  // After the gestures: they claim a press that ends one of them.
  const detachMenuPress = attachMenuPress(canvas, (press) => {
    menuListeners.forEach((listener) => listener(press));
  });

  const leave = () => options.onToolLeft?.();
  const detachKnife = attachLineKeys(canvas, { tool: knife, leave });
  const detachSketcher = attachLineKeys(canvas, { tool: sketcher, leave });

  const unsubscribe = session.subscribe((event) => {
    for (const id of event.changedMeshes) {
      changedMeshes.add(id);
      newlyChanged.add(id);
    }
    event.changedImages?.forEach((id) => {
      changedImages.add(id);
      newImages.add(id);
    });
    measurer.clear(); // What was measured may be gone or somewhere else.
    if (keepsPlaces(event)) knife.recheck();
    else knife.clear();
    if (event.kind === 'reset') sketcher.clear();
    else sketcher.refresh();
    aligner.heard(event.kind);
    if (event.kind === 'reset') putPlate(plateSides, false);
    sceneIsStale = true;
    requestFrame();
  });

  // Three.js, whose own listeners run first, cancels the loss and rebuilds its programs. The
  // meshes are ours to rebuild, because their arrays were dropped after the upload.
  const onContextLost = () => {
    const sentAt = mirror.lastSent();
    mirror.clear();
    pictures.clear();
    textures.clear();
    overlay.clear();
    directions.clear();
    hintLayer.clear();
    markLayer.clear();
    losses.lost(sentAt);
  };
  const onContextRestored = () => {
    losses.restored();
    sceneIsStale = true;
    viewport.refreshTheme(); // Three.js forgets the background colour. Also asks for a frame.
  };
  canvas.addEventListener('webglcontextlost', onContextLost);
  canvas.addEventListener('webglcontextrestored', onContextRestored);

  /** From a place in the window to one in the view, if it is there. */
  function placeInView({ x, y }: ScreenPoint): ScreenPoint | null {
    // What stands in the corners of the view is part of it, a panel beside it is not.
    const under = document.elementFromPoint(x, y);
    if (!under || !canvas.parentElement?.contains(under)) return null;
    const { left, top } = canvas.getBoundingClientRect();
    return { x: x - left, y: y - top };
  }

  /** For what is pulled out of a button, whose places are those of the window. */
  function fromOutside(drag: Brought): Brought {
    return {
      ...drag,
      move(place, modifiers) {
        const inView = placeInView(place);
        if (inView) drag.move(inView, modifiers);
        else drag.leave();
      },
    };
  }

  const surfaces = {
    ...{ session, size: cssSize },
    camera: () => camera,
    isThrough: () => isSeenThrough(shading),
  };

  function setBackground(color: Color) {
    // Three.js converts the clear colour itself, so it needs the usual linear numbers.
    renderer.setClearColor(new Color().copy(color).convertSRGBToLinear());
  }

  const viewport: Viewport = {
    orbitBy: (dx, dy) => jump(orbit(camera, dx, dy)),
    panBy: (dx, dy) => jump(pan(camera, dx, dy, cssSize.height)),
    zoomBy: (pixels) => jump(zoom(camera, pixels)),
    viewFrom: (side) => glide((from) => viewFrom(from, side)),
    showAll: () => frameBox(everything()),
    whereAllIsSeen() {
      const bounds = everything();
      return bounds && framed(camera, bounds);
    },
    showSelected() {
      const edited = session.editInfo();
      if (edited?.boundsMin && edited.boundsMax) {
        const owner = session.objects().find(({ id }) => id === edited.object);
        // A single point has no size, but what is around it is of interest.
        const side = owner ? SMALLEST_VIEW * Math.max(...owner.size) : 0;
        frameBox(atLeast({ min: edited.boundsMin, max: edited.boundsMax }, side));
        return;
      }
      const bounds = boundsOf(session.objects().filter(({ selected }) => selected));
      if (bounds) frameBox(bounds);
    },
    bringIntoView(room = 0) {
      const bounds = boundsOf(session.objects().filter(({ selected }) => selected));
      const covered = { left: coveredLeft + room, right: coveredWidth + room };
      const isSeen = !bounds || isUncovered(transition?.to ?? camera, cssSize, bounds, covered);
      if (!isSeen) viewport.showAll();
    },
    setCoveredLeft(pixels) {
      coveredLeft = pixels;
    },
    placeForPicture: (pixels) => placeForPicture(camera, cssSize, pixels, session.objects()),
    setFlat: (flat) => jump({ ...(transition?.to ?? camera), flat }),
    setShading(next) {
      shading = next;
      sceneIsStale = true; // The lines around the faces exist only while they are shown.
      requestDraw();
    },
    setExtras(extras) {
      grid.show(extras);
      showsDirections = extras.directions;
      sceneIsStale = true;
      requestDraw();
    },
    setPlate(sides) {
      putPlate(sides, true);
    },
    setNavigation(next) {
      navigation = next;
    },
    setTool(tool) {
      isMeasuring = tool === 'measure';
      isSlicing = tool === 'bisect';
      isWelding = tool === 'weld';
      isPlacing = tool === 'place';
      isTakingColor = tool === 'takeColor';
      const isArea = isAreaTool(tool);
      // Off before the other one comes on: it takes its ring away with it.
      if (tool !== 'paintBrush') brushPainter.setOn(false);
      areaSelector.setTool(isArea ? tool : null);
      if (tool === 'paintBrush') brushPainter.setOn(true);
      knife.setOn(tool === 'knife');
      sketcher.setOn(tool === 'sketch');
      if (tool === 'sketch') turnToSheet();
      else turnBack();
      aligner.setOn(tool === 'align');
      const isOwn = tool === 'measure' || tool === 'bisect' || tool === 'weld' || tool === 'knife';
      const isPlain = tool === 'sketch' || tool === 'place' || tool === 'align';
      const isColor = tool === 'takeColor' || tool === 'paintBrush';
      const isNone = isArea || isOwn || isPlain || isColor;
      transformer.setTool(isNone ? null : tool);
      cutPlace = null;
      measurer.clear();
      sceneIsStale = true; // Only some tools take the surroundings along.
    },
    setSnapping(snapping, target) {
      transformer.setSnapping(snapping, target);
      slicer.setSnapping(snapping);
      placer.setSnapping(snapping, target);
      sketcher.setSnapping(snapping && target === 'grid');
    },
    setFrames(frames) {
      transformer.setFrames(frames);
    },
    setSoft(soft) {
      transformer.setSoft(soft);
      sceneIsStale = true;
      requestDraw();
    },
    setBrushSize(size) {
      areaSelector.setBrushSize(size);
      brushPainter.setBrushSize(size);
    },
    setPaintBrush(paint) {
      brushPainter.setPaint(paint);
    },
    setSketchBody(body) {
      if (sketchBody === body) return;
      sketchBody = body;
      sketcher.setBody(body);
      if (sketcher.isOn()) turnToSheet();
    },
    setTypedLength(metres) {
      transformer.setTypedLength(metres);
      sketcher.setTypedLength(metres);
    },
    setHints(hints) {
      hintLayer.set(hints);
      sceneIsStale = true;
      requestDraw();
    },
    focusOnHint(hints) {
      const bounds = focusBounds(session.objects(), hints);
      if (!bounds) return;
      knife.clear();
      frameBox(bounds);
    },
    setMarks(marks) {
      markLayer.set(marks);
      requestDraw();
    },
    focusOnMarks(marks, objects) {
      const whole = boundsOf(session.objects().filter(({ id }) => objects.includes(id)));
      if (!whole) return;
      glide((from) => {
        const { camera: turned, bounds } = lookAtMarks(from, marks, whole);
        return framed(turned, bounds);
      });
    },
    refreshTheme() {
      const next = readTheme(canvas);
      look.setTheme(next);
      grid.setTheme(next);
      pictures.setTheme(next);
      outline.setTheme(next);
      overlay.setTheme(next);
      directions.setTheme(next);
      hintLayer.setTheme(next);
      markLayer.setTheme(next);
      transformer.setTheme(next);
      setBackground(next.background);
      requestDraw();
    },
    getCamera: () => camera,
    setCamera(next) {
      knife.clear();
      jump(normalizeCamera(next));
    },
    subscribeCamera(listener) {
      cameraListeners.add(listener);
      listener(camera);
      return () => cameraListeners.delete(listener);
    },
    subscribeSelectionBox(listener) {
      boxListeners.add(listener);
      return () => boxListeners.delete(listener);
    },
    subscribeSelectionArea(listener) {
      areaListeners.add(listener);
      return () => areaListeners.delete(listener);
    },
    subscribeMeasurement(listener) {
      measurementListeners.add(listener);
      return () => measurementListeners.delete(listener);
    },
    subscribeMenuPress(listener) {
      menuListeners.add(listener);
      return () => menuListeners.delete(listener);
    },
    takeAt: (point) => (isEditing() ? picker.take(point) : takeObject(point)) !== null,
    getPointer: () => pointer,
    subscribeKnife(listener) {
      knifeListeners.add(listener);
      listener(knifeInfo);
      return () => knifeListeners.delete(listener);
    },
    isCutOpen: () => knife.isOpen(),
    isLineOpen: () => knife.isOpen() || sketcher.isOpen(),
    subscribeSketch(listener) {
      sketchListeners.add(listener);
      listener(sketchInfo);
      return () => sketchListeners.delete(listener);
    },
    stepBack: () => knife.stepBack() || sketcher.stepBack(),
    subscribeDrag(listener) {
      dragListeners.add(listener);
      return () => dragListeners.delete(listener);
    },
    subscribeAlign(listener) {
      alignListeners.add(listener);
      listener(alignHandles);
      return () => alignListeners.delete(listener);
    },
    setAnchor(anchor) {
      aligner.setAnchor(anchor);
    },
    bring(shape) {
      transition = null; // The scene must not swim away under the pointer.
      return fromOutside(placer.bring(shape));
    },
    bringPaint(coat, carryOut) {
      transition = null;
      return fromOutside(
        bringPaint(
          { ...surfaces, onProblem: (error) => options.onProblem?.(error) },
          coat,
          carryOut,
        ),
      );
    },
    surfaceUnder(place) {
      const inView = placeInView(place);
      return inView && surfaceUnder(surfaces, inView);
    },
    async picture() {
      const picture = document.createElement('canvas');
      const context = picture.getContext('2d');
      const side = Math.min(canvas.width, canvas.height);
      if (!context || side === 0 || gl.isContextLost()) return null;
      picture.width = PICTURE_SIZE;
      picture.height = PICTURE_SIZE;
      draw(true);
      // Within the same task as the drawing: afterwards the canvas may be empty again.
      const [left, top] = [(canvas.width - side) / 2, (canvas.height - side) / 2];
      context.drawImage(canvas, left, top, side, side, 0, 0, PICTURE_SIZE, PICTURE_SIZE);
      requestDraw();
      const png = await new Promise<Blob | null>((resolve) => {
        picture.toBlob(resolve, 'image/png');
      });
      return png && new Uint8Array(await png.arrayBuffer());
    },
    async portrait(ids) {
      if (gl.isContextLost()) return null;
      const only = new Set(ids);
      const shown = session.objects().filter(({ id, seen, image }) => {
        return only.has(id) && seen && !image;
      });
      const bounds = boundsOf(shown);
      if (!bounds) return null;
      // First what has changed: afterwards nobody would know of it any more.
      if (sceneIsStale) syncScene(Infinity);
      sceneIsStale = true;
      const others = [grid.mesh, pictures.group].filter(({ visible }) => visible);
      for (const other of others) other.visible = false;
      let pixels: Uint8Array;
      try {
        pixels = drawAlone(renderer, PICTURE_SIZE, bounds, (eye) => {
          mirror.sync(session, new Set(), { only });
          const shown = { hasCage: false, hasGlass: false, hasPaint: mirror.showsPaint() };
          look.draw(renderer, scene, eye, 'solid', { shows: () => false }, shown);
        });
      } finally {
        for (const other of others) other.visible = true;
        requestDraw();
      }
      return toPng(pixels, PICTURE_SIZE);
    },
    async sample(id) {
      const material = session.materials().find((it) => it.id === id);
      if (!material) return null;
      const pictures = await readSamplePictures(session, material.look.texture);
      try {
        if (disposed || gl.isContextLost()) return null;
        // Rarely asked for: nothing of it stays on the graphics card.
        const light = createRoomLight();
        const sampler = createSampler(renderer, light);
        try {
          // Of a ready pattern half is enough, so that its stones do not become too small.
          const share = material.pattern ? 0.5 : 1;
          const pixels = sampler.draw(material.look, SAMPLE_SIZE, { ...pictures, share });
          return await toPng(pixels, SAMPLE_SIZE);
        } finally {
          sampler.dispose();
          light.dispose();
          requestDraw();
        }
      } finally {
        pictures.dispose();
      }
    },
    whenIdle: () =>
      disposed || (isIdle() && !gl.isContextLost())
        ? Promise.resolve()
        : new Promise((resolve) => idleWaiters.push(resolve)),
    dispose() {
      if (disposed) return;
      disposed = true;
      cancelAnimationFrame(requestedFrame);
      requestedFrame = 0;
      nextTurn.close();
      losses.dispose();
      unsubscribe();
      detachNavigation();
      gestures.detach();
      detachMenuPress();
      detachKnife();
      detachSketcher();
      sizeObserver.disconnect();
      canvas.removeEventListener('webglcontextlost', onContextLost);
      canvas.removeEventListener('webglcontextrestored', onContextRestored);
      cameraListeners.clear();
      boxListeners.clear();
      areaListeners.clear();
      dragListeners.clear();
      measurementListeners.clear();
      menuListeners.clear();
      knifeListeners.clear();
      sketchListeners.clear();
      alignListeners.clear();
      mirror.clear();
      pictures.clear();
      textures.clear();
      grid.dispose();
      look.dispose();
      outline.dispose();
      overlay.dispose();
      directions.dispose();
      hintLayer.dispose();
      markLayer.dispose();
      transformer.dispose();
      // The context stays alive on purpose: React's strict mode creates a second viewport on the
      // same canvas, and a canvas never gets a new context. It must find default GL state.
      renderer.resetState();
      renderer.dispose();
      finishIdle();
    },
  };

  const { width, height } = canvas.getBoundingClientRect();
  resize(width, height);
  setBackground(theme.background);
  requestDraw();
  return viewport;
}

/**
 * WebGL2 and not `WebGPURenderer` (measured 2026-12-23): without a WebGPU adapter that
 * one silently falls back to WebGL2, so headless tests would draw through another path than the
 * user's window. It also started slower and is about 90 KB larger (gzip). Our shaders are GLSL.
 */
function createRenderer(canvas: HTMLCanvasElement): WebGLRenderer {
  let reason: unknown;
  const onCreationError = (event: Event) => {
    reason = (event as WebGLContextEvent).statusMessage;
  };
  canvas.addEventListener('webglcontextcreationerror', onCreationError);
  // Asked for here and not by Three.js, which would log an error of its own before throwing.
  const context = canvas.getContext('webgl2', { alpha: false, antialias: true, stencil: false });
  canvas.removeEventListener('webglcontextcreationerror', onCreationError);
  if (!context) throw new GpuUnavailableError(reason);
  try {
    return new WebGLRenderer({ canvas, context });
  } catch (cause) {
    throw new GpuUnavailableError(cause);
  }
}
