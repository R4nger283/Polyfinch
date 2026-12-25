import type { WebGLRenderer } from 'three';

import {
  CoreError,
  type Command,
  type CoreSession,
  type CutHit,
  type SnapRest,
  type Soft,
} from '../session';
import { metresPerPixel, project, rayThrough, type ScreenSize } from './camera';
import { framed } from './frames';
import type { Drag, Modifiers } from './gestures';
import { createGizmo, type Eye } from './gizmo';
import {
  ARROW_LENGTH,
  cutTarget,
  handleAt,
  handleAxes,
  partsTarget,
  pullArrow,
  transformTarget,
  type Axis,
  type Handle,
} from './handles';
import { reachOf, sightOf } from './sight';
import type { ViewportTheme } from './theme';
import {
  isTooFar,
  startTransformDrag,
  type DragInput,
  type DragStart,
  type TransformInfo,
  type TransformStep,
} from './transform-drag';
import type {
  CameraState,
  DragInfo,
  DragTool,
  ScreenPoint,
  SnapTarget,
  ToolFrames,
  TransformTool,
} from './types';
import { WORLD_AXES, dot, moved, subtract, type Vec3 } from './vectors';

export interface TransformerOptions {
  session: CoreSession;
  theme: ViewportTheme;
  camera: () => CameraState;
  size: ScreenSize;
  /** Whether the surfaces can be seen through. */
  isThrough: () => boolean;
  requestDraw: () => void;
  onDrag: (info: DragInfo | null) => void;
  /** Dragging cannot do anything, for a reason that the user should know. */
  onProblem: (error: CoreError) => void;
  /**
   * How far the soft selection reaches has changed. Called while the document is as it was before
   * the drag, so that this can be measured.
   */
  onReach: (soft: Soft) => void;
}

/** The tools with handles: they stand on what is selected, and dragging them changes it. */
export interface Transformer {
  setTool(tool: DragTool | null): void;
  tool(): DragTool | null;
  setSnapping(snapping: boolean, target: SnapTarget): void;
  setFrames(frames: ToolFrames | null): void;
  setSoft(soft: Soft | null): void;
  /** What the chosen tool would take along; null without a soft selection. */
  soft(): Soft | null;
  isDragging(): boolean;
  /** In the middle of a drag: a soft selection reaches farther, or less far. */
  turnWheel(pixels: number): void;
  setTypedLength(metres: number): void;
  setTheme(theme: ViewportTheme): void;
  /** After every change of the document. */
  follow(): void;
  handleAt(point: ScreenPoint): Handle | null;
  hover(point: ScreenPoint | null): void;
  start(handle: Handle, pointer: ScreenPoint, grabbed?: Vec3): Drag | null;
  /** Makes a new line, and slides it for as long as the button is held. */
  cut(hit: CutHit, pointer: ScreenPoint): Drag;
  draw(renderer: WebGLRenderer, eye: Eye): void;
  dispose(): void;
}

const AXIS_KEYS: Partial<Record<string, Axis>> = { KeyX: 0, KeyY: 1, KeyZ: 2 };
/** How far beside a corner or an edge something docks at it, in CSS pixels. */
const DOCK_REACH = 14;
/** What is typed for them is a length; for resizing only while there is a size. */
const LENGTH_TOOLS: ReadonlySet<DragTool> = new Set<DragTool>([
  ...(['move', 'resize', 'extrude', 'inset', 'bevel', 'rip'] as const),
]);
/** Closer to the plane of a face than this is in it, in metres: the places come from 32-bit numbers. */
const SAME_PLANE = 1e-6;
/** For a drag that can do nothing, so that it does not begin to select either. */
const nothing: Drag = {
  move: () => undefined,
  finish: () => undefined,
  cancel: () => undefined,
};
const isTransform = (tool: DragTool | null): tool is TransformTool =>
  tool === 'move' || tool === 'rotate' || tool === 'resize';
/** With this many pixels of the wheel a soft selection reaches e times as far. */
const REACH_PIXELS = 200;
/** In metres. */
const [SMALLEST_REACH, LARGEST_REACH] = [0.001, 1000];
const roundReach = (metres: number) => Number(metres.toPrecision(2));
const partOf = ({ axis }: Handle) => axis ?? 'middle';

