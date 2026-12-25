import { describe, expect, it } from 'vitest';
import { matchesSearch, normalizeForSearch } from './search';

describe('normalizeForSearch', () => {
  it('treats İ, I, ı and i as equal', () => {
    const forms = ['İ', 'I', 'ı', 'i', 'I\u0307'].map(normalizeForSearch);
    expect(new Set(forms)).toEqual(new Set(['i']));
  });

  it('lower-cases other Turkish letters and tidies spaces', () => {
    expect(normalizeForSearch('  KÖŞE   Yumuşat ')).toBe('köşe yumuşat');
  });
});

describe('matchesSearch', () => {
  it.each([
    ['Dışa Çek', 'DIŞA'],
    ['Dışa Çek', 'dişa'],
    ['İçe Yüz', 'içe'],
    ['Inset', 'ınset'],
    ['Birleştir', ''],
  ])('%s is found with %j', (text, query) => {
    expect(matchesSearch(text, query)).toBe(true);
  });

  it('does not match something else', () => {
    expect(matchesSearch('Bıçak', 'taşı')).toBe(false);
  });
});
