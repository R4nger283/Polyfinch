import { expect, it } from 'vitest';
import { detectLanguage } from './language';

it.each([
  [['tr-TR', 'en'], 'tr'],
  [['TR'], 'tr'],
  [['en-US', 'tr'], 'en'],
  [['de-DE'], 'en'],
  [['trv'], 'en'],
  [[], 'en'],
] as const)('%j → %s', (preferred, expected) => {
  expect(detectLanguage(preferred)).toBe(expected);
});
