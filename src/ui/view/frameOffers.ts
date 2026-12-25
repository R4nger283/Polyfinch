/** What can be chosen at the top of the 3D view about the place and the axes of a tool. */
import type { ToolFrames, TransformTool } from '../../viewport';
import type { TextKey } from '../i18n';
import type { Settings } from '../state/settings';

type FrameSettings = Pick<
  Settings,
  'moveAxes' | 'rotateAround' | 'rotateAxes' | 'resizeAround' | 'resizeAxes'
>;
type Around = ToolFrames['resize']['around'];

/** Null in Basic mode: a choice that nobody can see must not do anything. */
export function toolFrames(settings: FrameSettings & Pick<Settings, 'level'>): ToolFrames | null {
  if (settings.level === 'basic') return null;
  return {
    move: { axes: settings.moveAxes },
    rotate: { around: settings.rotateAround, axes: settings.rotateAxes },
    resize: { around: settings.resizeAround, axes: settings.resizeAxes },
  };
}

interface Offer<Value extends string> {
  /** What is really used now, also if something else was chosen for other cases. */
  value: Value;
  choices: readonly { value: Value; text: TextKey; idle?: boolean }[];
  change: (value: Value) => Partial<FrameSettings>;
}

/** Null for a tool that has no such place. `count` objects are selected. */
export function aroundOffer(
  tool: TransformTool,
  settings: FrameSettings,
  { count, isEditing }: { count: number; isEditing: boolean },
): Offer<Around> | null {
  if (tool === 'move') return null;
  const chosen = tool === 'rotate' ? settings.rotateAround : settings.resizeAround;
  const change = (value: Around): Partial<FrameSettings> => {
    if (tool === 'resize') return { resizeAround: value };
    return value === 'base' ? {} : { rotateAround: value };
  };
  const middle = { value: 'middle', text: 'frame.around.middle' } as const;
  if (isEditing) {
    const origin = { value: 'origins', text: 'frame.around.objectOrigin' } as const;
    const value = chosen === 'origins' ? 'origins' : 'middle';
    return { value, choices: [middle, origin], change };
  }
  // A single object stands on its origin: both mean the same place.
  if (count <= 1) {
    const origin = { value: 'origins', text: 'frame.around.origin' } as const;
    return { value: chosen === 'base' ? 'origins' : chosen, choices: [middle, origin], change };
  }
  const base = { value: 'base', text: 'frame.around.base' } as const;
  const origins = { value: 'origins', text: 'frame.around.origins' } as const;
  const choices = tool === 'resize' ? [base, middle, origins] : [middle, origins];
  return { value: chosen, choices, change };
}

export function axesOffer(
  tool: TransformTool,
  settings: FrameSettings,
  isEditing: boolean,
): Offer<'world' | 'own'> {
  const key = `${tool}Axes` as const;
  // The core stretches parts only along the axes of their object.
  const onlyOwn = isEditing && tool === 'resize';
  return {
    value: onlyOwn ? 'own' : settings[key],
    choices: [
      { value: 'world', text: 'frame.along.world', idle: onlyOwn },
      { value: 'own', text: 'frame.along.own' },
    ],
    change: (value) => ({ [key]: value }),
  };
}
