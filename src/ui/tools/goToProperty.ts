import { useUi } from '../state/store';

/** Opens the properties and puts the focus on a part of them that exists only for a selection. */
export function goToProperty(tutorialId: string): void {
  useUi.getState().showPanel('properties');
  requestAnimationFrame(() => {
    document.querySelector<HTMLElement>(`[data-tutorial-id="${tutorialId}"]`)?.focus();
  });
}
