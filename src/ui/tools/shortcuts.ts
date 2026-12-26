/** `code` is the physical key (KeyboardEvent.code), so shortcuts stay in place on a Turkish keyboard. */
export interface Shortcut {
  code: string;
  ctrl?: boolean;
  shift?: boolean;
  alt?: boolean;
}

export type KeyPress = Pick<KeyboardEvent, 'code' | 'ctrlKey' | 'shiftKey' | 'altKey' | 'metaKey'>;

export function matchesShortcut(shortcut: Shortcut, event: KeyPress): boolean {
  return (
    shortcut.code === event.code &&
    (shortcut.ctrl ?? false) === event.ctrlKey &&
    (shortcut.shift ?? false) === event.shiftKey &&
    (shortcut.alt ?? false) === event.altKey &&
    !event.metaKey
  );
}

/** Keys that the user prefers, by tool id. */
export type ShortcutChoices = Readonly<Partial<Record<string, Shortcut>>>;

interface HasShortcuts {
  id: string;
  shortcut: Shortcut | null;
  otherShortcuts?: readonly Shortcut[];
}

export const shortcutOf = (tool: HasShortcuts, choices: ShortcutChoices): Shortcut | null =>
  choices[tool.id] ?? tool.shortcut;

export function allShortcuts(tool: HasShortcuts, choices: ShortcutChoices = {}): Shortcut[] {
  const shortcut = shortcutOf(tool, choices);
  return [...(shortcut ? [shortcut] : []), ...(tool.otherShortcuts ?? [])];
}

/** Only keys that stand in the same place on a Turkish keyboard; Alt + F4 closes the window. */
export function canBeShortcut({ code, altKey, metaKey }: KeyPress): boolean {
  if (metaKey || (altKey && code === 'F4')) return false;
  return /^(Key[A-Z]|Digit\d|F\d{1,2}|Home|End|PageUp|PageDown|Insert|Delete|Space)$/.test(code);
}

export function shortcutFrom({ code, ctrlKey, shiftKey, altKey }: KeyPress): Shortcut {
  return {
    code,
    ...(ctrlKey && { ctrl: true }),
    ...(shiftKey && { shift: true }),
    ...(altKey && { alt: true }),
  };
}

export function findByShortcut<T extends HasShortcuts>(
  tools: readonly T[],
  event: KeyPress,
  choices: ShortcutChoices = {},
): T | undefined {
  return tools.find((tool) =>
    allShortcuts(tool, choices).some((shortcut) => matchesShortcut(shortcut, event)),
  );
}

/** What is printed on the user's own key, e.g. code KeyI is "ı" on a Turkish Q keyboard. */
export type KeyLabels = ReadonlyMap<string, string>;

/** As printed on the keys, in Turkey as well. */
const shortNames: Partial<Record<string, string>> = { Delete: 'Del', Escape: 'Esc' };

export function formatShortcut(shortcut: Shortcut, labels: KeyLabels, language: string): string {
  const printed = labels.get(shortcut.code);
  const key =
    printed?.toLocaleUpperCase(language) ??
    shortNames[shortcut.code] ??
    shortcut.code.replace(/^(Key|Digit)/, '');
  return [shortcut.ctrl && 'Ctrl', shortcut.shift && 'Shift', shortcut.alt && 'Alt', key]
    .filter(Boolean)
    .join(' + ');
}

interface KeyboardWithLayout {
  getLayoutMap(): Promise<KeyLabels>;
}

/** Empty where the browser cannot tell; formatShortcut then falls back to the key code. */
export async function readKeyLabels(): Promise<KeyLabels> {
  const { keyboard } = navigator as Navigator & { keyboard?: KeyboardWithLayout };
  try {
    return (await keyboard?.getLayoutMap()) ?? new Map();
  } catch {
    return new Map();
  }
}

/** Keys that belong to what has the focus: an open window or menu, or a button to be pressed. */
export function isMeantForElement(target: EventTarget | null, code: string): boolean {
  // What is in a popover stays beside the work. Function keys are never text, and digits only
  // where somebody is typing.
  const isInPopover = target instanceof HTMLElement && target.closest('[data-popover]') !== null;
  if (isInPopover && /^F\d/.test(code)) return false;
  if (isTyping(target)) return true;
  if (isInPopover && /^Digit\d/.test(code)) return false;
  if (!(target instanceof HTMLElement)) return false;
  // They move a slider.
  if (target.matches('input[type="range"]') && /^(Arrow|Page|Home$|End$)/.test(code)) return true;
  if (target.closest('[role="dialog"], [role="menu"]')) return true;
  // Tab goes on to the next button, unless nothing has the focus.
  if (code === 'Tab') return target !== document.body;
  return (code === 'Space' || code === 'Enter') && target.matches('button, a, input, [role]');
}

/** Letters typed into a field are text, not shortcuts. A ticked box or a slider takes no text. */
export function isTyping(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable ||
      target.matches(
        'input:not([type="checkbox"], [type="radio"], [type="range"]), textarea, select',
      ))
  );
}
