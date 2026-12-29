import type { Pattern } from '../../session';

/**
 * The ready patterns of the core, as they stand in their row: for a house, for furniture and
 * clothes, and for machines. Their names are `material.<pattern>`.
 */
export const readyPatterns = [
  'brick',
  'planks',
  'tiles',
  'concrete',
  'fabric',
  'leather',
  'panel',
  'neon',
] as const satisfies readonly Pattern[];

/** Small pictures of them. */
const files = import.meta.glob<string>('./patterns/*.webp', {
  eager: true,
  import: 'default',
  query: '?url',
});

export const patternPicture = (pattern: Pattern): string | undefined =>
  files[`./patterns/${pattern}.webp`];