export function createTransformer(options: TransformerOptions): Transformer {
  const { session, camera, size, isThrough, requestDraw, onDrag, onProblem, onReach } = options;
  const gizmo = createGizmo(options.theme);
  let tool: DragTool | null = null;
  let frames: ToolFrames | null = null;
  const currentTarget = () => {
    const edited = session.editInfo();
    const objects = session.objects();
    const usual = edited ? partsTarget(edited, objects) : transformTarget(objects);
    if (!usual || !frames || !isTransform(tool)) return usual;
    const groups = () => session.groups();
    return framed(usual, tool, frames, { objects, groups, edited: edited?.object ?? null });
  };
  let snapping = false;
  let snapTarget: SnapTarget = 'grid';
  let soft: Soft | null = null;
  /** Set while something is being dragged. */
  let turnWheel: ((pixels: number) => void) | null = null;
  let typedLength = 1;
  let target = currentTarget();
  let hovered: Handle | null = null;
  /** The handles stay where the drag began; only moving takes them along. */
  let dragging: { handle: Handle; target: NonNullable<typeof target>; offset: Vec3 } | null = null;

  const setHovered = (next: Handle | null) => {
    if (hovered?.tool === next?.tool && hovered?.axis === next?.axis) return;
    hovered = next;
    requestDraw();
  };

  function start(handle: Handle, pointer: ScreenPoint, grabbed?: Vec3): Drag | null {
    const from = currentTarget();
    if (!from) return null;
    if (handle.tool === 'bevel') {
      return follow({ handle, target: from, pointer, grabbed, room: session.bevelRoom() });
    }
    if (handle.tool !== 'slide') return follow({ handle, target: from, pointer, grabbed });
    const rail = session.slideRail(grabbed ?? from.center);
    if (rail) return follow({ handle, target: from, pointer, rail });
    const pointRails = session.pointRails(grabbed ?? from.center);
    if (pointRails) return follow({ handle, target: from, pointer, pointRails });
    onProblem(new CoreError('edit.cannotSlide', 'error.edit.cannotSlide'));
    return nothing;
  }

  function cut(hit: CutHit, pointer: ScreenPoint): Drag {
    if (hit.line.length === 0) {
      onProblem(new CoreError('edit.noQuads', 'error.edit.noQuads'));
      return nothing;
    }
    const { edge, rail } = hit;
    const handle = { tool: 'cutLoop', axis: null } as const;
    const drag = follow({ handle, target: cutTarget(hit), pointer, edge, rail });
    // A click without any movement is enough for a line in the middle.
    drag.move(pointer, { shiftKey: false, ctrlKey: false });
    return drag;
  }

  function follow(begin: Omit<DragStart, 'camera' | 'size' | 'typedLength'>): Drag {
    const { handle, target: from, pointer } = begin;
    const drag = startTransformDrag({
      ...{ ...begin, camera: camera(), size: { ...size }, typedLength },
    });
    const isSoft = () => soft !== null && from.objects === null && isTransform(handle.tool);
    const docks = snapTarget !== 'grid' && (handle.tool === 'move' || handle.tool === 'extrude');
    const rest = () =>
      isSoft() ? 'comesAlong' : handle.tool === 'extrude' ? 'stays' : 'stretches';
    /** The point that docks, where it was in the beginning. */
    const own = docks ? dockingPoint(begin) : null;
    let typed = '';
    /** Lengths take a unit: "30 cm". What is typed for angles, parts and several objects does not. */
    let isLength = LENGTH_TOOLS.has(handle.tool);
    let previewed = false;
    /** Said once is enough. */
    let refused = false;
    /** Not rounded: a touchpad turns the wheel in steps that are too small for a round value. */
    let exactReach = soft?.radius ?? 0;
    let last = { pointer, modifiers: { shiftKey: false, ctrlKey: false } };
    dragging = { handle, target: from, offset: [0, 0, 0] };
    requestDraw();

    function update(place: ScreenPoint, modifiers: Modifiers) {
      last = { pointer: place, modifiers };
      const snap = snapping !== modifiers.ctrlKey;
      const input = { pointer: place, fine: modifiers.shiftKey, ...amountIn(typed) };
      const free = drag.update({ ...input, snap: snap && !docks });
      const to =
        own && free && snap && input.typed === null
          ? findDock(own, free, place, from.pull, rest())
          : null;
      const step = own && to ? drag.update({ ...input, snap, dock: { from: own, to } }) : free;
      if (!step) return;
      try {
        session.preview(isSoft() ? softened(step.command, soft) : step.command);
      } catch (error) {
        if (!(error instanceof CoreError) || error.code === 'core.crashed') throw error;
        // Too far or too large: the last possible place stays.
        if (error.code === 'object.outOfRange') return;
        if (error.code !== 'edit.nothingChanges') {
          if (!refused) onProblem(error);
          refused = true;
          return;
        }
        // Back where it began, for example with a frame that is not wide any more.
        if (previewed) session.cancel();
        previewed = false;
        show(step.info, place, to);
        return;
      }
      previewed = true;
      show(step.info, place, to);
    }
    const show = (info: TransformInfo, { x, y }: ScreenPoint, to: Vec3 | null) => {
      if (info.kind === 'resize') isLength = info.size !== null;
      if (dragging && info.kind === 'move') {
        dragging.offset = info.offset;
        dragging.handle = { tool: 'move', axis: info.axis };
      }
      if (dragging && info.kind === 'extrude' && from.pull) {
        dragging.offset = moved([0, 0, 0], from.pull, info.distance);
      }
      const dock = to && project(camera(), size, to);
      const reach = soft && isSoft() ? soft.radius : null;
      onDrag({ ...info, x, y, dock, reach, typed: typed || null });
    };
    turnWheel = (pixels) => {
      if (!soft || !isSoft()) return;
      const before = roundReach(exactReach);
      const wanted = exactReach * Math.exp(pixels / REACH_PIXELS);
      exactReach = Math.min(Math.max(wanted, SMALLEST_REACH), LARGEST_REACH);
      const radius = roundReach(exactReach);
      if (radius === before) return;
      soft = { ...soft, radius };
      if (previewed) session.cancel();
      previewed = false;
      onReach(soft);
      update(last.pointer, last.modifiers);
    };
    const end = () => {
      dragging = null;
      turnWheel = null;
      onDrag(null);
      requestDraw();
    };

    return {
      move: update,
      // Without a last update: the hand often twitches while letting go of the button.
      finish() {
        end();
        if (previewed) session.commit();
      },
      cancel() {
        end();
        if (previewed) session.cancel();
      },
      press({ code, key, ctrlKey }) {
        if (ctrlKey) return; // Ctrl + Z is a wish to undo, not the Z axis.
        const axis = AXIS_KEYS[code];
        if (axis !== undefined) drag.toggleAxis(axis);
        else typed = typeInto(typed, key, isLength);
        update(last.pointer, last.modifiers);
      },
    };
  }

  function dockingPoint({
    handle,
    target: from,
    grabbed,
  }: Pick<DragStart, 'handle' | 'target' | 'grabbed'>) {
    // What is put on a face stands on it; parts have no base.
    if (snapTarget === 'face' && from.objects) return from.base;
    const { center } = from;
    const axes = handleAxes(handle.tool, from) ?? WORLD_AXES;
    const depth = project(camera(), size, center)?.depth ?? camera().distance;
    const tip = (axis: Axis) =>
      moved(center, axes[axis], ARROW_LENGTH * metresPerPixel(depth, size));
    // Nearest to the hand, which is at the end of the arrow if it has one.
    return session.snapSource(handle.axis === null ? (grabbed ?? center) : tip(handle.axis));
  }

  /** Something may only dock where it can be seen to arrive. */
  function findDock(
    own: Vec3,
    { info }: TransformStep,
    pointer: ScreenPoint,
    pull: Vec3 | null,
    rest: SnapRest,
  ): Vec3 | null {
    if (snapTarget === 'grid') return null;
    // Free, the point itself has to come near. Along one axis only the height or the like of the
    // place counts, and the pointer shows which place is meant.
    const isFree = info.kind === 'move' && info.axis === null;
    const at = isFree ? project(camera(), size, moved(own, info.offset, 1)) : pointer;
    if (!at) return null;
    const ray = rayThrough(camera(), at, size);
    const reach = reachOf(camera(), size, DOCK_REACH);
    const place = session.snapQuery(
      ...([ray, snapTarget, reach, sightOf(camera(), isThrough()), rest] as const),
    );
    if (!place || isTooFar(own, place, camera())) return null;
    if (info.kind !== 'extrude' || !pull) return place;
    const pulled = dot(subtract(place, own), pull);
    // The surface around a face lies in its plane. It would hold the face back where it is.
    if (Math.abs(pulled) < SAME_PLANE) return null;
    // The ground is behind everything. It is only meant by a pull that goes towards it.
    const isGround = snapTarget === 'face' && Math.abs(place[2]) < 1e-9;
    return isGround && pulled < 0 ? null : place;
  }

  return {
    tool: () => tool,
    setTool(next) {
      tool = next;
      hovered = null;
      target = currentTarget();
      requestDraw();
    },
    setFrames(next) {
      frames = next;
      hovered = null;
      target = currentTarget();
      requestDraw();
    },
    setSnapping(next, target) {
      snapping = next;
      snapTarget = target;
    },
    setSoft(next) {
      soft = next;
    },
    soft: () => (isTransform(tool) ? soft : null),
    isDragging: () => dragging !== null,
    turnWheel(pixels) {
      turnWheel?.(pixels);
    },
    setTypedLength(metres) {
      typedLength = metres;
    },
    setTheme: (theme) => {
      gizmo.setTheme(theme);
    },
    follow() {
      target = currentTarget();
    },
    handleAt: (point) => tool && target && handleAt(point, tool, target, camera(), size),
    hover(point) {
      setHovered(point && tool && target && handleAt(point, tool, target, camera(), size));
    },
    start,
    cut,
    draw(renderer, eye) {
      const handle = dragging?.handle ?? hovered;
      const shown = dragging?.handle.tool ?? tool;
      const place = dragging?.target ?? target;
      // A new line is its own handle.
      if (!shown || !place || shown === 'cutLoop') return;
      gizmo.draw(renderer, eye, camera(), size, {
        tool: shown,
        center: dragging ? moved(place.center, dragging.offset, 1) : place.center,
        axes: handleAxes(shown, place),
        pull: pullArrow(shown, place, camera()),
        active: handle && partOf(handle),
        onlyActive: dragging !== null,
      });
    },
    dispose() {
      gizmo.dispose();
    },
  };
}

