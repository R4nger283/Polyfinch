export const languages = ['tr', 'en'] as const;
export type Language = (typeof languages)[number];

/** Picks the interface language from the system's ordered preferences: Turkish or, otherwise, English. */
export function detectLanguage(preferred: readonly string[]): Language {
  const first = preferred[0]?.toLowerCase() ?? '';
  return first === 'tr' || first.startsWith('tr-') ? 'tr' : 'en';
}
