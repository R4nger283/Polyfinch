import { BRUSH_SIZES, type Navigation, type SnapTarget, type ToolFrames } from '../../viewport';
import type { Falloff, Soft } from '../../session';
import { languages, type Language } from '../i18n/language';
import type { UnitChoice } from '../i18n/numbers';
import { tipIds, type TipId } from '../tips/ids';
import {
  canBeShortcut,
  shortcutFrom,
  type Shortcut,
  type ShortcutChoices,
} from '../tools/shortcuts';

export type Theme = 'dark' | 'light';
export type Level = 'basic' | 'advanced';

/** What a file is written for, and the format; the best one for each purpose comes first. */
export const exportKinds = [
  ...(['print.3mf', 'print.stl'] as const),
  ...(['game.gltf', 'game.obj'] as const),
  ...(['program.gltf', 'program.obj', 'program.ply', 'program.stl'] as const),
] as const;
export type ExportKind = (typeof exportKinds)[number];

export interface Settings {
  language: Language;
  theme: Theme;
  level: Level;
  navigation: Navigation;
  /** Dragging gives round values, or docks at other things. */
  snapping: boolean;
  snapTo: SnapTarget;
  /** Moving, turning and resizing parts takes their surroundings along. */
  soft: boolean;
  /** How far, in metres. */
  softRadius: number;
  /** How that fades out with the distance. */
  softFalloff: Falloff;
  /** Not the next finger of a hand. */
  softConnected: boolean;
  /** What the 3D view shows besides the model. */
  showGrid: boolean;
  showAxes: boolean;
  /** Short lines on the faces. */
  showDirections: boolean;
  showStatistics: boolean;
  /** Of the round brush that selects: across, in whole pixels of the screen. */
  brushSize: number;
  /** Along which axes the tools work and what stays in place, in Advanced mode. */
  moveAxes: ToolFrames['move']['axes'];
  rotateAround: ToolFrames['rotate']['around'];
  rotateAxes: ToolFrames['rotate']['axes'];
  resizeAround: ToolFrames['resize']['around'];
  resizeAxes: ToolFrames['resize']['axes'];
  /** `auto` takes the unit in which a length reads naturally. */
  lengthUnit: UnitChoice;
  /** Width, depth and height of what the user's 3D printer has room for, in metres. */
  printPlate: readonly [number, number, number];
  /** Thinner walls than this are pointed out before printing, in metres. */
  printThinnest: number;
  /** The last one that was written. */
  exportKind: ExportKind;
  /** Only what differs from the registry. */
  shortcuts: ShortcutChoices;
  /** Tips that the user does not want to see again. */
  quietTips: readonly TipId[];
  /** The first questions were answered or skipped. */
  introduced: boolean;
  /** The welcome window comes up when the program starts. */
  showWelcome: boolean;
  /** Newer versions come by themselves. */
  automaticUpdates: boolean;
}

type ChoiceKey = Exclude<
  keyof Settings,
  'shortcuts' | 'softRadius' | 'brushSize' | 'quietTips' | 'printPlate' | 'printThinnest'
>;

const allowed: { [K in ChoiceKey]: readonly Settings[K][] } = {
  language: languages,
  theme: ['dark', 'light'],
  level: ['basic', 'advanced'],
  navigation: ['mouse', 'touchpad'],
  snapping: [true, false],
  snapTo: ['grid', 'corner', 'edge', 'face'],
  soft: [true, false],
  softFalloff: ['smooth', 'round', 'linear', 'sharp'],
  softConnected: [true, false],
  showGrid: [true, false],
  showAxes: [true, false],
  showDirections: [true, false],
  showStatistics: [true, false],
  moveAxes: ['world', 'own'],
  rotateAround: ['middle', 'origins'],
  rotateAxes: ['world', 'own'],
  resizeAround: ['base', 'middle', 'origins'],
  resizeAxes: ['world', 'own'],
  lengthUnit: ['auto', 'mm', 'cm', 'm'],
  exportKind: exportKinds,
  introduced: [true, false],
  showWelcome: [true, false],
  automaticUpdates: [true, false],
};

export function defaultSettings(systemLanguage: Language): Settings {
  return {
    ...{ language: systemLanguage, theme: 'dark', level: 'basic' },
    ...{ navigation: 'mouse', snapping: false, snapTo: 'grid' },
    ...{ soft: false, softRadius: 0.5, softFalloff: 'smooth', softConnected: false },
    // What the tools do in Basic mode, too.
    ...{ moveAxes: 'world', rotateAround: 'middle', rotateAxes: 'world' },
    ...{ resizeAround: 'base', resizeAxes: 'own' },
    ...{ showGrid: true, showAxes: true, showDirections: false, showStatistics: false },
    ...{ brushSize: BRUSH_SIZES.usual, lengthUnit: 'auto', shortcuts: {} },
    // What most printers at home can do.
    ...{ printPlate: [0.22, 0.22, 0.25], printThinnest: 0.001, exportKind: 'print.3mf' },
    ...{ quietTips: [], introduced: false, showWelcome: true },
    automaticUpdates: true,
  };
}

export const fittingBrush = (size: number): number =>
  Math.round(Math.min(Math.max(size, BRUSH_SIZES.smallest), BRUSH_SIZES.largest));

/** From a printer for jewellery to one for houses, in metres. */
export const PLATE_SIDES = { smallest: 0.01, largest: 100 };
export const THINNEST_WALLS = { smallest: 0.0001, largest: 0.1 };

