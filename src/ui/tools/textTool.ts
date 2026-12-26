import i18next from 'i18next';
import { TextIcon } from '../icons';
import { useUi } from '../state/store';
import { scaleForNew } from './newShapes';
import type { ToolDefinition } from './registry';

/** Something to look at, and all of it selected: typing replaces it. */
export const textTool: ToolDefinition = {
  id: 'addText',
  command: 'text.add',
  icon: TextIcon,
  shortcut: { code: 'Digit8', shift: true },
  i18nKey: 'tool.addText',
  tutorialId: 'tool.addText',
  level: 'basic',
  group: 'shape',
  mode: 'object',
  run({ session, viewport }) {
    const scale = scaleForNew(viewport);
    const lengths = { size: 0.5 * scale, depth: 0.2 * scale };
    const text = { words: i18next.t('object.text.first'), ...lengths };
    const [x, y] = viewport.getCamera().target;
    const position = session.placeForText(text, [x, y]);
    session.execute({ name: 'text.add', params: { text, position } });
    viewport.bringIntoView();
    useUi.getState().showPanel('properties');
    requestAnimationFrame(() => {
      const field = document.querySelector<HTMLTextAreaElement>(
        '[data-tutorial-id="object.text.words"]',
      );
      field?.focus();
      field?.select();
    });
  },
};
