/**
 * The traps that beginners fall into, and how to recognise them. Pure: what has happened goes in,
 * a tip or null comes out. Whether it is a good moment for a tip is decided in `watchTips.ts`.
 *
 * A rule must be sure. One that guesses teaches people to look past all of them.
 */
import type { Command, CommandName, EditInfo, ObjectInfo } from '../../session';
import {
  metresPerPixel,
  project,
  type CameraState,
  type ScreenSize,
  type ViewTool,
} from '../../viewport';
import type { Settings } from '../state/settings';
import type { TipId } from './ids';
import { isInView } from './looks';

/** The texts are `tip.text.<this>`. */
export type TipText =
  | ('outOfView' | 'allHidden' | 'insideModel')
  | ('dragObject' | 'dragPart' | 'dragRing' | 'dragCube' | 'dragView')
  | ('parts' | 'deleted' | 'shortPull' | 'huge' | 'snapLeftOn' | 'softLeftOn' | 'insideOut');

export interface Tip {
  id: TipId;
  text: TipText;
  /** Id of the tool that is spoken of, for its name in the text. */
  about?: string;
  /** In metres, for the text. */
  length?: number;
  /** Id of the tool that solves it; missing where the hand has to do it. */
  solve?: string;
  /** How long it is true. Without this it is about the last step, and goes with the next one. */
  holds?: (world: World) => boolean;
}

/** The document at one moment. */
export interface Scene {
  objects: readonly ObjectInfo[];
  edit: EditInfo | null;
}

/** Everything that rules look at. */
export interface World extends Scene {
  tool: ViewTool | null;
  camera: CameraState;
  /** Of the 3D view, in CSS pixels. */
  size: ScreenSize;
  settings: Pick<Settings, 'snapping' | 'soft' | 'lengthUnit'>;
  /** Switched on some other day, or while another object was being edited. */
  leftOn: { snapping: boolean; soft: boolean };
  /** The faces of the edited object look inwards. Asked for only when it matters: it takes a while. */
  isInsideOut: () => boolean;
  /** The eye has got into a model, whose inner side fills the view. */
  isInsideModel: () => boolean;
}

export type Happening =
  /** A step of the user is done; the world is already as it is afterwards. */
  | {
      kind: 'step';
      how: 'execute' | 'commit' | 'adjust';
      command: Command;
      before: Scene;
      /** The size of a drag was typed. */
      isTyped: boolean;
    }
  /** A drag has drawn a selection box. `misses`: how many in a row have caught nothing. */
  | { kind: 'box'; before: Scene; misses: number }
  /** Clicks in quick succession on what is selected anyway. */
  | { kind: 'clickedAgain'; times: number }
  /** For a moment nothing has moved. */
  | { kind: 'rest' };

type Rule = (happening: Happening, world: World) => Omit<Tip, 'id'> | null;

/** Trying to turn the view with the left button; one box that misses can happen to anybody. */
const MISSES = 2;
/** A double click on something selected, which opens things in many programs. */
const CLICKS = 3;
/** So many whole objects at once. */
const MANY_OBJECTS = 3;
/** Nobody pulls less than this on purpose, in CSS pixels. */
const SHORT_PULL = 8;
/** From one metre to twenty: whoever types 20 for that has probably meant millimetres. */
const HUGE = { metres: 10, times: 10 };

