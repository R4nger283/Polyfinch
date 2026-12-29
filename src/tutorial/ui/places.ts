/** Where things are on the screen that a lesson points at. */
import type { Level } from '../../ui/state/settings';
import { tools } from '../../ui/tools/registry';
import { taughtAs } from '../../ui/tools/toolText';
import { revealersOf } from '../targets';

export interface ScreenPlace {
  left: number;
  top: number;
  width: number;
  height: number;
}
export interface Mark extends ScreenPlace {
  id: string;
  /** Only when there are several, in the order in which they are used. */
  number: number | null;
  /** Menus cover everything else, so its frame has to lie above them. */
  inMenu: boolean;
}

export function findOnScreen(id: string): HTMLElement | null {
  const found = document.querySelector<HTMLElement>(`[data-tutorial-id="${CSS.escape(id)}"]`);
  return found && found.getClientRects().length > 0 ? found : null;
}

export function placeOf(id: string): ScreenPlace | null {
  const box = findOnScreen(id)?.getBoundingClientRect();
  return box ? { left: box.left, top: box.top, width: box.width, height: box.height } : null;
}

/** The element, or whatever has to be pressed first to see it. */
function findOrReveal(id: string, situation: { level: Level; isEditing: boolean }) {
  const tool = tools.find(({ tutorialId }) => tutorialId === id);
  // It may be in a menu, which has just been opened.
  const names = tool ? taughtAs(tool) : [id];
  const ways = [...names, ...revealersOf(id, tools, situation)];
  // All panels may have been hidden to make room.
  const isInPanel = ways.some((way) => way.startsWith('panel.'));
  const all = isInPanel ? [...ways, 'tool.sidePanels'] : ways;
  return all.find((candidate) => findOnScreen(candidate));
}

/** Everything around an element that scrolls, or cuts off what is too large for it. */
function clippersOf(element: HTMLElement): HTMLElement[] {
  const parent = element.parentElement;
  if (!parent) return [];
  const isClipper = getComputedStyle(parent).overflowY !== 'visible';
  return [...(isClipper ? [parent] : []), ...clippersOf(parent)];
}

/** The part of an element that can be seen; nothing if most of it is scrolled out of sight. */
function visiblePlaceOf(element: HTMLElement): ScreenPlace | null {
  const whole = element.getBoundingClientRect();
  const boxes = [whole, ...clippersOf(element).map((clipper) => clipper.getBoundingClientRect())];
  const [left, top] = [
    Math.max(...boxes.map((box) => box.left)),
    Math.max(...boxes.map((box) => box.top)),
  ];
  const width = Math.min(...boxes.map((box) => box.right)) - left;
  const height = Math.min(...boxes.map((box) => box.bottom)) - top;
  const isInSight = width > whole.width / 2 && height > whole.height / 2;
  return isInSight ? { left, top, width, height } : null;
}

/**
 * Scrolls panels until what comes next can be seen, the first of them before all others. Only when
 * that is something new or a panel has another height: what the user scrolls stays where it is.
 */
export function createFollower(): (ids: readonly string[]) => void {
  let last = '';
  return (ids) => {
    const elements = ids.flatMap((id) => findOnScreen(id) ?? []);
    const heights = elements.map((element) =>
      clippersOf(element).map(({ clientHeight, scrollHeight }) => [clientHeight, scrollHeight]),
    );
    const now = JSON.stringify([ids, heights]);
    if (now === last) return;
    last = now;
    for (const element of elements.reverse()) element.scrollIntoView({ block: 'nearest' });
  };
}

/** Of a tool that it is on, of a menu that it is open. */
function hasDoneItsPart(id: string): boolean {
  const element = findOnScreen(id);
  return ['aria-pressed', 'aria-expanded'].some((name) => element?.getAttribute(name) === 'true');
}

/**
 * What is still to be used. What has done its part already leaves the frame to the next one; the
 * last one keeps it.
 */
export function findNext(
  targets: readonly string[],
  situation: { level: Level; isEditing: boolean },
): string[] {
  const open = targets.filter((id, index) => index === targets.length - 1 || !hasDoneItsPart(id));
  return [...new Set(open.flatMap((id) => findOrReveal(id, situation) ?? []))];
}

/** Frames for those that can be seen. */
export function findMarks(ids: readonly string[]): Mark[] {
  return ids.flatMap((id, index) => {
    const element = findOnScreen(id);
    const place = element && visiblePlaceOf(element);
    if (!place) return [];
    const inMenu = element.closest('[role="menu"]') !== null;
    return [{ id, ...place, number: ids.length > 1 ? index + 1 : null, inMenu }];
  });
}

/**
 * Calls back in the next frame after anything on the page may have moved. Costs nothing while
 * nothing changes. Returns a function that stops it.
 */
export function watchLayout(onMove: () => void): () => void {
  let frame = 0;
  function later() {
    frame ||= requestAnimationFrame(() => {
      frame = 0;
      onMove();
    });
  }
  const changes = new MutationObserver(later);
  const attributeFilter = ['hidden', 'aria-pressed', 'aria-expanded', 'data-tutorial-id', 'class'];
  // `characterData`: another language changes texts, and with them the width of the buttons.
  const kinds = { childList: true, characterData: true, attributeFilter };
  changes.observe(document.body, { ...kinds, subtree: true });
  const sizes = new ResizeObserver(later);
  sizes.observe(document.body);
  // The toolbar is wider while an object is edited, and what is beside it moves a frame later.
  const view = findOnScreen('viewport.canvas');
  if (view) sizes.observe(view);
  // Panels scroll inside themselves, and that does not bubble.
  document.addEventListener('scroll', later, true);
  return () => {
    cancelAnimationFrame(frame);
    changes.disconnect();
    sizes.disconnect();
    document.removeEventListener('scroll', later, true);
  };
}
