/**
 * Makes texts comparable: no upper case, no accents, and İ, I, ı and i are one letter, so that
 * people find things whatever keyboard they type on.
 */
export function foldText(text: string): string {
  return text.replace(/[İIı]/g, 'i').toLowerCase().normalize('NFD').replace(/\p{M}/gu, '');
}

export interface Searchable {
  /** From the most to the least important: name, other names, description. */
  texts: readonly string[];
}

/** Everything in which each typed word occurs; best match first, otherwise in the given order. */
export function search<T extends Searchable>(entries: readonly T[], query: string): T[] {
  const words = foldText(query).split(/\s+/).filter(Boolean);
  return entries
    .map((entry) => ({ entry, score: rate(entry.texts.map(foldText), words) }))
    .filter(({ score }) => score !== null)
    .sort((a, b) => (a.score ?? 0) - (b.score ?? 0))
    .map(({ entry }) => entry);
}

/** Lower is better; null when a word is missing. */
function rate(texts: readonly string[], words: readonly string[]): number | null {
  // Whoever types a whole name means that one, not a longer one that begins the same way. The
  // last text is the description.
  const names = texts.slice(0, -1);
  if (words.length > 0 && names.includes(words.join(' '))) return -1;
  let sum = 0;
  for (const word of words) {
    const scores = texts.flatMap((text, index) => {
      const at = text.indexOf(word);
      if (at < 0) return [];
      const place = at === 0 ? 0 : /\s/.test(text.charAt(at - 1)) ? 1 : 2;
      return index * 3 + place;
    });
    if (scores.length === 0) return null;
    sum += Math.min(...scores);
  }
  return sum;
}
