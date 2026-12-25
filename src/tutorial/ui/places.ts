/** Where things are on the screen that a lesson points at. */
import { tools } from '../../ui/tools/registry';
import type { Level } from '../../ui/state/settings';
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
export function findOrReveal(id: string, situation: { level: Level; isEditing: boolean }) {
  return [id, ...revealersOf(id, tools, situation)].find((candidate) => findOnScreen(candidate));
}

/**
 * What to frame. A tool that is on already has done its part, so the frame goes on to the next
 * one; the last one keeps its frame.
 */
export function findMarks(
  targets: readonly string[],
  situation: { level: Level; isEditing: boolean },
): Mark[] {
  const open = targets.filter(
    (id, index) =>
      index === targets.length - 1 || findOnScreen(id)?.getAttribute('aria-pressed') !== 'true',
  );
  const ids = open.flatMap((id) => findOrReveal(id, situation) ?? []);
  return [...new Set(ids)].flatMap((id, index, all) => {
    const place = placeOf(id);
    return place ? [{ id, ...place, number: all.length > 1 ? index + 1 : null }] : [];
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