const isWithin = (value: unknown, { smallest, largest }: typeof PLATE_SIDES): value is number =>
  typeof value === 'number' && value >= smallest && value <= largest;

/**
 * Never fails: a missing file, broken JSON or an unknown value only costs the affected field.
 * The version number is not checked on purpose, so a file from a newer app still keeps what we know.
 */
export function parseSettings(contents: string | null, systemLanguage: Language): Settings {
  const settings = defaultSettings(systemLanguage);
  const stored = parseObject(contents);

  function read<K extends ChoiceKey>(key: K) {
    const value = allowed[key].find((candidate) => candidate === stored[key]);
    if (value !== undefined) settings[key] = value;
  }
  read('language');
  read('theme');
  read('level');
  read('navigation');
  read('snapping');
  read('snapTo');
  read('soft');
  const { softRadius, brushSize } = stored;
  if (typeof softRadius === 'number' && softRadius >= 0.001 && softRadius <= 1000) {
    settings.softRadius = softRadius;
  }
  read('softFalloff');
  read('softConnected');
  read('showGrid');
  read('showAxes');
  read('showDirections');
  read('showStatistics');
  if (typeof brushSize === 'number' && fittingBrush(brushSize) === brushSize) {
    settings.brushSize = brushSize;
  }
  read('moveAxes');
  read('rotateAround');
  read('rotateAxes');
  read('resizeAround');
  read('resizeAxes');
  read('lengthUnit');
  const { printPlate, printThinnest } = stored;
  if (Array.isArray(printPlate) && printPlate.length === 3) {
    const [width, depth, height] = printPlate as unknown[];
    const isPlate = [width, depth, height].every((side) => isWithin(side, PLATE_SIDES));
    if (isPlate) settings.printPlate = [width, depth, height] as [number, number, number];
  }
  if (isWithin(printThinnest, THINNEST_WALLS)) settings.printThinnest = printThinnest;
  read('exportKind');
  read('introduced');
  read('showWelcome');
  read('automaticUpdates');
  settings.shortcuts = readShortcuts(stored.shortcuts);
  const { quietTips } = stored;
  if (Array.isArray(quietTips)) settings.quietTips = tipIds.filter((id) => quietTips.includes(id));
  return settings;
}

function readShortcuts(stored: unknown): ShortcutChoices {
  if (typeof stored !== 'object' || stored === null) return {};
  const valid = Object.entries(stored).flatMap(([tool, value]: [string, unknown]) => {
    const { code, ctrl, shift, alt } = (value ?? {}) as Partial<Record<keyof Shortcut, unknown>>;
    if (typeof code !== 'string') return [];
    const modifiers = { ctrlKey: ctrl === true, shiftKey: shift === true, altKey: alt === true };
    const press = { code, ...modifiers, metaKey: false };
    return canBeShortcut(press) ? [[tool, shortcutFrom(press)] as const] : [];
  });
  return Object.fromEntries(valid);
}

function parseObject(contents: string | null): Record<string, unknown> {
  if (!contents) return {};
  try {
    // Editors on Windows may add a byte order mark, which JSON.parse rejects.
    const value: unknown = JSON.parse(contents.replace(/^\uFEFF/, ''));
    return typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

type SoftChoice = Pick<Settings, 'soft' | 'softRadius' | 'softFalloff' | 'softConnected'>;

/** The `soft` parameter of every command that can take the surroundings along; null: it must not. */
export function softSelection(settings: SoftChoice): Soft | null {
  const { soft, softRadius, softFalloff, softConnected } = settings;
  return soft ? { radius: softRadius, falloff: softFalloff, connected: softConnected } : null;
}

export function serializeSettings(settings: Settings): string {
  const { language, theme, level, navigation, snapping, snapTo, soft, softRadius } = settings;
  const { softFalloff, softConnected } = settings;
  const { showGrid, showAxes, showDirections, showStatistics } = settings;
  const { brushSize, lengthUnit, shortcuts, quietTips, introduced, showWelcome } = settings;
  const { moveAxes, rotateAround, rotateAxes, resizeAround, resizeAxes } = settings;
  const { automaticUpdates, printPlate, printThinnest, exportKind } = settings;
  const known = {
    ...{ language, theme, level, navigation, snapping, snapTo, soft, softRadius },
    ...{ moveAxes, rotateAround, rotateAxes, resizeAround, resizeAxes },
    ...{ softFalloff, softConnected },
    ...{ showGrid, showAxes, showDirections, showStatistics },
    ...{ brushSize, lengthUnit, shortcuts, quietTips, introduced, showWelcome },
    ...{ automaticUpdates, printPlate, printThinnest, exportKind },
  };
  return JSON.stringify({ version: 1, ...known }, null, 2);
}

export interface SettingsWriter {
  schedule(settings: Settings): void;
  /** Writes a waiting change now; used when the window is closing. */
  flush(): void;
}

/** Collects quick successive changes into one write, and never lets an older write finish last. */
export function createSettingsWriter(
  write: (contents: string) => Promise<void>,
  onError: (error: unknown) => void,
  delayMs = 300,
): SettingsWriter {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let waiting: string | undefined;
  let last = Promise.resolve();

  function flush() {
    clearTimeout(timer);
    if (waiting === undefined) return;
    const contents = waiting;
    waiting = undefined;
    last = last.then(() => write(contents)).catch(onError);
  }

  return {
    schedule(settings) {
      waiting = serializeSettings(settings);
      clearTimeout(timer);
      timer = setTimeout(flush, delayMs);
    },
    flush,
  };
}