/** Metres that a 1 with this unit stands for. */
const UNITS = new Map([
  ['mm', 0.001],
  ['cm', 0.01],
  ['m', 1],
]);

/**
 * Adds what a key means to a number: digits, one decimal separator, a sign, Backspace, and for a
 * length the letters of its unit, which end the number.
 */
export function typeInto(text: string, key: string, isLength = false): string {
  if (key === '-') return text.startsWith('-') ? text.slice(1) : `-${text}`;
  const [number = '', unit = ''] = text.split(' ');
  if (key === 'Backspace') return unit.length === 1 ? number : text.slice(0, -1);
  const longer = unit + key.toLowerCase();
  const isUnit = isLength && [...UNITS.keys()].some((name) => name.startsWith(longer));
  if (isUnit && /\d/.test(number)) return `${number} ${longer}`;
  if (unit) return text;
  if (/^\d$/.test(key)) return text + key;
  if (key === ',' || key === '.') return /[.,]/.test(text) ? text : `${text || '0'}${key}`;
  return text;
}

/** Without a unit, or with half of one, the number has the usual unit. */
function amountIn(text: string): Pick<DragInput, 'typed' | 'unit'> {
  const [number = '', unit = ''] = text.split(' ');
  if (!/\d/.test(number)) return { typed: null };
  return { typed: Number(number.replace(',', '.')), unit: UNITS.get(unit) };
}

/** The same for the surroundings, too. */
function softened(command: Command, soft: Soft | null): Command {
  switch (soft && command.name) {
    case 'mesh.move':
    case 'mesh.rotate':
    case 'mesh.resize':
      return { ...command, params: { ...command.params, soft } } as Command;
    default:
      return command;
  }
}