/** The first one that fits wins. */
export const rules: Readonly<Record<TipId, Rule>> = {
  lost(happening, world) {
    if (happening.kind !== 'rest') return null;
    if (areAllHidden(world)) return { text: 'allHidden', solve: 'showHidden', holds: areAllHidden };
    if (isOutOfView(world)) return { text: 'outOfView', solve: 'showAll', holds: isOutOfView };
    const isInside = ({ isInsideModel }: World) => isInsideModel();
    return isInside(world) ? { text: 'insideModel', solve: 'showAll', holds: isInside } : null;
  },

  drag(happening, world) {
    if (happening.kind !== 'box') return null;
    const { tool, edit } = world;
    if (tool === null || tool === 'move') {
      return happening.misses >= MISSES && !hasSelection(world) ? { text: 'dragView' } : null;
    }
    if (!needsSelection.has(tool)) return null;
    if (!hasSelection(world)) {
      if (!world.objects.some(({ visible }) => visible)) return null;
      return { text: edit ? 'dragPart' : 'dragObject', about: tool };
    }
    if (tool !== 'rotate' && tool !== 'resize') return null;
    if (selectionOf(happening.before) !== selectionOf(world)) return null;
    return { text: tool === 'rotate' ? 'dragRing' : 'dragCube', about: tool };
  },

  parts(happening, { objects, edit }) {
    if (happening.kind !== 'clickedAgain' || happening.times < CLICKS || edit) return null;
    const [object, ...others] = objects.filter(({ selected }) => selected);
    // A reference picture has no parts.
    if (!object || others.length > 0 || object.image) return null;
    return { text: 'parts', solve: 'editMode' };
  },

  deleted(happening, { objects, edit }) {
    if (happening.kind !== 'step') return null;
    const { command, before } = happening;
    const isMuch =
      command.name === 'object.delete'
        ? before.objects.length - objects.length >= MANY_OBJECTS
        : command.name === 'mesh.delete' &&
          before.edit !== null &&
          (edit?.faces ?? 0) < before.edit.faces / 2;
    return isMuch ? { text: 'deleted', solve: 'undo' } : null;
  },

  shortPull(happening, { camera, size }) {
    if (happening.kind !== 'step') return null;
    const { command, how, before, isTyped } = happening;
    if (command.name !== 'mesh.extrude' || how !== 'commit' || isTyped) return null;
    if (!before.edit?.selectedFaces || !before.edit.middle) return null;
    const place = project(camera, size, before.edit.middle);
    const length = Math.abs(command.params.distance);
    if (!place || length / metresPerPixel(place.depth, size) >= SHORT_PULL) return null;
    return { text: 'shortPull', length, solve: 'undo' };
  },

  huge(happening, { objects, settings }) {
    if (happening.kind !== 'step') return null;
    const { command, how, before, isTyped } = happening;
    // With a unit of their own choice people know what they type.
    if (settings.lengthUnit === 'mm' || settings.lengthUnit === 'cm') return null;
    if (!(isTyped || how === 'adjust' || command.name === 'object.setSize')) return null;
    for (const { id, size } of objects) {
      const old = before.objects.find((object) => object.id === id);
      const length = Math.max(...size);
      if (old && length >= HUGE.metres && length >= HUGE.times * Math.max(...old.size)) {
        return { text: 'huge', length, solve: 'settings' };
      }
    }
    return null;
  },

  leftOn(happening, { leftOn, settings }) {
    if (happening.kind !== 'step' || happening.how !== 'commit' || happening.isTyped) return null;
    const { command } = happening;
    if (leftOn.soft && 'soft' in command.params && command.params.soft) {
      return { text: 'softLeftOn', solve: 'soft', holds: (world) => world.settings.soft };
    }
    if (leftOn.snapping && settings.snapping && snapped.has(command.name)) {
      return { text: 'snapLeftOn', solve: 'snap', holds: (world) => world.settings.snapping };
    }
    return null;
  },

  insideOut(happening, { edit, isInsideOut }) {
    if (happening.kind !== 'step' || happening.command.name !== 'edit.start') return null;
    // Only a closed body has an inside.
    if (!edit || edit.faces === 0 || edit.openEdges > 0 || !isInsideOut()) return null;
    return { text: 'insideOut', solve: 'fixFacing' };
  },
};

/**
 * Dragging with these does nothing without a selection. A tool that is not in here stays without
 * this tip: Measure or Loop Cut, for example, need no selection.
 */
const needsSelection: ReadonlySet<ViewTool> = new Set<ViewTool>([
  ...(['rotate', 'resize', 'extrude', 'inset', 'bevel', 'slide'] as const),
]);

/** What snapping makes jump. */
const snapped = new Set<CommandName>([
  ...(['object.move', 'object.rotate', 'object.resize'] as const),
  ...(['mesh.move', 'mesh.rotate', 'mesh.resize', 'mesh.extrude'] as const),
]);

const areAllHidden = ({ objects }: Scene) =>
  objects.length > 0 && objects.every(({ visible }) => !visible);

function isOutOfView({ objects, camera, size }: World): boolean {
  const visible = objects.filter((object) => object.visible);
  return visible.length > 0 && !isInView(visible, camera, size);
}

const hasSelection = ({ objects, edit }: Scene) =>
  edit ? edit.selected > 0 : objects.some(({ selected }) => selected);

/** Equal when the same is selected. */
const selectionOf = ({ objects, edit }: Scene): string =>
  edit
    ? JSON.stringify([edit.kind, edit.selected, edit.middle])
    : objects.flatMap(({ id, selected }) => (selected ? [id] : [])).join();
