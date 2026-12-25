import i18next, { type TFunction } from 'i18next';
import { translateDynamic, type TextKey } from '../i18n';
import type { ToolDefinition } from './registry';

export function toolText(
  t: TFunction,
  { i18nKey }: ToolDefinition,
  part: 'name' | 'description',
): string {
  return translateDynamic(t, `${i18nKey}.${part}`, 'object.unnamed');
}

/** Every `data-tutorial-id` under which a lesson may point at the tool. */
export const taughtAs = ({ id, tutorialId, alsoAt = [] }: ToolDefinition): readonly string[] => [
  tutorialId,
  `menuItem.${id}`,
  ...alsoAt,
];

/** What the tool is called in Blender; empty when there is no such thing. */
export function blenderName(t: TFunction, { i18nKey }: ToolDefinition): string {
  const key = `${i18nKey}.blender`;
  return i18next.exists(key) ? t(key as TextKey) : '';
}
