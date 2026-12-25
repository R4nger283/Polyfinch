/** Rules for selecting with a click or a box. */
import type { Modifiers } from './gestures';
import type { ScreenBox, ScreenPoint } from './types';

export type SelectionMode = 'replace' | 'toggle' | 'add' | 'remove';

export function clickMode({ shiftKey, ctrlKey }: Modifiers): SelectionMode {
  return shiftKey || ctrlKey ? 'toggle' : 'replace';
}

export function boxMode({ shiftKey, ctrlKey }: Modifiers): SelectionMode {
  if (ctrlKey) return 'remove';
  return shiftKey ? 'add' : 'replace';
}

/**
 * What is selected after `touched` was clicked or boxed; the order carries no meaning. Things
 * that were touched together, such as a group, are toggled as one.
 */
export function combineSelection(
  selected: readonly number[],
  touched: readonly number[],
  mode: SelectionMode,
): number[] {
  switch (mode) {
    case 'replace':
      return [...touched];
    case 'add':
      return [...new Set([...selected, ...touched])];
    case 'remove':
      return selected.filter((id) => !touched.includes(id));
    case 'toggle':
      return combineSelection(
        selected,
        touched,
        touched.every((id) => selected.includes(id)) ? 'remove' : 'add',
      );
  }
}

export function boxBetween(a: ScreenPoint, b: ScreenPoint): ScreenBox {
  return {
    left: Math.min(a.x, b.x),
    top: Math.min(a.y, b.y),
    width: Math.abs(a.x - b.x),
    height: Math.abs(a.y - b.y),
  };
}
