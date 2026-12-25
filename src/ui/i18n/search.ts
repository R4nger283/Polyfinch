/**
 * Prepares text for searching. İ, I, ı and i count as the same letter whatever the interface
 * language is, because people type Turkish on English keyboards and with caps lock on.
 */
export function normalizeForSearch(text: string): string {
  return text
    .normalize('NFC')
    .replace(/[İIı]/g, 'i')
    .toLocaleLowerCase('en')
    .replace(/\s+/g, ' ')
    .trim();
}

export function matchesSearch(text: string, query: string): boolean {
  return normalizeForSearch(text).includes(normalizeForSearch(query));
}
