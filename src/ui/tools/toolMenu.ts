import { useUi } from '../state/store';

/** Opens the menu of a tool that has its button in the properties. */
export function openMenuOf(id: string): void {
  useUi.getState().showPanel('properties');
  // A window that it was chosen in gives the focus back first, which would close the menu.
  requestAnimationFrame(() => {
    // The menu opens beside the button, which may be farther down in the panel.
    const button = document.querySelector(`[data-tutorial-id="tool.${id}"]`);
    button?.scrollIntoView({ block: 'nearest' });
    useUi.getState().openToolMenu(id);
  });
}
