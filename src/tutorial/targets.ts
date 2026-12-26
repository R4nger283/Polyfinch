/**
 * What a lesson can point at. Tools come from the registry; everything else on the screen that
 * lessons need stands here, with the piece of source that proves it (see `parts.test.ts`).
 */
import type { Level } from '../ui/state/settings';
import type { ToolDefinition } from '../ui/tools/registry';

type ToolFacts = Pick<ToolDefinition, 'tutorialId' | 'level' | 'mode' | 'group'>;

/** Ids that are not tools, and where in `src/ui` they are written. `*` stands for one part. */
export const otherTargets: Readonly<Record<string, string>> = {
  'viewport.canvas': 'data-tutorial-id="viewport.canvas"',
  toolbar: 'data-tutorial-id="toolbar"',
  'mode.object': 'data-tutorial-id={`mode.${mode}`}',
  'mode.edit': 'data-tutorial-id={`mode.${mode}`}',
  'nav.orbit': 'tutorialId="nav.orbit"',
  'nav.pan': 'tutorialId="nav.pan"',
  'nav.zoom': 'tutorialId="nav.zoom"',
  'view.*': 'data-tutorial-id={`view.${side}`}',
  'menu.*': 'data-tutorial-id={`menu.${name}`}',
  'menuItem.*': 'data-tutorial-id={`menuItem.${tool.id}`}',
  'panel.*': 'data-tutorial-id={`panel.${id}`}',
  'object.name': 'tutorialId="object.name"',
  'object.size.*': 'tutorialId={`object.${id}.${letters[axis].toLowerCase()}`}',
  'object.position.*': 'tutorialId={`object.${id}.${letters[axis].toLowerCase()}`}',
  'object.rotation.*': 'tutorialId={`object.${id}.${letters[axis].toLowerCase()}`}',
  'object.text.words': 'data-tutorial-id="object.text.words"',
  'object.text.size': 'tutorialId={`object.text.${part}`}',
  'object.text.depth': 'tutorialId={`object.text.${part}`}',
  'effect.1.*': 'const id = `effect.${index + 1}`;',
  'effect.2.*': 'const id = `effect.${index + 1}`;',
  'print.export': 'data-tutorial-id="print.export"',
  'lastOperation.*': 'tutorialId={`lastOperation.${id}`}',
  'scene.object.*': 'tutorialId={`scene.object.${String(id)}`}',
  'level.switch': 'tutorialId="level.switch"',
};

export function isTarget(id: string, tools: readonly ToolFacts[]): boolean {
  if (tools.some(({ tutorialId }) => tutorialId === id)) return true;
  const parts = id.split('.');
  return id in otherTargets || `${parts.slice(0, -1).join('.')}.*` in otherTargets;
}

/** The tab, menu, panel or switch behind which something may be hidden; the nearest one first. */
export function revealersOf(
  id: string,
  tools: readonly ToolFacts[],
  situation: { level: Level; isEditing: boolean },
): string[] {
  const tool = tools.find(({ tutorialId }) => tutorialId === id);
  if (tool) {
    if (tool.mode === 'edit' && !situation.isEditing) return ['mode.edit'];
    if (tool.mode === 'object' && situation.isEditing) return ['mode.object'];
    if (tool.level === 'advanced' && situation.level === 'basic') return ['level.switch'];
    if (tool.group === 'file') return ['menu.file'];
    if (tool.group === 'app') return ['menu.help'];
    if (tool.group === 'moreShapes') return ['tool.moreShapes'];
    if (tool.group === 'effect') return ['tool.addEffect', 'panel.properties'];
    if (['surface', 'origin', 'together', 'selecting', 'cleanup', 'effects'].includes(tool.group)) {
      return ['panel.properties'];
    }
    return ['menu.edit'];
  }
  if (id.startsWith('object.')) return ['panel.properties'];
  // The values of an effect are behind its name.
  if (id.startsWith('effect.')) {
    return [`${id.split('.').slice(0, 2).join('.')}.settings`, 'panel.properties'];
  }
  if (id.startsWith('print.')) return ['menuItem.printCheck', 'menu.file'];
  if (id.startsWith('lastOperation.')) return ['panel.lastOperation'];
  if (id.startsWith('scene.')) return ['panel.scene'];
  return [];
}
